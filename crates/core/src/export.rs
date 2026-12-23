use serde::Serialize;
use std::{collections::HashSet, path::PathBuf, sync::atomic::AtomicBool};

use crate::{Error, ErrorCode, Library};

/// A verified original. Keep this value alive until the transfer has finished.
/// On Linux the descriptor pins an inode, not its contents or its directory
/// entry. A file URI is a live pathname, not a byte snapshot.
#[derive(Debug, Serialize)]
pub struct ExportFile {
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub media_type: String,
    #[cfg(any(windows, target_os = "linux"))]
    #[serde(skip)]
    _file: std::fs::File,
    #[cfg(any(windows, target_os = "linux"))]
    #[serde(skip)]
    _directories: Vec<std::fs::File>,
    #[cfg(target_os = "linux")]
    #[serde(skip)]
    fingerprint: String,
    #[cfg(target_os = "linux")]
    #[serde(skip)]
    size: u64,
}

#[cfg(target_os = "linux")]
impl ExportFile {
    /// Capture bounded bytes from the verified descriptor, and independently
    /// verify the digest after reading. Never reopen the mutable pathname.
    pub(crate) fn pixel_bytes(&self, limit: usize) -> Result<Vec<u8>, Error> {
        use std::io::{Read, Seek};
        let changed = || {
            Error::new(
                ErrorCode::SourceChanged,
                "Original changed during clipboard capture",
            )
        };
        if self.size > limit as u64 {
            return Err(Error::new(
                ErrorCode::UnsupportedMedia,
                "Clipboard file too large",
            ));
        }
        let mut file = self._file.try_clone()?;
        let initial = crate::identity::stamp(&file)?;
        if initial.size != self.size {
            return Err(changed());
        }
        file.rewind()?;
        let mut bytes = Vec::new();
        // One extra byte detects growth without allocating beyond the input cap + 1.
        let (digest, size) = refshelf_platform_linux::stream::<Error>(
            &mut (&mut file).take(self.size + 1),
            &mut bytes,
            || Ok(()),
            |_| {},
        )?;
        if digest != self.fingerprint
            || size != self.size
            || crate::identity::stamp(&file)? != initial
        {
            return Err(changed());
        }
        Ok(bytes)
    }
}

#[derive(Debug, Serialize)]
pub struct ExportFailure {
    pub id: String,
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Default, Serialize)]
pub struct ExportReport {
    pub files: Vec<ExportFile>,
    pub failed: Vec<ExportFailure>,
}

