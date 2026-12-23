use super::{TrashFailure, TrashReport, TrashedItem};
use crate::{
    Error, ErrorCode, Library, db, identity, item,
    operations::{self, Intent, TrashIntent},
};
use rusqlite::params;
use std::{
    fs::File,
    io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        UI::Shell::{
            BHID_Transfer, FOLDERID_RecycleBinFolder, IShellItem, ITransferSource, KF_FLAG_DEFAULT,
            SHCreateItemFromParsingName, SHGetKnownFolderItem, SIGDN_FILESYSPATH, TSF_NORMAL,
        },
    },
    core::PCWSTR,
};

struct Apartment(bool);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() }
        }
    }
}
fn shell_error(stage: &str, error: windows::core::Error) -> Error {
    let code = if error.code().0 as u32 == 0x80270027 {
        ErrorCode::AccessDenied
    } else {
        ErrorCode::Storage
    };
    Error::new(
        code,
        format!("Recycle {stage} failed: {:?} ({error})", error.code()),
    )
}
#[derive(Debug)]
enum RecycleError {
    Before(Error),
    Uncertain(Error, Option<String>),
}
fn recycle(
    path: &Path,
    original: &File,
    expected: &identity::Stamp,
    cancel: Option<&AtomicBool>,
) -> Result<String, RecycleError> {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.starts_with(&[92, 92, 63, 92]) {
        wide.drain(..4);
    }
    if wide.len() < 3 || wide[1] != 58 || wide[2] != 92 {
        return Err(RecycleError::Before(Error::new(
            ErrorCode::InvalidDestination,
            "Recycle requires an absolute local disk path",
        )));
    }
    wide.push(0);
    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if initialized.is_err() && initialized != RPC_E_CHANGED_MODE {
            return Err(RecycleError::Before(Error::new(
                ErrorCode::Storage,
                format!("COM initialization failed: {initialized:?}"),
            )));
        }
        let _apartment = Apartment(initialized.is_ok());
        let source: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)
            .map_err(|e| RecycleError::Before(shell_error("source", e)))?;
        let parent = source
            .GetParent()
            .map_err(|e| RecycleError::Before(shell_error("parent", e)))?;
        let transfer: ITransferSource = parent
            .BindToHandler(None, &BHID_Transfer)
            .map_err(|e| RecycleError::Before(shell_error("transfer binding", e)))?;
        let bin: IShellItem =
            SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)
                .map_err(|e| RecycleError::Before(shell_error("bin", e)))?;
        if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            return Err(RecycleError::Before(Error::new(
                ErrorCode::Cancelled,
                "Trash cancelled",
            )));
        }
        identity::unchanged(path, original, expected).map_err(|error| {
            RecycleError::Before(Error::new(
                ErrorCode::Conflict,
                format!("Primary changed before recycle: {error}"),
            ))
        })?;
        // RecycleItem is distinct from RemoveItem; default flags do not
        // request overwrite or copy-delete. Never fall back to permanent deletion.
        let receipt = transfer
            .RecycleItem(&source, &bin, TSF_NORMAL.0 as u32)
            .map_err(|e| RecycleError::Uncertain(shell_error("item", e), None))?;
        let raw = receipt
            .GetDisplayName(SIGDN_FILESYSPATH)
            .map_err(|e| RecycleError::Uncertain(shell_error("receipt path", e), None))?;
        let name = raw.to_string().map_err(|e| {
            RecycleError::Uncertain(
                Error::new(ErrorCode::Storage, format!("Invalid recycle receipt: {e}")),
                None,
            )
        });
        CoTaskMemFree(Some(raw.0.cast()));
        let name = name?;
        if name.is_empty() {
            return Err(RecycleError::Uncertain(
                Error::new(ErrorCode::Storage, "Recycle receipt is empty"),
                None,
            ));
        }
        let verified = (|| -> Result<(), Error> {
            let file = identity::open(Path::new(&name))?;
            if identity::stamp(&file)? != *expected {
                return Err(Error::new(
                    ErrorCode::Conflict,
                    "Recycle receipt has a different file identity",
                ));
            }
            identity::unchanged(Path::new(&name), &file, expected)?;
            Ok(())
        })();
        if let Err(error) = verified {
            return Err(RecycleError::Uncertain(error, Some(name)));
        }
        Ok(name)
    }
}
fn one(
    library: &Library,
    id: &str,
    cancel: Option<&AtomicBool>,
    operation: impl FnOnce(&Path, &File, &identity::Stamp) -> Result<String, RecycleError>,
) -> Result<String, (Option<String>, Error)> {
    let mut display = None;
    let work = || -> Result<String, Error> {
        if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            return Err(Error::new(ErrorCode::Cancelled, "Trash cancelled"));
        }
        let _lock = operations::lock(library)?;
        operations::reconcile(library)?;
        let connection = db::read(&library.root)?;
        let current = item::read(&connection, id)?;
        if current.state != "available" {
            return Err(Error::new(
                ErrorCode::SourceUnavailable,
                "Primary file is unavailable",
            ));
        }
        let (original, path, owned): (&str, PathBuf, bool) = if let Some(path) =
            current.own_path.as_deref()
        {
            (path, operations::own_file(library, path)?, true)
        } else if let Some(path) = current.external_path.as_deref() {
            let enabled:bool=connection.query_row("SELECT EXISTS(SELECT 1 FROM source_files f JOIN sources s ON s.id=f.source_id WHERE f.card_id=?1 AND f.path=?2 AND s.enabled=1)",params![id,path],|r|r.get(0))?;
            if !enabled {
                return Err(Error::new(
                    ErrorCode::SourceUnavailable,
                    "Primary path is not in an enabled source",
                ));
            }
            (path, operations::external_path(path)?, false)
        } else {
            return Err(Error::new(
                ErrorCode::SourceUnavailable,
                "Card has no primary file",
            ));
        };
        display = Some(path.to_string_lossy().into_owned());
        let parent = path
            .parent()
            .ok_or_else(|| Error::new(ErrorCode::InvalidDestination, "Primary has no parent"))?;
        let _directories = identity::directories(parent)?;
        let mut file = identity::open_for_recycle(&path)?;
        // A verified, eligible volume and external source identity are
        // prerequisites to hashing, journaling, or invoking the shell.
        identity::require_recycle_volume(&file)?;
        let stamp = identity::stamp(&file)?;
        if !owned {
            operations::require_external_primary_identity(
                &connection,
                id,
                original,
                parent,
                &stamp,
            )?;
        }
        let fingerprint = current
            .fingerprint
            .as_deref()
            .ok_or_else(|| Error::new(ErrorCode::Conflict, "Card has no fingerprint"))?;
        let expected_size = current
            .byte_size
            .and_then(|n| u64::try_from(n).ok())
            .ok_or_else(|| Error::new(ErrorCode::Conflict, "Card has no file size"))?;
        let actual = identity::stream(&mut file, io::sink(), || {
            if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                Err(Error::new(ErrorCode::Cancelled, "Trash cancelled"))
            } else {
                Ok(())
            }
        })?;
        if actual != (fingerprint.to_owned(), expected_size) {
            return Err(Error::new(
                ErrorCode::Conflict,
                "Primary file no longer matches the card",
            ));
        }
        identity::unchanged(&path, &file, &stamp)?;
        let intent = TrashIntent {
            id: id.into(),
            owned,
            original: original.into(),
            fingerprint: fingerprint.into(),
            size: expected_size,
            file_id: stamp.id,
            observed_receipt: None,
            receipt: None,
        };
        operations::record(
            library,
            &Intent::Trash(TrashIntent {
                id: intent.id.clone(),
                owned: intent.owned,
                original: intent.original.clone(),
                fingerprint: intent.fingerprint.clone(),
                size: intent.size,
                file_id: stamp.id,
                observed_receipt: None,
                receipt: None,
            }),
        )?;
        let receipt = match operation(&path, &file, &stamp) {
            Ok(receipt) => receipt,
            Err(RecycleError::Before(error)) => {
                // The native operation was never invoked; discard only our intent.
                operations::finalize(library, None)?;
                return Err(error);
            }
            Err(RecycleError::Uncertain(error, receipt)) => {
                let detail = receipt
                    .as_ref()
                    .map(|path| format!("; unverified recycle path: {path}"))
                    .unwrap_or_default();
                if let Some(receipt) = receipt {
                    operations::observe_trash(library, &intent, receipt).map_err(|e| {
                        Error::new(
                            ErrorCode::FileOperationPending,
                            format!("Could not record unverified recycle receipt: {e}{detail}"),
                        )
                    })?;
                }
                return Err(Error::new(
                    ErrorCode::FileOperationPending,
                    format!("Recycle outcome is ambiguous: {error}{detail}"),
                ));
            }
        };
        operations::confirm_trash(library, &intent, receipt).map_err(|e| {
            Error::new(
                ErrorCode::FileOperationPending,
                format!("Could not persist recycle receipt: {e}"),
            )
        })?;
        operations::reconcile(library)?;
        Ok(path.to_string_lossy().into_owned())
    };
    work().map_err(|error| (display, error))
}
fn batch(
    library: &Library,
    ids: &[String],
    cancel: Option<&AtomicBool>,
    mut operation: impl FnMut(&Path, &File, &identity::Stamp) -> Result<String, RecycleError>,
) -> TrashReport {
    let mut report = TrashReport::default();
    for id in ids {
        match one(library, id, cancel, |path, file, stamp| {
            operation(path, file, stamp)
        }) {
            Ok(path) => report.trashed.push(TrashedItem {
                id: id.clone(),
                path,
            }),
            Err((path, error)) => report.failed.push(TrashFailure {
                id: id.clone(),
                path,
                code: error.code().as_str(),
                message: error.to_string(),
            }),
        }
    }
    report
}
impl Library {
    pub fn trash(&self, ids: &[String], cancel: Option<&AtomicBool>) -> TrashReport {
        batch(self, ids, cancel, |path, file, stamp| {
            recycle(path, file, stamp, cancel)
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (tempfile::TempDir, Library, String, PathBuf) {
        let area = tempfile::tempdir().unwrap();
        let library = Library::init(&area.path().join("library")).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
        let report = library.import(crate::ImportRequest {
            sources: vec![fixture.into()],
            ..Default::default()
        });
        let id = report.added[0].id.clone();
        let path = library.root.join(&report.added[0].own_path);
        (area, library, id, path)
    }

    #[test]
    fn external_recycle_refuses_same_bytes_at_replaced_path_before_shell_or_journal() {
        let area = tempfile::tempdir().unwrap();
        let library = Library::init(&area.path().join("library")).unwrap();
        let source = area.path().join("source");
        std::fs::create_dir(&source).unwrap();
        let path = source.join("photo.gif");
        let saved = source.join("preserved.gif");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
        std::fs::copy(fixture, &path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        library.add_source(&source).unwrap();
        assert!(
            library
                .update(Default::default())
                .unwrap()
                .failures
                .is_empty()
        );
        let id = library
            .search(&Default::default(), &Default::default())
            .unwrap()
            .items
            .remove(0)
            .id;
        std::fs::rename(&path, &saved).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        let mut invoked = false;
        let result = one(&library, &id, None, |_, _, _| {
            invoked = true;
            Err(RecycleError::Before(Error::new(
                ErrorCode::Conflict,
                "mock native call",
            )))
        });
        assert!(!invoked, "replacement file must never reach shell recycle");
        assert!(result.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(std::fs::read(&saved).unwrap(), bytes);
        assert_eq!(library.item_info(&id).unwrap().state, "available");
        let connection = db::read(&library.root).unwrap();
        assert_eq!(
            connection
                .query_row("SELECT COUNT(*) FROM pending_file_operation", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn failed_recycle_clears_intent_and_preserves_original() {
        let (_area, library, id, path) = setup();
        let bytes = std::fs::read(&path).unwrap();
        let failure = one(&library, &id, None, |_, _, _| {
            Err(RecycleError::Before(Error::new(
                ErrorCode::AccessDenied,
                "mock recycle failure",
            )))
        })
        .unwrap_err();
        assert_eq!(failure.1.code(), ErrorCode::AccessDenied);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        assert_eq!(
            Library::open(&library.root)
                .unwrap()
                .item_info(&id)
                .unwrap()
                .state,
            "available"
        );
    }
    #[test]
    fn mocked_receipt_is_persisted_before_catalog_finalization() {
        let (_area, library, id, _path) = setup();
        let result = one(&library, &id, None, |_, _, _| {
            Ok("mock shell receipt".into())
        });
        assert!(result.is_ok());
        assert_eq!(
            Library::open(&library.root)
                .unwrap()
                .item_info(&id)
                .unwrap()
                .state,
            "archived"
        );
    }
    #[test]
    fn cancellation_and_partial_batch_keep_per_item_results() {
        let (_area, library, id, path) = setup();
        let flag = AtomicBool::new(true);
        let report = library.trash(&[id.clone(), "missing".into()], Some(&flag));
        assert_eq!(report.failed.len(), 2);
        assert!(report.failed.iter().all(|v| v.code == "cancelled"));
        assert!(path.exists());
        let failure = one(&library, &id, None, |_, _, _| {
            Err(RecycleError::Before(Error::new(
                ErrorCode::Cancelled,
                "mock OS cancelled",
            )))
        })
        .unwrap_err();
        assert_eq!(failure.1.code(), ErrorCode::Cancelled);
        assert!(path.exists());
    }
    #[test]
    fn mocked_partial_batch_preserves_other_card() {
        let (_area, library, first, first_path) = setup();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/pulse.gif");
        let imported = library.import(crate::ImportRequest {
            sources: vec![fixture.into()],
            ..Default::default()
        });
        let second = imported.added[0].id.clone();
        let second_path = library.root.join(&imported.added[0].own_path);
        let mut calls = 0;
        let report = batch(
            &library,
            &[first.clone(), second.clone()],
            None,
            |_, _, _| {
                calls += 1;
                if calls == 1 {
                    Ok("mock receipt".into())
                } else {
                    Err(RecycleError::Before(Error::new(
                        ErrorCode::AccessDenied,
                        "mock rejection",
                    )))
                }
            },
        );
        assert_eq!(report.trashed.len(), 1);
        assert_eq!(report.failed.len(), 1);
        assert_eq!(library.item_info(&first).unwrap().state, "archived");
        assert_eq!(library.item_info(&second).unwrap().state, "available");
        assert!(first_path.exists() && second_path.exists());
    }
    #[test]
    fn wrong_receipt_keeps_intent_pending_and_records_observed_path() {
        let (_area, library, id, path) = setup();
        let original = std::fs::read(&path).unwrap();
        let moved = path.with_file_name("original-moved.gif");
        let result = one(&library, &id, None, |_, _, _| {
            std::fs::rename(&path, &moved).unwrap();
            std::fs::write(&path, b"replacement fixture").unwrap();
            Err(RecycleError::Uncertain(
                Error::new(ErrorCode::Conflict, "receipt identity mismatch"),
                Some("mock-recycle-path".into()),
            ))
        })
        .unwrap_err();
        assert_eq!(result.1.code(), ErrorCode::FileOperationPending);
        assert_eq!(std::fs::read(&moved).unwrap(), original);
        assert_eq!(std::fs::read(&path).unwrap(), b"replacement fixture");
        let db = db::read(&library.root).unwrap();
        let json: String = db
            .query_row(
                "SELECT intent FROM pending_file_operation WHERE singleton=1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(json.contains("mock-recycle-path"));
        drop(db);
        let pending = Library::open(&library.root).unwrap_err();
        assert_eq!(pending.code(), ErrorCode::FileOperationPending);
        assert!(pending.to_string().contains("mock-recycle-path"));
        assert!(pending.to_string().contains(&path.display().to_string()));
        assert_eq!(std::fs::read(path).unwrap(), b"replacement fixture");
    }
    #[test]
    #[ignore = "sends a newly created isolated fixture to Windows Recycle Bin"]
    fn windows_recycle_checks_receipt_identity() {
        let (_area, library, id, path) = setup();
        let report = library.trash(std::slice::from_ref(&id), None);
        assert_eq!(report.trashed.len(), 1, "{:?}", report.failed);
        assert!(report.failed.is_empty());
        assert!(!path.exists());
        assert_eq!(library.item_info(&id).unwrap().state, "archived");
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
        std::fs::copy(fixture, &path).unwrap();
        library.update(crate::UpdateRequest::default()).unwrap();
        let restored = library.item_info(&id).unwrap();
        assert_eq!(restored.state, "available");
        assert!(restored.own_path.is_some());
        assert!(
            library
                .notifications()
                .unwrap()
                .iter()
                .any(|entry| entry.kind == "own_restored" && entry.unread)
        );
    }
}
