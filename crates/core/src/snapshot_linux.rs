//! Linux snapshots use bounded, detached SQLite images; no SQLite connection is
//! opened using a mutable restore or backup output pathname.
use crate::{Error, ErrorCode, db, identity};
use refshelf_platform_linux as platform;
use rusqlite::{
    Connection, MAIN_DB,
    backup::{Backup, StepResult},
};
use std::{
    fs::File,
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
};

// Catalog-only metadata can be large. Fail closed rather than let an untrusted
// snapshot demand arbitrary allocations. Current media bytes are streamed.
pub(crate) const MAX_CATALOG: u64 = 128 * 1024 * 1024;
const MAX_MANIFEST: u64 = 64 * 1024;

pub(crate) fn checked_directory(path: &Path, guard: &File) -> Result<(), Error> {
    crate::operations::check_linux_directory(path, guard)
}

fn changed() -> Error {
    Error::new(
        ErrorCode::SourceChanged,
        "File changed during snapshot capture",
    )
}

pub(crate) fn capture_at(folder: &File, name: &str, limit: u64) -> Result<Vec<u8>, Error> {
    let mut input = platform::open_regular_at(folder, name.as_ref())?;
    let stamp = identity::stamp(&input)?;
    if stamp.size == 0 || stamp.size > limit {
        return Err(Error::new(
            ErrorCode::InvalidCatalog,
            "Snapshot input exceeds its bounded size or is empty",
        ));
    }
    let mut bytes = Vec::new();
    let (digest, size) = platform::stream::<Error>(
        &mut (&mut input).take(stamp.size + 1),
        &mut bytes,
        || Ok(()),
        |_| {},
    )?;
    input.rewind()?;
    let (check, checked_size) = platform::stream::<Error>(
        &mut (&mut input).take(stamp.size + 1),
        io::sink(),
        || Ok(()),
        |_| {},
    )?;
    if size != stamp.size
        || checked_size != size
        || digest != check
        || identity::stamp(&input)? != stamp
        || identity::stamp(&platform::open_regular_at(folder, name.as_ref())?)? != stamp
    {
        return Err(changed());
    }
    Ok(bytes)
}

pub(crate) fn manifest_at(folder: &File) -> Result<Vec<u8>, Error> {
    capture_at(folder, "library.json", MAX_MANIFEST)
}

