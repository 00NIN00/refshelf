use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior};

use crate::{Error, ErrorCode};
#[cfg(not(target_os = "linux"))]
use rusqlite::backup::{Backup, StepResult};

pub(crate) const CATALOG: &str = "catalog.sqlite";
const APP_ID: i32 = i32::from_be_bytes(*b"RFSH");
const INITIAL_SCHEMA: i64 = 1;
pub(crate) const MIGRATIONS: &[&str] = &[
    include_str!("schema-v2.sql"),
    include_str!("schema-v3.sql"),
    include_str!("schema-v4.sql"),
    include_str!("schema-v5.sql"),
    include_str!("schema-v6.sql"),
];
pub(crate) const SCHEMA_VERSION: i64 = INITIAL_SCHEMA + MIGRATIONS.len() as i64;
const DAILY_LIMIT: usize = 10;

fn apply_migration(connection: &Connection, sql: &str) -> Result<(), Error> {
    connection.execute_batch(sql)?;
    if sql == include_str!("schema-v3.sql") {
        crate::tags::normalize_legacy(connection)?;
    }
    Ok(())
}

fn connect(path: &Path, mode: OpenFlags) -> Result<Connection, Error> {
    let connection = Connection::open_with_flags(path, mode | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    connection.busy_timeout(Duration::from_secs(2))?;
    connection.execute_batch("PRAGMA foreign_keys=ON; PRAGMA trusted_schema=OFF;")?;
    Ok(connection)
}

pub(crate) fn init(path: &Path, migrations: &[&str]) -> Result<String, Error> {
    let mut connection = connect(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let transaction = connection.transaction()?;
    transaction.pragma_update(None, "application_id", APP_ID)?;
    transaction.execute_batch(include_str!("schema.sql"))?;
    for migration in migrations {
        apply_migration(&transaction, migration)?;
    }
    transaction.pragma_update(
        None,
        "user_version",
        INITIAL_SCHEMA + migrations.len() as i64,
    )?;
    let id = transaction.query_row(
        "INSERT INTO library(singleton, id) VALUES (1, lower(hex(randomblob(16)))) RETURNING id",
        [],
        |row| row.get(0),
    )?;
    transaction.commit()?;
    Ok(id)
}

#[cfg(windows)]
pub(crate) fn rollback_copy(root: &Path, id: &str) -> Result<(), Error> {
    let connection = connect(&root.join(CATALOG), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    // The first read makes SQLite play back the hot journal before it checks the IDs.
    validate(&connection, id, MIGRATIONS)?;
    Ok(())
}

pub(crate) fn read(root: &Path) -> Result<Connection, Error> {
    read_file(&root.join(CATALOG))
}

pub(crate) fn write(root: &Path, id: &str) -> Result<Connection, Error> {
    // Refuse hot journals and incompatible catalogs before opening a writable connection.
    let connection = read(root)?;
    if validate(&connection, id, MIGRATIONS)? != SCHEMA_VERSION {
        return Err(Error::new(
            ErrorCode::UnsupportedSchema,
            "Open the library for migration before writing",
        ));
    }
    drop(connection);
    connect(&root.join(CATALOG), OpenFlags::SQLITE_OPEN_READ_WRITE)
}

pub(crate) fn read_file(path: &Path) -> Result<Connection, Error> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => {}
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => {
            return Err(Error::new(
                ErrorCode::InvalidCatalog,
                "Catalog is missing or is not a regular file",
            ));
        }
    }
    // Reject WAL before SQLite can create any associated files during a read-only probe.
    let mut header = [0; 20];
    if let Err(error) = File::open(path)?.read_exact(&mut header) {
        return Err(match error.kind() {
            io::ErrorKind::UnexpectedEof => {
                Error::new(ErrorCode::InvalidCatalog, "Catalog header is incomplete")
            }
            _ => error.into(),
        });
    }
    if &header[..16] != b"SQLite format 3\0" {
        return Err(Error::new(
            ErrorCode::InvalidCatalog,
            "Invalid SQLite header",
        ));
    }
    if header[18..20] != [1, 1] {
        return Err(Error::new(
            ErrorCode::UnsupportedSchema,
            "Catalog uses an unsupported SQLite journal format",
        ));
    }
    connect(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

pub(crate) fn version(connection: &Connection) -> Result<i64, Error> {
    Ok(connection.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

pub(crate) fn validate(
    connection: &Connection,
    id: &str,
    migrations: &[&str],
) -> Result<i64, Error> {
    let app_id: i32 = connection.pragma_query_value(None, "application_id", |row| row.get(0))?;
    if app_id != APP_ID {
        return Err(Error::new(
            ErrorCode::InvalidCatalog,
            "Catalog application ID does not match RefShelf",
        ));
    }
    let version = version(connection)?;
    let latest = INITIAL_SCHEMA + migrations.len() as i64;
    if version > latest {
        return Err(Error::new(
            ErrorCode::NewerSchema,
            format!("Catalog schema {version} is newer than supported schema {latest}"),
        ));
    }
    if version < INITIAL_SCHEMA {
        return Err(Error::new(
            ErrorCode::UnsupportedSchema,
            format!("Unsupported catalog schema {version}"),
        ));
    }
    let stored_id: Option<String> = connection
        .query_row("SELECT id FROM library WHERE singleton=1", [], |row| {
            row.get(0)
        })
        .optional()?;
    if stored_id.as_deref() != Some(id) {
        return Err(Error::new(
            ErrorCode::InvalidCatalog,
            "Catalog library ID does not match the manifest",
        ));
    }
    Ok(version)
}

pub(crate) fn metadata(connection: &Connection) -> Result<(i64, String), Error> {
    Ok(connection.query_row(
        "SELECT revision, settings FROM library WHERE singleton=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?)
}

pub(crate) fn check(connection: &Connection) -> Result<(), Error> {
    connection.prepare("SELECT id, state, own_path FROM cards LIMIT 0")?;
    let integrity: String =
        connection.pragma_query_value(None, "integrity_check", |row| row.get(0))?;
    if integrity != "ok" {
        return Err(Error::new(
            ErrorCode::IntegrityFailed,
            format!("SQLite integrity check: {integrity}"),
        ));
    }
    if connection
        .query_row("PRAGMA foreign_key_check", [], |_| Ok(()))
        .optional()?
        .is_some()
    {
        return Err(Error::new(
            ErrorCode::IntegrityFailed,
            "Catalog has a foreign key violation",
        ));
    }
    Ok(())
}

pub(crate) fn prepare(root: &Path, id: &str, migrations: &[&str], day: u64) -> Result<(), Error> {
    let latest = INITIAL_SCHEMA + migrations.len() as i64;
    let folder = root.join("backups");
    {
        let mut connection = read(root)?;
        let probe = connection.transaction()?;
        let version = validate(&probe, id, migrations)?;
        if version == latest {
            let (revision, _) = metadata(&probe)?;
            let daily = daily_snapshots(&folder, id, migrations)?;
            if (!daily_due(&daily, day, revision)
                && (cfg!(target_os = "linux") || daily.len() <= DAILY_LIMIT))
                || !daily_slot_available(&folder, id)?
            {
                return Ok(());
            }
        }
    }

    let mut connection = connect(&root.join(CATALOG), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version = validate(&transaction, id, migrations)?;
    #[cfg(not(target_os = "linux"))]
    ensure_backup_folder(&folder)?;
    #[cfg(target_os = "linux")]
    {
        let guards = crate::identity::directories(root)?;
        crate::snapshot_linux::backup_dir(root, guards.last().unwrap(), true)?;
    }
    if version < latest {
        let prefix = format!("pre-migration-{id}-{version}-to-{latest}-");
        snapshot(root, &folder, &prefix, None, &transaction)?;
        let migrate = || -> Result<(), Error> {
            for sql in &migrations[(version - INITIAL_SCHEMA) as usize..] {
                apply_migration(&transaction, sql)?;
            }
            transaction.pragma_update(None, "user_version", latest)?;
            validate(&transaction, id, migrations)?;
            metadata(&transaction)?;
            check(&transaction)?;
            transaction.commit()?;
            Ok(())
        };
        migrate().map_err(|error| {
            Error::new(
                ErrorCode::MigrationFailed,
                format!("Migration {version} to {latest} failed: {error}"),
            )
        })?;
        return Ok(());
    }

    let (revision, _) = metadata(&transaction)?;
    let mut daily = daily_snapshots(&folder, id, migrations)?;
    if daily_due(&daily, day, revision) && daily_slot_available(&folder, id)? {
        let name = format!("daily-{id}-{day}-{revision}.sqlite");
        let path = snapshot(root, &folder, "snapshot-", Some(&name), &transaction)?;
        daily.push((day, revision, path));
    }
    #[cfg(not(target_os = "linux"))]
    for (_, _, path) in daily.iter().take(daily.len().saturating_sub(DAILY_LIMIT)) {
        fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn ensure_backup_folder(folder: &Path) -> Result<(), Error> {
    match fs::create_dir(folder) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if fs::symlink_metadata(folder)?.is_dir() {
                Ok(())
            } else {
                Err(Error::new(
                    ErrorCode::Storage,
                    "Backup path must be a regular directory",
                ))
            }
        }
        Err(error) => Err(error.into()),
    }
}

fn daily_snapshots(
    folder: &Path,
    id: &str,
    migrations: &[&str],
) -> Result<Vec<(u64, i64, PathBuf)>, Error> {
    match fs::symlink_metadata(folder) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => {
            return Err(Error::new(
                ErrorCode::Storage,
                "Backup path must be a regular directory",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    }
    let prefix = format!("daily-{id}-");
    let mut snapshots = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        if let Some((day, revision)) = name
            .to_str()
            .and_then(|name| {
                name.strip_prefix(&prefix)?
                    .strip_suffix(".sqlite")?
                    .split_once('-')
            })
            .and_then(|(day, revision)| {
                Some((day.parse::<u64>().ok()?, revision.parse::<i64>().ok()?))
            })
            && entry.file_type()?.is_file()
            && name == format!("{prefix}{day}-{revision}.sqlite").as_str()
            && revision > 0
            && valid_daily_snapshot(&entry.path(), id, migrations, revision)?
        {
            snapshots.push((day, revision, entry.path()));
        }
    }
    snapshots.sort_unstable();
    Ok(snapshots)
}

fn valid_daily_snapshot(
    path: &Path,
    id: &str,
    migrations: &[&str],
    revision: i64,
) -> Result<bool, Error> {
    let inspect = || -> Result<bool, Error> {
        #[cfg(not(target_os = "linux"))]
        let mut connection = read_file(path)?;
        #[cfg(target_os = "linux")]
        let mut connection = {
            let dirs = crate::identity::directories(path.parent().ok_or_else(|| {
                Error::new(ErrorCode::InvalidDestination, "Missing backup parent")
            })?)?;
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| Error::new(ErrorCode::InvalidDestination, "Invalid backup name"))?;
            crate::snapshot_linux::memory_database(dirs.last().unwrap(), name)?.0
        };
        let transaction = connection.transaction()?;
        validate(&transaction, id, migrations)?;
        if metadata(&transaction)?.0 != revision {
            return Ok(false);
        }
        check(&transaction)?;
        Ok(true)
    };
    match inspect() {
        Err(error)
            if matches!(
                error.code(),
                ErrorCode::InvalidCatalog
                    | ErrorCode::IntegrityFailed
                    | ErrorCode::NewerSchema
                    | ErrorCode::UnsupportedSchema
                    | ErrorCode::RecoveryRequired
            ) =>
        {
            Ok(false)
        }
        result => result,
    }
}

fn daily_due(snapshots: &[(u64, i64, PathBuf)], day: u64, revision: i64) -> bool {
    snapshots
        .last()
        .map_or(revision > 0, |&(previous_day, previous_revision, _)| {
            day > previous_day && revision > previous_revision
        })
}

pub(crate) fn snapshot(
    root: &Path,
    folder: &Path,
    prefix: &str,
    name: Option<&str>,
    _reservation: &Connection,
) -> Result<PathBuf, Error> {
    #[cfg(target_os = "linux")]
    return crate::snapshot_linux::create_snapshot(root, folder, prefix, name, _reservation);
    #[cfg(not(target_os = "linux"))]
    {
        let temp = tempfile::Builder::new()
            .prefix(prefix)
            .suffix(".tmp")
            .tempfile_in(folder)?;
        // The calling transaction reserves the writer lock. Use a second connection for the committed view.
        let source = read(root)?;
        let mut destination = connect(temp.path(), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        match Backup::new(&source, &mut destination)?.step(-1)? {
            StepResult::Done => {}
            _ => {
                return Err(Error::new(
                    ErrorCode::Busy,
                    "Could not finish the SQLite snapshot",
                ));
            }
        }
        check(&destination)?;
        drop(destination);
        temp.as_file().sync_all()?;
        let path = match name {
            Some(name) => folder.join(name),
            None => temp.path().with_extension("sqlite"),
        };
        temp.persist_noclobber(&path).map_err(|error| {
            Error::new(
                ErrorCode::BackupFailed,
                format!(
                    "Could not publish snapshot {} without replacing an existing file: {}",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    error.error,
                ),
            )
        })?;
        Ok(path)
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn migrate_memory(connection: &mut Connection, id: &str) -> Result<(), Error> {
    let tx = connection.transaction()?;
    let version = validate(&tx, id, MIGRATIONS)?;
    for sql in &MIGRATIONS[(version - INITIAL_SCHEMA) as usize..] {
        apply_migration(&tx, sql)?;
    }
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    validate(&tx, id, MIGRATIONS)?;
    metadata(&tx)?;
    check(&tx)?;
    tx.commit()?;
    Ok(())
}

// Linux cannot inode-conditionally unlink old backup names. Cap automatic
// creation by retained names, including invalid/corrupt snapshots, and never
// delete them. Manual/pre-migration snapshots remain explicit operations.
fn daily_slot_available(folder: &Path, id: &str) -> Result<bool, Error> {
    #[cfg(target_os = "linux")]
    return Ok(retained_daily_count(folder, id)? < DAILY_LIMIT);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (folder, id);
        Ok(true)
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn retained_daily_count(folder: &Path, id: &str) -> Result<usize, Error> {
    let prefix = format!("daily-{id}-");
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e.into()),
    };
    let mut count = 0;
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        if let Some((day, revision)) = name.to_str().and_then(|name| {
            name.strip_prefix(&prefix)?
                .strip_suffix(".sqlite")?
                .split_once('-')
        }) && let (Ok(day_num), Ok(rev_num)) = (day.parse::<u64>(), revision.parse::<i64>())
            && day == day_num.to_string()
            && revision == rev_num.to_string()
            && rev_num > 0
        {
            count += 1;
        }
    }
    Ok(count)
}

#[cfg(target_os = "linux")]
pub(crate) const DAILY_SNAPSHOT_LIMIT: usize = DAILY_LIMIT;
