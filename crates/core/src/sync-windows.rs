use super::{SourcePhase, SourceProgress, UpdateFailure, UpdateReport, UpdateRequest};
use crate::{
    Error, ErrorCode, ImportRequest, Library, catalog, db, identity, media, operations, sources,
};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use std::{
    collections::HashSet,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

struct OwnedReturn {
    id: String,
    relative: String,
    original_fingerprint: Option<String>,
    current_fingerprint: Option<String>,
    external_path: Option<String>,
}
fn failure(report: &mut UpdateReport, source: &str, path: &Path, error: Error) {
    report.failures.push(UpdateFailure {
        source_id: source.into(),
        path: path.to_string_lossy().into_owned(),
        code: error.code().as_str(),
        message: error.to_string(),
    });
}
fn cancelled(request: &UpdateRequest<'_>) -> bool {
    request
        .cancel
        .is_some_and(|flag| flag.load(Ordering::Relaxed))
}
fn supported(path: &Path) -> bool {
    path.extension()
        .and_then(|v| v.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "jfif" | "png" | "webp" | "gif" | "heic" | "heif" | "mp4" | "webm"
            )
        })
}
fn walk(
    root: &Path,
    source: &str,
    request: &UpdateRequest<'_>,
    report: &mut UpdateReport,
    files: &mut Vec<PathBuf>,
) -> bool {
    if cancelled(request) {
        failure(
            report,
            source,
            root,
            Error::new(ErrorCode::Cancelled, "Update cancelled"),
        );
        return false;
    }
    let _directories = match identity::directories(root) {
        Ok(guards) => guards,
        Err(error) => {
            failure(report, source, root, error);
            return false;
        }
    };
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) => {
            failure(report, source, root, e.into());
            return false;
        }
    };
    let mut complete = true;
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                failure(report, source, root, e.into());
                complete = false;
                continue;
            }
        };
        let path = entry.path();
        let metadata = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) => {
                failure(report, source, &path, e.into());
                complete = false;
                continue;
            }
        };
        #[cfg(windows)]
        let alias = {
            use std::os::windows::fs::MetadataExt;
            metadata.file_attributes() & 0x400 != 0
        };
        #[cfg(target_os = "linux")]
        let alias = identity::is_alias(&metadata);
        if alias {
            failure(
                report,
                source,
                &path,
                Error::new(ErrorCode::InvalidDestination, "Reparse point skipped"),
            );
            complete = false;
            continue;
        }
        if metadata.is_dir() {
            complete &= walk(&path, source, request, report, files);
        } else if metadata.is_file() && supported(&path) {
            files.push(path.clone());
        }
        if cancelled(request) {
            failure(
                report,
                source,
                &path,
                Error::new(ErrorCode::Cancelled, "Update cancelled"),
            );
            return false;
        }
    }
    complete
}