impl Library {
    pub fn resolve_export(
        &self,
        ids: &[String],
        cancel: Option<&AtomicBool>,
    ) -> Result<ExportReport, Error> {
        if ids.is_empty() || ids.iter().any(|id| id.is_empty() || id.contains('\0')) {
            return Err(Error::new(
                ErrorCode::InvalidAssignment,
                "Select at least one valid item",
            ));
        }
        let mut report = ExportReport::default();
        let mut seen = HashSet::new();
        for id in ids {
            if !seen.insert(id) {
                continue;
            }
            match resolve(self, id, cancel) {
                Ok(file) => report.files.push(file),
                Err(error) => report.failed.push(ExportFailure {
                    id: id.clone(),
                    code: error.code().as_str(),
                    message: error.to_string(),
                }),
            }
        }
        Ok(report)
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn resolve(
    _library: &Library,
    _id: &str,
    _cancel: Option<&AtomicBool>,
) -> Result<ExportFile, Error> {
    Err(Error::new(
        ErrorCode::UnsupportedPlatform,
        "Native media export requires Windows",
    ))
}

#[cfg(any(windows, target_os = "linux"))]
fn resolve(library: &Library, id: &str, cancel: Option<&AtomicBool>) -> Result<ExportFile, Error> {
    use crate::{identity, item, operations};
    use rusqlite::{OptionalExtension, params};
    use std::{io, path::Path, sync::atomic::Ordering};

    let check = || {
        if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            Err(Error::new(ErrorCode::Cancelled, "Export cancelled"))
        } else {
            Ok(())
        }
    };
    check()?;
    let (card, source_root) = library.catalog_read(|connection| {
        let card = item::read(connection, id)?;
        if card.state != "available" {
            return Err(Error::new(
                ErrorCode::SourceUnavailable,
                "Primary file is unavailable",
            ));
        }
        let source_root = if card.own_path.is_none() {
            let path = card.external_path.as_deref().ok_or_else(|| {
                Error::new(ErrorCode::SourceUnavailable, "Card has no primary file")
            })?;
            let root: Option<String> = connection
                .query_row(
                    "SELECT s.path FROM source_files f JOIN sources s ON s.id=f.source_id
                     WHERE f.card_id=?1 AND f.path=?2 AND f.availability='available' AND s.enabled=1
                     ORDER BY s.id LIMIT 1",
                    params![id, path],
                    |row| row.get(0),
                )
                .optional()?;
            Some(root.ok_or_else(|| {
                Error::new(
                    ErrorCode::SourceUnavailable,
                    "Primary path is not available in an enabled source",
                )
            })?)
        } else {
            None
        };
        Ok((card, source_root))
    })?;
    let path = if let Some(owned) = card.own_path.as_deref() {
        operations::own_file(library, owned)?
    } else {
        operations::external_path(card.external_path.as_deref().expect("checked above"))?
    };
    let parent = path
        .parent()
        .ok_or_else(|| Error::new(ErrorCode::SourceUnavailable, "Primary path has no parent"))?;
    let directories = identity::directories(parent)?;
    let mut file = identity::open(&path)?;
    if let Some(root) = source_root.as_deref()
        && !path
            .canonicalize()?
            .starts_with(Path::new(root).canonicalize()?)
    {
        return Err(Error::new(
            ErrorCode::SourceUnavailable,
            "Primary path is outside its enabled source",
        ));
    }
    let stamp = identity::stamp(&file)?;
    let expected_hash = card
        .fingerprint
        .as_deref()
        .ok_or_else(|| Error::new(ErrorCode::Conflict, "Card has no verified fingerprint"))?;
    let expected_size = card
        .byte_size
        .and_then(|size| u64::try_from(size).ok())
        .ok_or_else(|| Error::new(ErrorCode::Conflict, "Card has no verified length"))?;
    if stamp.size != expected_size {
        return Err(Error::new(
            ErrorCode::SourceChanged,
            "Primary file no longer matches the card; refresh the source",
        ));
    }
    let (digest, actual_size) = identity::stream(&mut file, io::sink(), check)?;
    if digest != expected_hash || actual_size != expected_size {
        return Err(Error::new(
            ErrorCode::SourceChanged,
            "Primary file no longer matches the card; refresh the source",
        ));
    }
    identity::unchanged(&path, &file, &stamp)?;
    let name = path
        .file_name()
        .and_then(|component| component.to_str())
        .ok_or_else(|| Error::new(ErrorCode::InvalidName, "Invalid source file name"))?
        .to_owned();
    let media_type = card
        .media_type
        .filter(|kind| {
            matches!(
                kind.as_str(),
                "jpeg" | "png" | "webp" | "gif" | "heic" | "heif" | "mp4" | "webm"
            )
        })
        .ok_or_else(|| Error::new(ErrorCode::UnsupportedMedia, "Unknown catalog media format"))?;
    Ok(ExportFile {
        id: id.to_owned(),
        path,
        name,
        media_type,
        _file: file,
        _directories: directories,
        #[cfg(target_os = "linux")]
        fingerprint: expected_hash.to_owned(),
        #[cfg(target_os = "linux")]
        size: expected_size,
    })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::ImportRequest;
    use std::{fs, path::Path};

    #[test]
    fn export_pins_original_and_rejects_changed_or_missing_selection() {
        let temporary = tempfile::tempdir().unwrap();
        let library = Library::init(&temporary.path().join("library")).unwrap();
        let asset = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
        let imported = library.import(ImportRequest {
            sources: vec![asset.clone().into()],
            ..Default::default()
        });
        let card = &imported.added[0];
        let report = library
            .resolve_export(&[card.id.clone(), "unknown".into()], None)
            .unwrap();
        assert_eq!(report.files[0].id, card.id);
        assert_eq!(report.files[0].media_type, "gif");
        assert_eq!(
            fs::read(&report.files[0].path).unwrap(),
            fs::read(&asset).unwrap()
        );
        assert_eq!(report.failed[0].code, "item_not_found");
        let path = report.files[0].path.clone();
        let mut changed = fs::read(&path).unwrap();
        changed[13] ^= 1;
        assert!(fs::OpenOptions::new().write(true).open(&path).is_err());
        drop(report);
        fs::write(&path, &changed).unwrap();
        let report = library
            .resolve_export(std::slice::from_ref(&card.id), None)
            .unwrap();
        assert!(report.files.is_empty());
        assert_eq!(report.failed[0].code, "source_changed");
        assert_eq!(fs::read(path).unwrap(), changed);
    }

    #[test]
    fn export_external_resolves_real_source_and_never_uses_preview() {
        let temporary = tempfile::tempdir().unwrap();
        let library = Library::init(&temporary.path().join("library")).unwrap();
        let folder = temporary.path().join("external");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("physical.gif");
        let asset = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/pulse.gif");
        fs::copy(&asset, &path).unwrap();
        let source = library.add_source(&folder).unwrap();
        assert!(
            library
                .update(Default::default())
                .unwrap()
                .failures
                .is_empty()
        );
        let search = library
            .search(&Default::default(), &Default::default())
            .unwrap();
        let id = search.items[0].id.clone();
        let report = library
            .resolve_export(std::slice::from_ref(&id), None)
            .unwrap();
        assert!(report.failed.is_empty());
        assert_eq!(
            report.files[0].path.canonicalize().unwrap(),
            path.canonicalize().unwrap()
        );
        assert_eq!(report.files[0].name, "physical.gif");
        drop(report);
        library.remove_source(&source.id).unwrap();
        let report = library.resolve_export(&[id], None).unwrap();
        assert!(report.files.is_empty());
        assert_eq!(report.failed[0].code, "source_unavailable");
        assert_eq!(fs::read(path).unwrap(), fs::read(asset).unwrap());
    }
}

#[cfg(all(test, target_os = "linux"))]
mod linux_tests {
    use super::*;
    use crate::ImportRequest;
    use std::fs;