// Even a cold sidecar is refused here: this code must never replay a hot
// journal into the source or deserialize an incomplete main database.
fn no_sidecars(folder: &File, name: &str) -> Result<(), Error> {
    for suffix in ["-journal", "-wal", "-shm"] {
        match platform::open_regular_at(folder, format!("{name}{suffix}").as_ref()) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            _ => {
                return Err(Error::new(
                    ErrorCode::RecoveryRequired,
                    "Snapshot capture requires a complete rollback-format database without sidecars",
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn memory_database(folder: &File, name: &str) -> Result<(Connection, u64), Error> {
    no_sidecars(folder, name)?;
    let bytes = capture_at(folder, name, MAX_CATALOG)?;
    no_sidecars(folder, name)?;
    let size = bytes.len() as u64;
    if bytes.len() < 100 || &bytes[..16] != b"SQLite format 3\0" || bytes[18..20] != [1, 1] {
        return Err(Error::new(
            ErrorCode::InvalidCatalog,
            "Expected complete rollback-format SQLite snapshot",
        ));
    }
    let mut conn = Connection::open_in_memory()?;
    conn.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;")?;
    conn.deserialize_read_exact(MAIN_DB, bytes.as_slice(), bytes.len(), false)?;
    configure_memory(&conn)?;
    Ok((conn, size))
}

fn configure_memory(conn: &Connection) -> Result<(), Error> {
    conn.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA foreign_keys=ON; PRAGMA temp_store=MEMORY; PRAGMA journal_mode=MEMORY;")?;
    let page: i64 = conn.pragma_query_value(None, "page_size", |r| r.get(0))?;
    if page <= 0 || page > 65536 {
        return Err(Error::new(
            ErrorCode::InvalidCatalog,
            "Invalid database page size",
        ));
    }
    let pages: i64 = conn.pragma_query_value(None, "page_count", |r| r.get(0))?;
    if pages < 0 || pages > MAX_CATALOG as i64 / page {
        return Err(Error::new(
            ErrorCode::InvalidCatalog,
            "Snapshot catalog exceeds size limit",
        ));
    }
    conn.pragma_update(None, "max_page_count", MAX_CATALOG as i64 / page)?;
    Ok(())
}

pub(crate) fn require_private_parent(folder: &File) -> Result<(), Error> {
    use std::os::unix::fs::MetadataExt;
    let info = folder.metadata()?;
    if info.uid() != platform::effective_uid() || info.mode() & 0o022 != 0 {
        return Err(Error::new(
            ErrorCode::AccessDenied,
            "Snapshot destination must be owned by the current user without group/world write permission",
        ));
    }
    Ok(())
}

pub(crate) fn backup_dir(
    root: &Path,
    root_guard: &File,
    create: bool,
) -> Result<Option<File>, Error> {
    checked_directory(root, root_guard)?;
    if create {
        require_private_parent(root_guard)?;
    }
    let folder = match platform::open_directory_at(root_guard, "backups".as_ref()) {
        Ok(fd) => fd,
        Err(e) if e.kind() == io::ErrorKind::NotFound && create => {
            match platform::create_directory_at(root_guard, "backups".as_ref()) {
                Ok(fd) => fd,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    platform::open_directory_at(root_guard, "backups".as_ref())?
                }
                Err(e) => return Err(e.into()),
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    checked_directory(&root.join("backups"), &folder)?;
    if create {
        require_private_parent(&folder)?;
    }
    Ok(Some(folder))
}

pub(crate) fn serialized(conn: &mut Connection) -> Result<Vec<u8>, Error> {
    db::check(conn)?;
    let data = conn.serialize(MAIN_DB)?;
    if data.len() as u64 > MAX_CATALOG
        || data.len() < 100
        || &data[..16] != b"SQLite format 3\0"
        || data[18..20] != [1, 1]
    {
        return Err(Error::new(
            ErrorCode::InvalidCatalog,
            "Expected bounded rollback-format serialized database",
        ));
    }
    Ok(data.to_vec())
}

pub(crate) fn write_verified_at(folder: &File, name: &str, bytes: &[u8]) -> Result<(), Error> {
    let mut output = platform::anonymous_snapshot_at(folder)?;
    output.write_all(bytes)?;
    output.sync_all()?;
    platform::link_snapshot_at(&output, folder, name.as_ref())?;
    if identity::stamp(&platform::open_regular_at(folder, name.as_ref())?)?.id
        != identity::stamp(&output)?.id
        || capture_at(folder, name, bytes.len() as u64)? != bytes
    {
        return Err(changed());
    }
    folder.sync_all()?;
    Ok(())
}

pub(crate) fn create_snapshot(
    root: &Path,
    folder: &Path,
    prefix: &str,
    name: Option<&str>,
    reservation: &Connection,
) -> Result<PathBuf, Error> {
    create_snapshot_with(root, folder, prefix, name, reservation, || Ok(()))
}

fn create_snapshot_with(
    root: &Path,
    folder: &Path,
    prefix: &str,
    name: Option<&str>,
    reservation: &Connection,
    before_publish: impl FnOnce() -> Result<(), Error>,
) -> Result<PathBuf, Error> {
    let directories = identity::directories(root)?;
    let root_guard = directories.last().ok_or_else(changed)?;
    if folder != root.join("backups") {
        return Err(Error::new(
            ErrorCode::InvalidDestination,
            "Invalid snapshot directory",
        ));
    }
    let backup_guard = backup_dir(root, root_guard, true)?.ok_or_else(changed)?;
    let (source, _) = memory_database(root_guard, db::CATALOG)?;
    let id: String =
        reservation.query_row("SELECT id FROM library WHERE singleton=1", [], |r| r.get(0))?;
    let version = db::validate(&source, &id, db::MIGRATIONS)?;
    if version != db::version(reservation)? || db::metadata(&source)? != db::metadata(reservation)?
    {
        return Err(changed());
    }
    db::check(&source)?;
    let mut output_db = Connection::open_in_memory()?;
    configure_memory(&output_db)?;
    match Backup::new(&source, &mut output_db)?.step(-1)? {
        StepResult::Done => (),
        _ => {
            return Err(Error::new(
                ErrorCode::Busy,
                "Could not finish in-memory SQLite snapshot",
            ));
        }
    }
    configure_memory(&output_db)?;
    db::validate(&output_db, &id, db::MIGRATIONS)?;
    let bytes = serialized(&mut output_db)?;
    let name = match name {
        Some(name) => name.to_owned(),
        None => {
            let nonce: String =
                reservation.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
            format!("{prefix}{nonce}.sqlite")
        }
    };
    let mut output = platform::anonymous_snapshot_at(&backup_guard)?;
    output.write_all(&bytes)?;
    output.sync_all()?;
    output.rewind()?;
    let mut readback = Vec::new();
    (&mut output)
        .take(bytes.len() as u64 + 1)
        .read_to_end(&mut readback)?;
    if readback != bytes {
        return Err(changed());
    }
    before_publish()?;
    checked_directory(root, root_guard)?;
    checked_directory(folder, &backup_guard)?;
    platform::link_snapshot_at(&output, &backup_guard, name.as_ref()).map_err(|e| {
        Error::new(
            ErrorCode::BackupFailed,
            format!("Could not publish snapshot {name} without replacing an existing file: {e}"),
        )
    })?;
    backup_guard.sync_all()?;
    checked_directory(folder, &backup_guard)?;
    let reopened = platform::open_regular_at(&backup_guard, name.as_ref())?;
    if identity::stamp(&reopened)?.id != identity::stamp(&output)?.id
        || capture_at(&backup_guard, &name, MAX_CATALOG)? != bytes
    {
        return Err(changed());
    }
    Ok(folder.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Library;
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn backup_parent_swap_cannot_redirect_anonymous_publication() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("source");
        let lib = Library::init(&root).unwrap();
        let folder = root.join("backups");
        let held = root.join("held");
        let outside = area.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep"), b"keep").unwrap();
        let before = fs::read(root.join(db::CATALOG)).unwrap();
        let mut con = db::write(&root, &lib.id).unwrap();
        let tx = con
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let err = create_snapshot_with(
            &root,
            &folder,
            "manual-",
            Some("snapshot.sqlite"),
            &tx,
            || {
                fs::rename(&folder, &held)?;
                symlink(&outside, &folder)?;
                Ok(())
            },
        )
        .unwrap_err();
        drop(tx);
        assert!(!err.to_string().is_empty());
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&held).unwrap().count(), 0);
        assert_eq!(fs::read(root.join(db::CATALOG)).unwrap(), before);
    }

    #[test]
    fn backup_leaf_collision_does_not_replace_or_leave_temporary_files() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("source");
        let lib = Library::init(&root).unwrap();
        let folder = root.join("backups");
        let target = folder.join("snapshot.sqlite");
        let mut con = db::write(&root, &lib.id).unwrap();
        let tx = con
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        let err = create_snapshot_with(
            &root,
            &folder,
            "manual-",
            Some("snapshot.sqlite"),
            &tx,
            || {
                fs::write(&target, b"keep")?;
                Ok(())
            },
        )
        .unwrap_err();
        assert_eq!(err.code(), ErrorCode::BackupFailed);
        assert_eq!(fs::read(&target).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    }
}