// Keep the verified primary and its ancestors open until the transaction
// commits, so a matching external file cannot change while it is detached.
fn pin_external_primary(
    tx: &rusqlite::Connection,
    card_id: &str,
    external: &str,
    fingerprint: &str,
    request: &UpdateRequest<'_>,
) -> Result<(Vec<File>, File), Error> {
    let root: Option<String> = tx.query_row(
        "SELECT s.path FROM source_files f JOIN sources s ON s.id=f.source_id WHERE f.card_id=?1 AND f.path=?2 AND s.enabled=1 ORDER BY s.id LIMIT 1",
        params![card_id, external], |row| row.get(0),
    ).optional()?;
    let root = root.ok_or_else(|| {
        Error::new(
            ErrorCode::SourceUnavailable,
            "Primary has no enabled source",
        )
    })?;
    let path = operations::external_path(external)?;
    let parent = path
        .parent()
        .ok_or_else(|| Error::new(ErrorCode::InvalidDestination, "Primary has no parent"))?;
    if !path.starts_with(&root) {
        return Err(Error::new(
            ErrorCode::InvalidDestination,
            "Primary is outside its source",
        ));
    }
    let directories = identity::directories(parent)?;
    if sources::regular_directory_chain(Path::new(&root))? != Path::new(&root)
        || sources::regular_directory_chain(parent)? != parent
    {
        return Err(Error::new(
            ErrorCode::SourceChanged,
            "Primary directory changed",
        ));
    }
    let mut file = identity::open(&path)?;
    let stamp = identity::stamp(&file)?;
    let (actual, _) = identity::stream(&mut file, io::sink(), || {
        if cancelled(request) {
            Err(Error::new(ErrorCode::Cancelled, "Update cancelled"))
        } else {
            Ok(())
        }
    })?;
    identity::unchanged(&path, &file, &stamp)?;
    if actual != fingerprint {
        return Err(Error::new(
            ErrorCode::Conflict,
            "External primary content has changed",
        ));
    }
    Ok((directories, file))
}
pub(crate) fn switch_available(tx: &rusqlite::Connection) -> Result<(), Error> {
    // A stored alternate is only selected after re-opening and hashing its current bytes.
    let missing: Vec<(String, String, i64)> = {
        let mut s=tx.prepare("SELECT id,fingerprint,byte_size FROM cards WHERE own_path IS NULL AND state IN ('missing','source_unavailable') AND fingerprint IS NOT NULL AND byte_size IS NOT NULL")?;
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?
    };
    for (id, fingerprint, size) in missing {
        let candidates: Vec<(String, String, String)> = {
            let mut s=tx.prepare("SELECT f.source_id,s.path,f.path FROM source_files f JOIN sources s ON s.id=f.source_id WHERE f.card_id=?1 AND s.enabled=1 AND f.availability='available' ORDER BY f.source_id,f.path")?;
            s.query_map([&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<Result<_, _>>()?
        };
        for (source, root, path) in candidates {
            let path_obj = Path::new(&path);
            let Some(parent) = path_obj.parent() else {
                continue;
            };
            if !path_obj.starts_with(&root)
                || sources::regular_directory_chain(Path::new(&root)).is_err()
                || sources::regular_directory_chain(parent).is_err()
            {
                continue;
            }
            let Ok(_directories) = identity::directories(parent) else {
                continue;
            };
            let Ok(file) = identity::verify(path_obj, &fingerprint, size as u64) else {
                continue;
            };
            let stamp = identity::stamp(&file)?;
            if identity::unchanged(path_obj, &file, &stamp).is_err() {
                continue;
            }
            let name = path_obj.file_name().unwrap_or_default().to_string_lossy();
            tx.execute("UPDATE cards SET external_path=?2,name=?3,state='available',state_reason=NULL WHERE id=?1",params![id,path,name])?;
            let notice = catalog::new_id(tx)?;
            tx.execute("INSERT INTO notifications(id,card_id,source_id,kind,path) VALUES(?1,?2,?3,'primary_changed',?4)",params![notice,id,source,path])?;
            break;
        }
    }
    Ok(())
}

impl Library {
    pub fn update(&self, request: UpdateRequest<'_>) -> Result<UpdateReport, Error> {
        let _guard = operations::lock(self)?;
        operations::reconcile(self)?;
        let mut connection = db::write(&self.root, &self.id)?;
        let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        catalog::ready(&tx, self)?;
        let roots: Vec<(String, String, i64)> = {
            let mut statement=tx.prepare("SELECT id,path,generation FROM sources WHERE enabled=1 AND (?1 IS NULL OR id=?1) ORDER BY id")?;
            statement
                .query_map([request.source_id.as_deref()], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?
                .collect::<Result<_, _>>()?
        };
        if request.source_id.is_some() && roots.is_empty() {
            return Err(Error::new(
                ErrorCode::InvalidAssignment,
                "Unknown enabled source",
            ));
        }
        let mut report = UpdateReport::default();
        let source_count = roots.len();
        let emit = |phase, source_index, attempted, source_work: Option<(usize, usize)>| {
            if let Some(progress) = request.source_progress {
                progress(SourceProgress {
                    phase,
                    attempted,
                    source_count,
                    source_index,
                    source_attempted: source_work.map(|(done, _)| done),
                    source_total: source_work.map(|(_, total)| total),
                });
            }
        };
        let mut attempted = 0;
        emit(
            SourcePhase::Discovering,
            (source_count != 0).then_some(1),
            attempted,
            None,
        );
        let before = tx.total_changes();
        let mut pinned_external: Vec<(Vec<File>, File)> = Vec::new();
        // Restoring an owned file uses only its recorded path, never a scan of
        // the library's service directories.
        let owned_returns: Vec<OwnedReturn> = {
            let mut s=tx.prepare("SELECT id,last_own_path,last_own_fingerprint,fingerprint,external_path FROM cards WHERE own_path IS NULL AND last_own_path IS NOT NULL")?;
            s.query_map([], |r| {
                Ok(OwnedReturn {
                    id: r.get(0)?,
                    relative: r.get(1)?,
                    original_fingerprint: r.get(2)?,
                    current_fingerprint: r.get(3)?,
                    external_path: r.get(4)?,
                })
            })?
            .collect::<Result<_, _>>()?
        };
        for OwnedReturn {
            id,
            relative,
            original_fingerprint,
            current_fingerprint,
            external_path,
        } in owned_returns
        {
            if cancelled(&request) {
                failure(
                    &mut report,
                    "",
                    &self.root,
                    Error::new(ErrorCode::Cancelled, "Update cancelled"),
                );
                break;
            }
            let path = match operations::own_file(self, &relative) {
                Ok(path) => path,
                Err(_) => continue,
            };
            let Some(parent) = path.parent() else {
                continue;
            };
            let Ok(_directories) = identity::directories(parent) else {
                continue;
            };
            let mut file = match identity::open(&path) {
                Ok(file) => file,
                Err(_) => continue,
            };
            let Some(fingerprint) = original_fingerprint else {
                report.warnings.push(UpdateFailure {source_id:String::new(),path:path.to_string_lossy().into_owned(),code:"owned_restore_unverified",message:format!("Card {id}: original fingerprint is unavailable; preserve the file and card for manual review")});
                continue;
            };
            let expected = identity::stamp(&file)?;
            let (actual, size) = identity::stream(&mut file, io::sink(), || {
                if cancelled(&request) {
                    Err(Error::new(ErrorCode::Cancelled, "Update cancelled"))
                } else {
                    Ok(())
                }
            })?;
            if actual != fingerprint {
                report.warnings.push(UpdateFailure {
                    source_id: String::new(),
                    path: path.to_string_lossy().into_owned(),
                    code: "owned_restore_conflict",
                    message: format!("Known owned path for card {id} contains different bytes"),
                });
                continue;
            }
            if current_fingerprint.as_deref() != Some(fingerprint.as_str()) {
                report.warnings.push(UpdateFailure {source_id:String::new(),path:path.to_string_lossy().into_owned(),code:"owned_restore_diverged",message:format!("Card {id} now has different content at {}; its historical own file was not merged",external_path.as_deref().unwrap_or("an unavailable path"))});
                continue;
            }
            let external_guard = if let Some(external) = external_path.as_deref() {
                match pin_external_primary(&tx, &id, external, &fingerprint, &request) {
                    Ok(guard) => Some(guard),
                    Err(error) => {
                        if error.code() == ErrorCode::Cancelled {
                            failure(&mut report, "", &path, error);
                            break;
                        }
                        let code = if error.code() == ErrorCode::Conflict {
                            "owned_restore_diverged"
                        } else {
                            "owned_restore_unverified"
                        };
                        report.warnings.push(UpdateFailure {
                            source_id: String::new(), path: path.to_string_lossy().into_owned(), code,
                            message: format!("Card {id}: cannot safely detach external primary {external}: {error}"),
                        });
                        continue;
                    }
                }
            } else {
                None
            };
            let media = match media::validate(
                &path,
                &ImportRequest {
                    ffmpeg: request.ffmpeg.clone(),
                    heif_directory: request.heif_directory.clone(),
                    cancel: request.cancel,
                    ..Default::default()
                },
            ) {
                Ok(media) => media,
                Err(error) => {
                    failure(&mut report, "", &path, error);
                    continue;
                }
            };
            identity::unchanged(&path, &file, &expected)?;
            tx.execute("UPDATE cards SET own_path=?2,last_own_path=NULL,last_own_fingerprint=NULL,external_path=NULL,state='available',state_reason=NULL,archived_fingerprint=NULL,fingerprint=?3,byte_size=?4,media_type=?5,width=?6,height=?7 WHERE id=?1 AND own_path IS NULL",params![id,relative,fingerprint,size as i64,media.kind,media.width,media.height])?;
            tx.execute("DELETE FROM source_files WHERE card_id=?1", [&id])?;
            let notice = catalog::new_id(&tx)?;
            tx.execute(
                "INSERT INTO notifications(id,card_id,kind,path) VALUES(?1,?2,'own_restored',?3)",
                params![notice, id, path.to_string_lossy()],
            )?;
            report.updated += 1;
            if let Some(guard) = external_guard {
                pinned_external.push(guard);
            }
        }
        for (index, (source, root, generation)) in roots.into_iter().enumerate() {
            let source_index = Some(index + 1);
            if index != 0 {
                emit(SourcePhase::Discovering, source_index, attempted, None);
            }
            let root = PathBuf::from(root);
            let mut files = Vec::new();
            if let Err(error) = sources::regular_directory_chain(&root) {
                let state = match error.code() {
                    ErrorCode::AccessDenied => "permission_denied",
                    ErrorCode::InvalidDestination => "unverified",
                    _ => "root_offline",
                };
                failure(&mut report, &source, &root, error);
                tx.execute(
                    "UPDATE sources SET availability=?2 WHERE id=?1 AND availability!=?2",
                    params![source, state],
                )?;
                tx.execute(
                    "UPDATE source_files SET availability=?2 WHERE source_id=?1",
                    params![source, state],
                )?;
                tx.execute("UPDATE cards SET state='source_unavailable',state_reason=?2 WHERE own_path IS NULL AND state!='archived' AND external_path IN (SELECT path FROM source_files WHERE source_id=?1)",params![source,state])?;
                continue;
            }
            let was_offline: bool = tx.query_row(
                "SELECT availability='root_offline' FROM sources WHERE id=?1",
                [&source],
                |r| r.get(0),
            )?;
            if was_offline {
                let notice = catalog::new_id(&tx)?;
                tx.execute("INSERT INTO notifications(id,source_id,kind,path) VALUES(?1,?2,'source_online',?3)",params![notice,source,root.to_string_lossy()])?;
            }
            tx.execute(
                "UPDATE sources SET availability='online' WHERE id=?1 AND availability!='online'",
                [&source],
            )?;
            tx.execute(
                "UPDATE source_files SET availability='unverified' WHERE source_id=?1",
                [&source],
            )?;
            let mut complete = walk(&root, &source, &request, &mut report, &mut files);
            let mut seen = HashSet::new();
            let source_total = files.len();
            let source_start = attempted;
            let mut last_attempted = attempted;
            let mut last_progress: Option<Instant> = None;
            emit(
                SourcePhase::Indexing,
                source_index,
                attempted,
                Some((0, source_total)),
            );
            for path in files {
                if cancelled(&request) {
                    failure(
                        &mut report,
                        &source,
                        &path,
                        Error::new(ErrorCode::Cancelled, "Update cancelled"),
                    );
                    complete = false;
                    break;
                }
                if let Some(progress) = request.progress {
                    progress(&path);
                }
                let counters = (
                    report.scanned,
                    report.added,
                    report.updated,
                    report.warnings.len(),
                );
                tx.execute_batch("SAVEPOINT source_item")?;
                let result = (|| -> Result<(), Error> {
                    let path_text = path
                        .to_str()
                        .ok_or_else(|| Error::new(ErrorCode::InvalidName, "Path is not Unicode"))?;
                    let parent = path.parent().ok_or_else(|| {
                        Error::new(ErrorCode::InvalidDestination, "Source file has no parent")
                    })?;
                    // Pinning already opens and verifies each normal ancestor
                    // without delete share. Don't reopen every component just
                    // to check it again on entry; keep the canonical boundary
                    // here and the full post-read path verification below.
                    let _directories = identity::directories(parent)?;
                    let resolved_parent = fs::canonicalize(parent)?;
                    if resolved_parent != parent || !parent.starts_with(&root) {
                        return Err(Error::new(
                            ErrorCode::InvalidDestination,
                            "Source path changed or leaves its root",
                        ));
                    }
                    let mut file = identity::open(&path)?;
                    let stamp = identity::stamp(&file)?;
                    let (fingerprint, size) = identity::stream(&mut file, io::sink(), || {
                        if cancelled(&request) {
                            Err(Error::new(ErrorCode::Cancelled, "Update cancelled"))
                        } else {
                            Ok(())
                        }
                    })?;
                    let media = media::validate_with_open_file(
                        &path,
                        &mut file,
                        &ImportRequest {
                            ffmpeg: request.ffmpeg.clone(),
                            heif_directory: request.heif_directory.clone(),
                            cancel: request.cancel,
                            ..Default::default()
                        },
                        request
                            .video_validation
                            .unwrap_or(crate::VideoValidation::Full),
                    )?;
                    identity::unchanged(&path, &file, &stamp)?;
                    if sources::regular_directory_chain(parent)? != parent {
                        return Err(Error::new(
                            ErrorCode::SourceChanged,
                            "Source directory changed during scan",
                        ));
                    }
                    let file_id = serde_json::to_string(&stamp.id)
                        .map_err(|e| Error::new(ErrorCode::Storage, e.to_string()))?;
                    let existing: Option<String> = tx
                        .query_row(
                            "SELECT f.card_id FROM source_files f JOIN cards c ON c.id=f.card_id WHERE f.source_id=?1 AND f.path=?2 AND (c.state!='archived' OR c.archived_fingerprint=?3)",
                            params![source, path_text, fingerprint],
                            |r| r.get(0),
                        )
                        .optional()?;
                    let matched = if existing.is_some() {
                        existing
                    } else {
                        let rows: Vec<(String, String)> = {
                            #[cfg(windows)]
                            let identity_query = "SELECT f.card_id,f.path FROM source_files f JOIN cards c ON c.id=f.card_id WHERE f.source_id=?1 AND f.file_identity=?2 AND (c.state!='archived' OR c.archived_fingerprint=?3)";
                            // Linux inode numbers can be reused after unlink. Identity
                            // alone cannot establish that the rediscovered path is the
                            // same file: require both recorded source and card content.
                            #[cfg(target_os = "linux")]
                            let identity_query = "SELECT f.card_id,f.path FROM source_files f JOIN cards c ON c.id=f.card_id WHERE f.source_id=?1 AND f.file_identity=?2 AND f.fingerprint=?3 AND ((c.state!='archived' AND c.fingerprint=?3) OR (c.state='archived' AND c.archived_fingerprint=?3))";
                            let mut s = tx.prepare(identity_query)?;
                            s.query_map(params![source, file_id, fingerprint], |r| {
                                Ok((r.get(0)?, r.get(1)?))
                            })?
                            .collect::<Result<_, _>>()?
                        };
                        let old: Vec<_> = rows
                            .into_iter()
                            .filter(|(_, old)| {
                                fs::symlink_metadata(old)
                                    .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
                            })
                            .collect();
                        if old.len() > 1 {
                            return Err(Error::new(ErrorCode::Conflict, "Ambiguous file identity"));
                        }
                        if let Some((id, old_path)) = old.into_iter().next() {
                            tx.execute(
                                "DELETE FROM source_files WHERE source_id=?1 AND path=?2",
                                params![source, old_path],
                            )?;
                            tx.execute("UPDATE cards SET external_path=?2,name=?3 WHERE id=?1 AND external_path=?4",params![id,path_text,path.file_name().unwrap().to_string_lossy(),old_path])?;
                            Some(id)
                        } else {
                            None
                        }
                    };
                    let id = if let Some(id) = matched {
                        id
                    } else {
                        let ids: Vec<(String, Option<String>)> = {
                            let mut s=tx.prepare("SELECT id,own_path FROM cards WHERE (state!='archived' AND fingerprint=?1) OR (state='archived' AND archived_fingerprint=?1) ORDER BY id")?;
                            s.query_map([&fingerprint], |r| Ok((r.get(0)?, r.get(1)?)))?
                                .collect::<Result<_, _>>()?
                        };
                        if ids.len() > 1 {
                            return Err(Error::new(
                                ErrorCode::Conflict,
                                "Content matches multiple cards; no automatic merge",
                            ));
                        }
                        if let Some((id, owned)) = ids.into_iter().next() {
                            if let Some(owned) = owned {
                                let owned_path = operations::own_file(self, &owned)?;
                                let owned_file = identity::verify(&owned_path, &fingerprint, size)
                                    .map_err(|error| {
                                        Error::new(
                                            ErrorCode::Conflict,
                                            format!("Owned card {id} needs repair: {error}"),
                                        )
                                    })?;
                                let owned_stamp = identity::stamp(&owned_file)?;
                                identity::unchanged(&owned_path, &owned_file, &owned_stamp)?;
                                seen.insert(path_text.to_owned());
                                report.scanned += 1;
                                return Ok(());
                            }
                            id
                        } else {
                            let id = catalog::new_id(&tx)?;
                            let name = path.file_name().unwrap().to_string_lossy().into_owned();
                            tx.execute("INSERT INTO cards(id,name,original_name,state,external_path,fingerprint,byte_size,media_type,width,height) VALUES(?1,?2,?2,'available',?3,?4,?5,?6,?7,?8)",params![id,name,path_text,fingerprint,size as i64,media.kind,media.width,media.height])?;
                            report.added += 1;
                            id
                        }
                    };
                    let card_primary: (Option<String>, Option<String>) = tx.query_row(
                        "SELECT external_path,fingerprint FROM cards WHERE id=?1",
                        [&id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?;
                    if card_primary
                        .0
                        .as_deref()
                        .is_some_and(|primary| primary != path_text)
                        && card_primary
                            .1
                            .as_deref()
                            .is_some_and(|old| old != fingerprint)
                    {
                        return Err(Error::new(
                            ErrorCode::Conflict,
                            "A previously identical alternate changed; it cannot be reassigned automatically",
                        ));
                    }
                    if card_primary.0.as_deref() == Some(path_text)
                        && card_primary
                            .1
                            .as_deref()
                            .is_some_and(|old| old != fingerprint)
                    {
                        tx.execute("UPDATE source_files SET availability='unverified' WHERE card_id=?1 AND path!=?2",params![id,path_text])?;
                    }
                    let previous: (String, Option<String>) = tx.query_row(
                        "SELECT state,state_reason FROM cards WHERE id=?1",
                        [&id],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?;
                    if previous.0 == "archived" {
                        let notification = catalog::new_id(&tx)?;
                        tx.execute("INSERT INTO notifications(id,card_id,source_id,kind,path) VALUES(?1,?2,?3,?4,?5)",params![notification,id,source,if previous.1.as_deref() == Some("source_removed") { "source_readded" } else { "rediscovered" },path_text])?;
                        tx.execute("UPDATE cards SET external_path=?2,name=?3,archived_fingerprint=NULL WHERE id=?1",params![id,path_text,path.file_name().unwrap().to_string_lossy()])?;
                    }
                    let collision: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM cards WHERE id!=?1 AND fingerprint=?2)",
                        params![id, fingerprint],
                        |r| r.get(0),
                    )?;
                    if collision {
                        report.warnings.push(UpdateFailure {
                            source_id: source.clone(),
                            path: path_text.into(),
                            code: "content_conflict",
                            message: format!(
                                "Card {id} now matches another card; metadata was not merged"
                            ),
                        });
                    }
                    tx.execute("INSERT INTO source_files(source_id,path,card_id,file_identity,fingerprint,availability) VALUES(?1,?2,?3,?4,?5,'available') ON CONFLICT(source_id,path) DO UPDATE SET card_id=excluded.card_id,file_identity=excluded.file_identity,fingerprint=excluded.fingerprint,availability='available'",params![source,path_text,id,file_id,fingerprint])?;
                    tx.execute("UPDATE cards SET fingerprint=?2,byte_size=?3,media_type=?4,width=?5,height=?6,state='available',state_reason=NULL WHERE id=?1 AND own_path IS NULL AND (external_path=?7 OR state='archived')",params![id,fingerprint,size as i64,media.kind,media.width,media.height,path_text])?;
                    seen.insert(path_text.to_owned());
                    report.scanned += 1;
                    report.updated += 1;
                    Ok(())
                })();
                if let Err(error) = result {
                    tx.execute_batch("ROLLBACK TO source_item; RELEASE source_item")?;
                    (report.scanned, report.added, report.updated) =
                        (counters.0, counters.1, counters.2);
                    report.warnings.truncate(counters.3);
                    failure(&mut report, &source, &path, error);
                    complete = false;
                } else {
                    tx.execute_batch("RELEASE source_item")?;
                }
                // Count settled attempts, not successful additions or work in flight.
                if request.source_progress.is_some() {
                    attempted += 1;
                    let now = Instant::now();
                    if last_progress
                        .is_none_or(|last| now.duration_since(last) >= Duration::from_millis(125))
                    {
                        emit(
                            SourcePhase::Indexing,
                            source_index,
                            attempted,
                            Some((attempted - source_start, source_total)),
                        );
                        last_attempted = attempted;
                        last_progress = Some(now);
                    }
                }
            }
            if last_attempted != attempted {
                emit(
                    SourcePhase::Indexing,
                    source_index,
                    attempted,
                    Some((attempted - source_start, source_total)),
                );
            }
            if !complete {
                tx.execute("UPDATE cards SET state='source_unavailable',state_reason='unverified' WHERE own_path IS NULL AND state!='archived' AND external_path IN (SELECT path FROM source_files WHERE source_id=?1 AND availability='unverified')",[&source])?;
            }
            let still_enabled: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM sources WHERE id=?1 AND enabled=1 AND generation=?2)",
                params![source, generation],
                |r| r.get(0),
            )?;
            if complete
                && still_enabled
                && sources::regular_directory_chain(&root).is_ok_and(|current| current == root)
            {
                let paths: Vec<String> = {
                    let mut s = tx.prepare("SELECT path FROM source_files WHERE source_id=?1")?;
                    s.query_map([&source], |r| r.get(0))?
                        .collect::<Result<_, _>>()?
                };
                for path in paths {
                    if !seen.contains(&path) {
                        tx.execute("UPDATE source_files SET availability='missing' WHERE source_id=?1 AND path=?2",params![source,path])?;
                        tx.execute("UPDATE cards SET state='missing',state_reason='missing' WHERE own_path IS NULL AND external_path=?1 AND state!='archived'",[path])?;
                    }
                }
            }
        }
        switch_available(&tx)?;
        if tx.total_changes() != before {
            tx.execute(
                "UPDATE library SET revision=revision+1 WHERE singleton=1",
                [],
            )?;
        }
        tx.commit()?;
        drop(pinned_external);
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AssignmentPatch, UpdateRequest};

    #[cfg(target_os = "linux")]
    #[test]
    fn inode_reuse_with_different_bytes_never_transfers_metadata() {
        let area = tempfile::tempdir().unwrap();
        let library = Library::init(&area.path().join("library")).unwrap();
        let source_root = area.path().join("source");
        fs::create_dir(&source_root).unwrap();
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets");
        let first = source_root.join("first.gif");
        fs::copy(assets.join("orbit.gif"), &first).unwrap();
        let source = library.add_source(&source_root).unwrap();
        let result = library.update(UpdateRequest::default()).unwrap();
        assert_eq!(result.added, 1, "{:?}", result.failures);
        let id = library
            .search(&Default::default(), &Default::default())
            .unwrap()
            .items[0]
            .id
            .clone();
        let tag = library.create_tag("keep").unwrap();
        library
            .update_assignments(
                std::slice::from_ref(&id),
                &AssignmentPatch {
                    add_tags: vec![tag.id.clone()],
                    ..Default::default()
                },
            )
            .unwrap();
        library
            .edit_item(&id, Some("original note"), Some(true))
            .unwrap();
        let before = library.item_info(&id).unwrap();

        // Simulate delete + creation with inode reuse deterministically by
        // seeding the old source row with the replacement's actual identity.
        fs::remove_file(&first).unwrap();
        let replacement = source_root.join("replacement.gif");
        fs::copy(assets.join("pulse.gif"), &replacement).unwrap();
        let file = identity::open(&replacement).unwrap();
        let reused = serde_json::to_string(&identity::stamp(&file).unwrap().id).unwrap();
        drop(file);
        let conn = rusqlite::Connection::open(library.root.join(db::CATALOG)).unwrap();
        assert_eq!(
            conn.execute(
                "UPDATE source_files SET file_identity=?1 WHERE source_id=?2 AND card_id=?3",
                params![reused, source.id, id]
            )
            .unwrap(),
            1
        );
        drop(conn);

        let result = library.update(UpdateRequest::default()).unwrap();
        assert!(result.failures.is_empty(), "{:?}", result.failures);
        assert_eq!(result.added, 1);
        let original = library.item_info(&id).unwrap();
        assert_eq!(original.state, "missing");
        assert_eq!(original.external_path, before.external_path);
        assert_eq!(original.fingerprint, before.fingerprint);
        assert_eq!(original.note, "original note");
        assert!(original.favorite);
        assert_eq!(original.tags, vec![tag.id]);
        let items = library
            .search(&Default::default(), &Default::default())
            .unwrap()
            .items;
        let new = items
            .iter()
            .find(|item| {
                item.external_path
                    .as_deref()
                    .is_some_and(|p| p.ends_with("replacement.gif"))
            })
            .unwrap();
        assert_ne!(new.id, id);
        let new = library.item_info(&new.id).unwrap();
        assert_ne!(new.fingerprint, original.fingerprint);
        assert!(new.tags.is_empty());
        assert!(new.note.is_empty());
        assert!(!new.favorite);
        assert_eq!(
            fs::read(&replacement).unwrap(),
            fs::read(assets.join("pulse.gif")).unwrap()
        );
    }

    #[test]
    fn indexing_keeps_identity_after_external_rename() {
        let area = tempfile::tempdir().unwrap();
        let library = Library::init(&area.path().join("library")).unwrap();
        let source_root = area.path().join("source");
        fs::create_dir(&source_root).unwrap();
        let first = source_root.join("first.gif");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif"),
            &first,
        )
        .unwrap();
        library.add_source(&source_root).unwrap();
        let result = library.update(UpdateRequest::default()).unwrap();
        assert_eq!(result.added, 1, "{:?}", result.failures);
        assert!(result.failures.is_empty());
        let found = library
            .search(&Default::default(), &Default::default())
            .unwrap();
        let id = found.items[0].id.clone();
        let tag = library.create_tag("keep").unwrap();
        library
            .update_assignments(
                std::slice::from_ref(&id),
                &AssignmentPatch {
                    add_tags: vec![tag.id.clone()],
                    ..Default::default()
                },
            )
            .unwrap();
        let second = source_root.join("second.gif");
        fs::rename(&first, &second).unwrap();
        let result = library.update(UpdateRequest::default()).unwrap();
        assert!(result.failures.is_empty(), "{:?}", result.failures);
        let found = library
            .search(&Default::default(), &Default::default())
            .unwrap();
        assert_eq!(found.items.len(), 1);
        assert_eq!(found.items[0].id, id);
        assert_eq!(found.items[0].tags, vec![tag.id]);
        assert!(
            found.items[0]
                .external_path
                .as_ref()
                .unwrap()
                .ends_with("second.gif")
        );
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif")
    }
    #[test]
    fn duplicate_external_switches_primary_without_losing_metadata() {
        let area = tempfile::tempdir().unwrap();
        let library = Library::init(&area.path().join("library")).unwrap();
        let a = area.path().join("a");
        let b = area.path().join("b");
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        fs::copy(fixture(), a.join("a.gif")).unwrap();
        fs::copy(fixture(), b.join("b.gif")).unwrap();
        library.add_source(&a).unwrap();
        library.add_source(&b).unwrap();
        let report = library.update(UpdateRequest::default()).unwrap();
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        let result = library
            .search(&Default::default(), &Default::default())
            .unwrap();
        assert_eq!(result.items.len(), 1);
        let card = &result.items[0];
        let id = card.id.clone();
        assert_eq!(card.alternate_paths.len(), 1);
        let primary = PathBuf::from(card.external_path.as_ref().unwrap());
        let alternate = PathBuf::from(&card.alternate_paths[0]);
        library.edit_item(&id, Some("keep"), Some(true)).unwrap();
        fs::remove_file(primary).unwrap();
        let report = library.update(UpdateRequest::default()).unwrap();
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        let card = library.item_info(&id).unwrap();
        assert_eq!(Path::new(card.external_path.as_ref().unwrap()), alternate);
        assert_eq!(card.state, "available");
        assert_eq!(card.note, "keep");
        assert!(card.favorite);
        assert!(
            library
                .notifications()
                .unwrap()
                .iter()
                .any(|n| n.kind == "primary_changed" && n.unread)
        );
    }
    #[test]
    fn incomplete_scan_does_not_mark_missing_and_cleanup_rechecks_offline() {
        let area = tempfile::tempdir().unwrap();
        let library = Library::init(&area.path().join("library")).unwrap();
        let root = area.path().join("source");
        fs::create_dir(&root).unwrap();
        let file = root.join("a.gif");
        fs::copy(fixture(), &file).unwrap();
        library.add_source(&root).unwrap();
        assert!(
            library
                .update(UpdateRequest::default())
                .unwrap()
                .failures
                .is_empty()
        );
        let id = library
            .search(&Default::default(), &Default::default())
            .unwrap()
            .items[0]
            .id
            .clone();
        fs::remove_file(&file).unwrap();
        fs::write(root.join("broken.gif"), b"broken").unwrap();
        assert!(
            !library
                .update(UpdateRequest::default())
                .unwrap()
                .failures
                .is_empty()
        );
        assert_eq!(library.item_info(&id).unwrap().state, "source_unavailable");
        fs::remove_file(root.join("broken.gif")).unwrap();
        library.update(UpdateRequest::default()).unwrap();
        assert_eq!(library.item_info(&id).unwrap().state, "missing");
        let offline = area.path().join("offline");
        fs::rename(&root, &offline).unwrap();
        assert!(!library.cleanup_missing(std::slice::from_ref(&id)).unwrap()[0].archived);
        fs::rename(&offline, &root).unwrap();
        assert!(library.cleanup_missing(std::slice::from_ref(&id)).unwrap()[0].archived);
        fs::copy(fixture(), &file).unwrap();
        let result = library.update(UpdateRequest::default()).unwrap();
        assert!(result.failures.is_empty(), "{:?}", result.failures);
        assert_eq!(library.item_info(&id).unwrap().state, "available");
        assert!(
            Library::open(&area.path().join("library"))
                .unwrap()
                .notifications()
                .unwrap()
                .iter()
                .any(|n| n.kind == "rediscovered" && n.unread)
        );
    }
}

#[cfg(test)]
mod removal_tests {
    use super::*;
    #[test]
    fn removing_primary_source_keeps_available_alternate() {
        let area = tempfile::tempdir().unwrap();
        let lib = Library::init(&area.path().join("library")).unwrap();
        let a = area.path().join("a");
        let b = area.path().join("b");
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
        fs::copy(&fixture, a.join("a.gif")).unwrap();
        fs::copy(&fixture, b.join("b.gif")).unwrap();
        let sa = lib.add_source(&a).unwrap();
        let sb = lib.add_source(&b).unwrap();
        assert!(
            lib.update(UpdateRequest::default())
                .unwrap()
                .failures
                .is_empty()
        );
        let item = lib
            .search(&Default::default(), &Default::default())
            .unwrap()
            .items
            .remove(0);
        let source = if item.external_path.as_deref().unwrap().ends_with("a.gif") {
            sa
        } else {
            sb
        };
        lib.remove_source(&source.id).unwrap();
        let after = lib.item_info(&item.id).unwrap();
        assert_eq!(after.state, "available");
        assert_ne!(after.external_path, item.external_path);
        assert!(a.join("a.gif").exists() && b.join("b.gif").exists());
    }
}

#[cfg(test)]
mod offline_tests {
    use super::*;
    #[test]
    fn root_online_is_distinct_from_rediscovery() {
        let area = tempfile::tempdir().unwrap();
        let lib = Library::init(&area.path().join("library")).unwrap();
        let root = area.path().join("source");
        fs::create_dir(&root).unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif"),
            root.join("a.gif"),
        )
        .unwrap();
        lib.add_source(&root).unwrap();
        lib.update(UpdateRequest::default()).unwrap();
        let id = lib
            .search(&Default::default(), &Default::default())
            .unwrap()
            .items
            .remove(0)
            .id;
        let offline = area.path().join("offline");
        fs::rename(&root, &offline).unwrap();
        assert!(
            !lib.update(UpdateRequest::default())
                .unwrap()
                .failures
                .is_empty()
        );
        assert_eq!(lib.item_info(&id).unwrap().state, "source_unavailable");
        assert!(!lib.cleanup_missing(std::slice::from_ref(&id)).unwrap()[0].archived);
        fs::rename(&offline, &root).unwrap();
        assert!(
            lib.update(UpdateRequest::default())
                .unwrap()
                .failures
                .is_empty()
        );
        assert_eq!(lib.item_info(&id).unwrap().state, "available");
        let notices = lib.notifications().unwrap();
        assert!(
            notices
                .iter()
                .any(|n| n.kind == "source_online" && n.unread)
        );
        assert!(!notices.iter().any(|n| n.kind == "rediscovered"));
    }
}