    #[test]
    fn pixel_capture_reads_verified_descriptor_not_replacement_path() {
        let temp = tempfile::tempdir().unwrap();
        let library = Library::init(&temp.path().join("library")).unwrap();
        let original = temp.path().join("original.png");
        let replacement = temp.path().join("replacement.png");
        image::RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255]))
            .save(&original)
            .unwrap();
        image::RgbaImage::from_pixel(2, 2, image::Rgba([0, 255, 0, 255]))
            .save(&replacement)
            .unwrap();
        let original_bytes = fs::read(&original).unwrap();
        let replacement_bytes = fs::read(&replacement).unwrap();
        assert_ne!(original_bytes, replacement_bytes);
        let imported = library.import(ImportRequest {
            sources: vec![original.into()],
            ..Default::default()
        });
        let id = imported.added[0].id.clone();
        let mut report = library.resolve_export(&[id], None).unwrap();
        assert!(report.failed.is_empty());
        let file = report.files.pop().unwrap();
        let moved = file.path.with_extension("old");
        fs::rename(&file.path, &moved).unwrap();
        fs::copy(&replacement, &file.path).unwrap();

        // The catalog path now contains unrelated bytes. Capture must still use
        // the pinned descriptor and verify the originally recorded fingerprint.
        assert_eq!(file.pixel_bytes(1024 * 1024).unwrap(), original_bytes);
        assert!(file.pixel_bytes(1).is_err());
        assert_eq!(fs::read(&file.path).unwrap(), replacement_bytes);

        // A write to the original inode invalidates capture even if its length
        // and path have not changed. No clipboard I/O occurs in this test.
        let mut changed = original_bytes;
        changed[0] ^= 1;
        fs::write(&moved, &changed).unwrap();
        assert_eq!(
            file.pixel_bytes(1024 * 1024).unwrap_err().code(),
            ErrorCode::SourceChanged
        );
    }
}
