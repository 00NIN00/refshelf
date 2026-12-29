//! Restore catalog metadata into a fresh sibling stage; never recover in place.
use crate::{Error, ErrorCode, Library, LibraryInfo};
use serde::Serialize;
use std::path::Path;

#[derive(Debug, Serialize)]
pub struct RestoreIssue {
    pub id: String,
    pub own_path: String,
    pub reason: &'static str,
}

#[derive(Debug, Serialize)]
pub struct RestoreReport {
    pub library: LibraryInfo,
    pub snapshot_name: String,
    pub copied_owned: usize,
    pub issues: Vec<RestoreIssue>,
    pub disconnected_sources: usize,
    pub external_unavailable: usize,
}

impl Library {
    pub fn restore_backup(
        source: &Path,
        snapshot_name: &str,
        destination: &Path,
    ) -> Result<RestoreReport, Error> {
        #[cfg(windows)]
        {
            windows_restore::restore(source, snapshot_name, destination)
        }
        #[cfg(target_os = "linux")]
        {
            linux_restore::restore(source, snapshot_name, destination)
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            let _ = (source, snapshot_name, destination);
            Err(Error::new(
                ErrorCode::UnsupportedPlatform,
                "Snapshot restore is disabled on Linux pending safe directory-anchored SQLite publication; no files were changed",
            ))
        }
    }
}

#[cfg(target_os = "linux")]
#[path = "snapshot_restore_linux.rs"]
mod linux_restore;

#[cfg(windows)]
mod windows_restore {
    use super::*;
    use crate::{backup, db, identity, library::recovery, operations};
    use std::{
        fs::{self, File},
        io,
        path::PathBuf,
    };
    fn invalid(msg: &str) -> Error {
        Error::new(ErrorCode::InvalidCatalog, msg)
    }

    fn transfer_file(source: &Path, dest: &Path) -> Result<(), Error> {
        let mut input = identity::open(source)?;
        let mut output = File::create_new(dest)?;
        #[cfg(windows)]
        io::copy(&mut input, &mut output)?;
        #[cfg(target_os = "linux")]
        let (fingerprint, size) = {
            let stamp = identity::stamp(&input)?;
            let digest = identity::stream(&mut input, &mut output, || Ok(()))?;
            identity::unchanged(source, &input, &stamp)?;
            digest
        };
        output.sync_all()?;
        #[cfg(target_os = "linux")]
        identity::verify(dest, &fingerprint, size)?;
        Ok(())
    }