#[cfg(test)]
mod concurrency_tests {
    use super::*;
    use std::sync::{Arc, Barrier};
    #[test]
    fn competing_update_and_remove_cannot_resurrect_disabled_source() {
        let area = tempfile::tempdir().unwrap();
        let lib = Arc::new(Library::init(&area.path().join("library")).unwrap());
        let root = area.path().join("source");
        fs::create_dir(&root).unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif"),
            root.join("a.gif"),
        )
        .unwrap();
        let source = lib.add_source(&root).unwrap();
        lib.update(UpdateRequest::default()).unwrap();
        let id = lib
            .search(&Default::default(), &Default::default())
            .unwrap()
            .items
            .remove(0)
            .id;
        let barrier = Arc::new(Barrier::new(3));
        std::thread::scope(|scope| {
            let a = lib.clone();
            let a_gate = barrier.clone();
            let update = scope.spawn(move || {
                a_gate.wait();
                a.update(UpdateRequest::default())
            });
            let b = lib.clone();
            let b_gate = barrier.clone();
            let source_id = source.id.clone();
            let remove = scope.spawn(move || {
                b_gate.wait();
                b.remove_source(&source_id)
            });
            barrier.wait();
            update.join().unwrap().unwrap();
            remove.join().unwrap().unwrap();
        });
        assert!(lib.sources().unwrap().is_empty());
        assert_eq!(lib.item_info(&id).unwrap().state, "archived");
        assert!(
            lib.search(&Default::default(), &Default::default())
                .unwrap()
                .items
                .is_empty()
        );
        assert!(root.join("a.gif").exists());
        let readded = lib.add_source(&root).unwrap();
        assert_eq!(readded.id, source.id);
        assert!(readded.generation > source.generation);
        lib.update(UpdateRequest::default()).unwrap();
        assert_eq!(
            lib.search(&Default::default(), &Default::default())
                .unwrap()
                .items[0]
                .id,
            id
        );
    }
}

#[cfg(test)]
mod promotion_tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    #[test]
    fn import_external_promotes_same_card_and_discards_external_alternatives() {
        let area = tempfile::tempdir().unwrap();
        let lib = Library::init(&area.path().join("library")).unwrap();
        let a = area.path().join("a");
        let b = area.path().join("b");
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
        fs::copy(&fixture, a.join("a.gif")).unwrap();
        fs::copy(&fixture, b.join("b.gif")).unwrap();
        lib.add_source(&a).unwrap();
        lib.add_source(&b).unwrap();
        lib.update(UpdateRequest::default()).unwrap();
        let item = lib
            .search(&Default::default(), &Default::default())
            .unwrap()
            .items
            .remove(0);
        lib.edit_item(&item.id, Some("keep"), Some(true)).unwrap();
        let result = lib.import(ImportRequest {
            sources: vec![a.join("a.gif").into()],
            ..Default::default()
        });
        assert_eq!(result.promoted.len(), 1, "{:?}", result.failed);
        assert_eq!(result.promoted[0].id, item.id);
        let promoted = lib.item_info(&item.id).unwrap();
        assert_eq!(promoted.note, "keep");
        assert!(promoted.favorite);
        assert!(promoted.own_path.is_some());
        assert!(promoted.alternate_paths.is_empty());
        let scan = lib.update(UpdateRequest::default()).unwrap();
        assert!(scan.failures.is_empty(), "{:?}", scan.failures);
        assert_eq!(
            lib.search(&Default::default(), &Default::default())
                .unwrap()
                .items
                .len(),
            1
        );
        assert!(a.join("a.gif").exists() && b.join("b.gif").exists());
    }
    #[test]
    fn cancelled_update_never_confirms_missing() {
        let area = tempfile::tempdir().unwrap();
        let lib = Library::init(&area.path().join("library")).unwrap();
        let root = area.path().join("source");
        fs::create_dir(&root).unwrap();
        let path = root.join("a.gif");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif"),
            &path,
        )
        .unwrap();
        lib.add_source(&root).unwrap();
        lib.update(UpdateRequest::default()).unwrap();
        let id = lib
            .search(&Default::default(), &Default::default())
            .unwrap()
            .items
            .remove(0)
            .id;
        fs::remove_file(path).unwrap();
        let flag = AtomicBool::new(true);
        let report = lib
            .update(UpdateRequest {
                cancel: Some(&flag),
                ..Default::default()
            })
            .unwrap();
        assert!(report.failures.iter().any(|e| e.code == "cancelled"));
        assert_eq!(lib.item_info(&id).unwrap().state, "source_unavailable");
        assert!(!lib.cleanup_missing(&[id]).unwrap()[0].archived);
    }
}