    struct Item {
        id: String,
        path: String,
        fingerprint: Option<String>,
        size: Option<u64>,
    }
    fn copy_owned(source: &Path, stage: &Path, item: &Item) -> Result<Option<&'static str>, Error> {
        let parts: Vec<_> = item.path.split('/').collect();
        if parts.len() < 2
            || parts[0] != "media"
            || !parts[1..]
                .iter()
                .all(|s| recovery::valid_destination_name(s))
        {
            return Err(invalid("Invalid snapshot-owned relative path"));
        }
        let (Some(hash), Some(size)) = (item.fingerprint.as_deref(), item.size) else {
            return Ok(Some("snapshot_bytes_unverified"));
        };
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(Some("snapshot_bytes_unverified"));
        }
        let relative: PathBuf = parts.iter().collect();
        let path = source.join(&relative);
        let dest = stage.join(&relative);
        let folder = path.parent().expect("media/filename");
        // Never follow a redirected media component; hold all parents until copy verification.
        let _parents = match identity::directories(folder) {
            Ok(held) => held,
            Err(_) => return Ok(Some("owned_unavailable")),
        };
        let mut input = match identity::open(&path) {
            Ok(file) => file,
            Err(e) if e.code() == ErrorCode::SourceUnavailable => {
                return Ok(Some("owned_missing_or_unsafe"));
            }
            Err(_) => return Ok(Some("owned_unavailable")),
        };
        let stamp = identity::stamp(&input)?;
        if stamp.size != size {
            return Ok(Some("owned_bytes_changed"));
        }
        let dest_parent = dest.parent().expect("media/filename");
        let mut built = stage.to_path_buf();
        let mut destination_guards = Vec::new();
        for part in &parts[..parts.len() - 1] {
            built.push(part);
            match fs::create_dir(&built) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => identity::folder(&built)?,
                Err(e) => return Err(e.into()),
            }
            // Pin this component before creating its child; never create through a replacement junction.
            destination_guards.push(
                identity::directories(&built)?
                    .pop()
                    .ok_or_else(|| invalid("Invalid destination component"))?,
            );
        }
        let mut out = tempfile::NamedTempFile::new_in(dest_parent)?;
        let actual = identity::stream(&mut input, out.as_file_mut(), || Ok(()))?;
        if actual != (hash.to_owned(), size) || identity::unchanged(&path, &input, &stamp).is_err()
        {
            return Ok(Some("owned_bytes_changed"));
        }
        out.as_file().sync_all()?;
        out.persist_noclobber(&dest).map_err(|e| e.error)?;
        // A write/readback failure is a destination failure, not a missing original.
        identity::verify(&dest, hash, size)?;
        Ok(None)
    }

    pub(super) fn restore(
        source: &Path,
        name: &str,
        destination: &Path,
    ) -> Result<RestoreReport, Error> {
        let source = std::path::absolute(source)?;
        operations::require_windows_disk(&source)?;
        let source_guards = identity::directories(&source)?;
        let sid = identity::stamp(
            source_guards
                .last()
                .ok_or_else(|| invalid("Library at drive root is not supported"))?,
        )?
        .id;
        let _manifest = identity::open(&source.join("library.json"))?;
        let original = Library::from_manifest(&source)?;
        let snap = backup::open_snapshot(&original, name)?;
        let target = std::path::absolute(destination)?;
        operations::require_windows_disk(&target)?;
        let parent = target.parent().ok_or_else(|| {
            Error::new(
                ErrorCode::InvalidDestination,
                "Destination must have an existing parent",
            )
        })?;
        let leaf = target
            .file_name()
            .and_then(|v| v.to_str())
            .filter(|v| recovery::valid_destination_name(v))
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::InvalidDestination,
                    "Invalid restore destination name",
                )
            })?;
        let parents = identity::directories(parent)?;
        for dir in &parents {
            if identity::stamp(dir)?.id == sid {
                return Err(Error::new(
                    ErrorCode::InvalidDestination,
                    "Destination must be outside source library",
                ));
            }
        }
        let parent = fs::canonicalize(parent)?;
        let target = parent.join(leaf);
        match fs::symlink_metadata(&target) {
            Ok(_) => {
                return Err(Error::new(
                    ErrorCode::AlreadyExists,
                    "Restore destination already exists",
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let stage = tempfile::Builder::new()
            .prefix(".refshelf-snapshot-")
            .tempdir_in(&parent)?;
        let stage_guards = identity::directories(stage.path())?;
        for folder in ["media", "staging", "previews", "backups"] {
            fs::create_dir(stage.path().join(folder))?
        }
        #[cfg(target_os = "linux")]
        snap.unchanged()?;
        transfer_file(&snap.path, &stage.path().join(db::CATALOG))?;
        #[cfg(target_os = "linux")]
        snap.unchanged()?;
        transfer_file(
            &original.root.join("library.json"),
            &stage.path().join("library.json"),
        )?;
        let library = Library::open_read_only(stage.path())?;
        let initial = library.check()?;
        if initial.library_id != original.id
            || initial.catalog_revision != snap.info.catalog_revision
            || initial.schema_version != snap.info.schema_version
        {
            return Err(invalid("Snapshot library mismatch"));
        }
        if initial.schema_version != db::SCHEMA_VERSION {
            // Migrate only the verified clone. Never run filesystem intent replay from an old snapshot.
            let day = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| invalid("Invalid system date"))?
                .as_secs()
                / 86400;
            db::prepare(stage.path(), &original.id, db::MIGRATIONS, day)?;
        }
        let mut connection = db::write(stage.path(), &original.id)?;
        let tx = connection.transaction()?;
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pending_file_operation)",
            [],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(Error::new(
                ErrorCode::FileOperationPending,
                "Snapshot captured a pending file operation and cannot be restored safely",
            ));
        }
        let items:Vec<_>=tx.prepare("SELECT id,own_path,fingerprint,byte_size FROM cards WHERE own_path IS NOT NULL AND state!='archived' ORDER BY id")?
            .query_map([],|r|Ok(Item{id:r.get(0)?,path:r.get(1)?,fingerprint:r.get(2)?,size:r.get::<_,Option<i64>>(3)?.and_then(|n|u64::try_from(n).ok())}))?.collect::<Result<_,_>>()?;
        let mut issues = vec![];
        let mut copied_owned = 0;
        let mut changed = 0;
        for item in items {
            if let Some(reason) = copy_owned(&original.root, stage.path(), &item)? {
                changed+=tx.execute("UPDATE cards SET state='missing',state_reason=?1 WHERE id=?2 AND (state!='missing' OR state_reason IS NOT ?1)",rusqlite::params![reason,item.id])?;
                issues.push(RestoreIssue {
                    id: item.id,
                    own_path: item.path,
                    reason,
                });
            } else {
                changed+=tx.execute("UPDATE cards SET state='available',state_reason=NULL WHERE id=?1 AND (state!='available' OR state_reason IS NOT NULL)",[item.id])?;
                copied_owned += 1;
            }
        }
        // Keep identities, markup and historical paths, but do not inspect or trust an external root on this computer.
        let disconnected_sources=tx.execute("UPDATE sources SET enabled=0,generation=generation+1,availability='unverified' WHERE enabled=1",[])?;
        changed += disconnected_sources;
        changed += tx.execute(
            "UPDATE sources SET availability='unverified' WHERE availability!='unverified'",
            [],
        )?;
        changed+=tx.execute("UPDATE source_files SET availability='unverified',file_identity=NULL WHERE availability!='unverified' OR file_identity IS NOT NULL",[])?;
        let external_unavailable=tx.execute("UPDATE cards SET state='source_unavailable',state_reason='restore_reconnect_required' WHERE own_path IS NULL AND state!='archived' AND (external_path IS NOT NULL OR EXISTS (SELECT 1 FROM source_files f WHERE f.card_id=cards.id)) AND (state!='source_unavailable' OR state_reason IS NOT 'restore_reconnect_required')",[])?;
        changed += external_unavailable;
        if changed > 0 {
            tx.execute(
                "UPDATE library SET revision=revision+1 WHERE singleton=1",
                [],
            )?;
        }
        tx.commit()?;
        drop(connection);
        let info = library.check()?;
        drop(stage_guards);
        recovery::publish(stage.path(), &target)?;
        let _ = stage.keep();
        #[cfg(target_os = "linux")]
        identity::directories(&parent)?.last().unwrap().sync_all()?;
        Ok(RestoreReport {
            library: info,
            snapshot_name: name.to_owned(),
            copied_owned,
            issues,
            disconnected_sources,
            external_unavailable,
        })
    }
}
#[cfg(all(test, any(windows, target_os = "linux")))]
#[path = "snapshot_restore_tests.rs"]
mod tests;