#[cfg(test)]
mod collision_tests {
    use super::*;
    #[test]
    fn edit_to_existing_content_keeps_both_cards_and_warns() {
        let area = tempfile::tempdir().unwrap();
        let lib = Library::init(&area.path().join("library")).unwrap();
        let root = area.path().join("source");
        fs::create_dir(&root).unwrap();
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets");
        let a = root.join("a.gif");
        let b = root.join("b.gif");
        fs::copy(assets.join("orbit.gif"), &a).unwrap();
        fs::copy(assets.join("pulse.gif"), &b).unwrap();
        lib.add_source(&root).unwrap();
        assert!(
            lib.update(UpdateRequest::default())
                .unwrap()
                .failures
                .is_empty()
        );
        let items = lib
            .search(&Default::default(), &Default::default())
            .unwrap()
            .items;
        assert_eq!(items.len(), 2);
        let a_id = items
            .iter()
            .find(|i| i.external_path.as_deref().unwrap().ends_with("a.gif"))
            .unwrap()
            .id
            .clone();
        let b_id = items
            .iter()
            .find(|i| i.external_path.as_deref().unwrap().ends_with("b.gif"))
            .unwrap()
            .id
            .clone();
        lib.edit_item(&a_id, Some("first"), None).unwrap();
        lib.edit_item(&b_id, Some("second"), None).unwrap();
        fs::copy(&b, &a).unwrap();
        let result = lib.update(UpdateRequest::default()).unwrap();
        assert!(result.failures.is_empty(), "{:?}", result.failures);
        assert!(result.warnings.iter().any(|w| w.code == "content_conflict"));
        assert_eq!(lib.item_info(&a_id).unwrap().note, "first");
        assert_eq!(lib.item_info(&b_id).unwrap().note, "second");
        assert_eq!(
            lib.search(&Default::default(), &Default::default())
                .unwrap()
                .items
                .len(),
            2
        );
    }
}

#[cfg(test)]
mod junction_tests {
    use super::*;
    #[test]
    fn junction_subfolder_is_not_followed_or_treated_as_complete() {
        let area = tempfile::tempdir().unwrap();
        let lib = Library::init(&area.path().join("library")).unwrap();
        let root = area.path().join("source");
        let outside = area.path().join("outside");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif"),
            outside.join("private.gif"),
        )
        .unwrap();
        #[cfg(target_os = "linux")]
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        #[cfg(windows)]
        let status = std::process::Command::new("cmd.exe")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(root.join("link"))
            .arg(&outside)
            .output()
            .unwrap();
        #[cfg(windows)]
        assert!(
            status.status.success(),
            "{}",
            String::from_utf8_lossy(&status.stderr)
        );
        lib.add_source(&root).unwrap();
        let report = lib.update(UpdateRequest::default()).unwrap();
        assert!(!report.failures.is_empty());
        assert!(
            lib.search(&Default::default(), &Default::default())
                .unwrap()
                .items
                .is_empty()
        );
        #[cfg(windows)]
        fs::remove_dir(root.join("link")).unwrap();
        #[cfg(target_os = "linux")]
        fs::remove_file(root.join("link")).unwrap();
        assert!(outside.join("private.gif").exists());
    }
}
