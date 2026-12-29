use serde::Serialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{Error, ErrorCode, Library, catalog, db};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackupKind {
    Daily,
    PreMigration,
    Manual,
}

#[derive(Clone, Debug, Serialize)]
pub struct BackupInfo {
    pub name: String,
    pub kind: BackupKind,
    pub schema_version: i64,
    pub catalog_revision: i64,
    pub bytes: u64,
}

#[cfg(target_os = "linux")]
#[derive(Debug, Serialize)]
pub struct BackupDailyRetention {
    pub limit: usize,
    pub retained: usize,
    pub paused: bool,
}

pub(crate) struct VerifiedSnapshot {
    #[cfg(windows)]
    pub(crate) path: PathBuf,
    pub(crate) info: BackupInfo,
    #[cfg(windows)]
    _file: fs::File,
    #[cfg(windows)]
    _directories: Vec<fs::File>,
    #[cfg(target_os = "linux")]
    pub(crate) connection: rusqlite::Connection,
}

struct NamedBackup {
    kind: BackupKind,
    version: Option<i64>,
    revision: Option<i64>,
}

fn decimal(value: &str) -> Option<i64> {
    let n: i64 = value.parse().ok()?;
    (n >= 0 && value == n.to_string()).then_some(n)
}

fn suffix_valid(suffix: &str) -> bool {
    !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

fn backup_name(name: &str, id: &str) -> Option<NamedBackup> {
    if name.len() > 128 {
        return None;
    }
    let stem = name.strip_suffix(".sqlite")?;
    if let Some(fields) = stem.strip_prefix(&format!("daily-{id}-")) {
        let (day, revision) = fields.split_once('-')?;
        decimal(day)?;
        let revision = decimal(revision)?;
        return (revision > 0).then_some(NamedBackup {
            kind: BackupKind::Daily,
            version: None,
            revision: Some(revision),
        });
    }
    if let Some(fields) = stem.strip_prefix(&format!("manual-{id}-")) {
        let (revision, suffix) = fields.split_once('-')?;
        return suffix_valid(suffix).then_some(NamedBackup {
            kind: BackupKind::Manual,
            version: None,
            revision: Some(decimal(revision)?),
        });
    }
    let (version, rest) = stem
        .strip_prefix(&format!("pre-migration-{id}-"))?
        .split_once("-to-")?;
    let (new_version, suffix) = rest.split_once('-')?;
    let version = decimal(version)?;
    let new_version = decimal(new_version)?;
    (version > 0 && new_version > version && suffix_valid(suffix)).then_some(NamedBackup {
        kind: BackupKind::PreMigration,
        version: Some(version),
        revision: None,
    })
}

fn invalid_destination() -> Error {
    Error::new(
        ErrorCode::InvalidDestination,
        "Invalid backup snapshot name or location",
    )
}

fn safe_folder(library: &Library, create: bool) -> Result<Option<PathBuf>, Error> {
    let folder = library.root.join("backups");
    #[cfg(target_os = "linux")]
    if create {
        let guards = crate::identity::directories(&library.root)?;
        return Ok(
            crate::snapshot_linux::backup_dir(&library.root, guards.last().unwrap(), true)?
                .map(|_| folder),
        );
    }
    #[cfg(not(target_os = "linux"))]
    if create {
        match fs::create_dir(&folder) {
            Ok(()) => (),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => (),
            Err(error) => return Err(error.into()),
        }
    }
    match fs::symlink_metadata(&folder) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => Ok(Some(folder)),
        Ok(_) => Err(invalid_destination()),
        Err(error) if error.kind() == io::ErrorKind::NotFound && !create => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn open_snapshot(library: &Library, name: &str) -> Result<VerifiedSnapshot, Error> {
    let expected = backup_name(name, &library.id).ok_or_else(invalid_destination)?;
    let folder = safe_folder(library, false)?
        .ok_or_else(|| Error::new(ErrorCode::NotFound, "Backup folder is missing"))?;
    #[cfg(any(windows, target_os = "linux"))]
    let directories = crate::identity::directories(&folder)?;
    let path = folder.join(name);
    #[cfg(any(windows, target_os = "linux"))]
    let file = crate::identity::open(&path)?;
    #[cfg(target_os = "linux")]
    let stamp = crate::identity::stamp(&file)?;
    let mut db = db::read_file(&path)?;
    let transaction = db.transaction()?;
    let version = db::validate(&transaction, &library.id, db::MIGRATIONS)?;
    let (revision, settings) = db::metadata(&transaction)?;
    if expected.version.is_some_and(|expected| expected != version)
        || expected
            .revision
            .is_some_and(|expected| expected != revision)
        || revision < 0
        || !serde_json::from_str::<serde_json::Value>(&settings)
            .is_ok_and(|value| value.is_object())
    {
        return Err(Error::new(
            ErrorCode::InvalidCatalog,
            "Backup metadata does not match the catalog or its name",
        ));
    }
    db::check(&transaction)?;
    #[cfg(target_os = "linux")]
    crate::identity::unchanged(&path, &file, &stamp)?;
    #[cfg(any(windows, target_os = "linux"))]
    let bytes = file.metadata()?.len();
    #[cfg(not(any(windows, target_os = "linux")))]
    let bytes = fs::metadata(&path)?.len();
    Ok(VerifiedSnapshot {
        #[cfg(windows)]
        path,
        info: BackupInfo {
            name: name.into(),
            kind: expected.kind,
            schema_version: version,
            catalog_revision: revision,
            bytes,
        },
        #[cfg(any(windows, target_os = "linux"))]
        _file: file,
        #[cfg(any(windows, target_os = "linux"))]
        _directories: directories,
    })
}

impl Library {
    /// Create a confirmed, non-overwriting metadata snapshot; does not copy media.
    pub fn create_backup(&self) -> Result<BackupInfo, Error> {
        #[cfg(any(windows, target_os = "linux"))]
        let _parent = crate::identity::directories(&self.root)?;
        let folder = safe_folder(self, true)?.ok_or_else(invalid_destination)?;
        #[cfg(any(windows, target_os = "linux"))]
        let _directories = crate::identity::directories(&folder)?;

        // Hold the SQLite writer reservation until the second connection has
        // backed up a complete, committed catalog. Do not copy its raw file.
        let mut connection = db::write(&self.root, &self.id)?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        catalog::ready(&transaction, self)?;
        let (revision, _) = db::metadata(&transaction)?;
        let prefix = format!("manual-{}-{revision}-", self.id);
        let path = db::snapshot(&self.root, &folder, &prefix, None, &transaction)?;
        drop(transaction);

        let name = path
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(invalid_destination)?;
        Ok(open_snapshot(self, name)?.info)
    }

    /// On Linux retained names (including invalid snapshots) count toward the
    /// cap; never delete them silently to make room for an automatic backup.
    #[cfg(target_os = "linux")]
    pub fn backup_daily_retention(path: &Path) -> Result<BackupDailyRetention, Error> {
        let library = Self::from_manifest(path)?;
        let guards = crate::identity::directories(&library.root)?;
        let retained = match crate::snapshot_linux::backup_dir(
            &library.root,
            guards.last().unwrap(),
            false,
        )? {
            Some(fd) => {
                let count = db::retained_daily_count(&library.root.join("backups"), &library.id)?;
                crate::snapshot_linux::checked_directory(&library.root.join("backups"), &fd)?;
                count
            }
            None => 0,
        };
        let limit = db::DAILY_SNAPSHOT_LIMIT;
        Ok(BackupDailyRetention {
            limit,
            retained,
            paused: retained >= limit,
        })
    }

    /// List only validated metadata snapshots of this library, without rotating them.
    pub fn list_backups(path: &Path) -> Result<Vec<BackupInfo>, Error> {
        Self::from_manifest(path)?.list_validated_backups()
    }

    fn list_validated_backups(&self) -> Result<Vec<BackupInfo>, Error> {
        let Some(folder) = safe_folder(self, false)? else {
            return Ok(Vec::new());
        };
        #[cfg(any(windows, target_os = "linux"))]
        let _directories = crate::identity::directories(&folder)?;
        let mut listed = Vec::new();
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if backup_name(name, &self.id).is_none() || !entry.file_type()?.is_file() {
                continue;
            }
            match open_snapshot(self, name) {
                Ok(snapshot) => listed.push(snapshot.info),
                Err(error)
                    if matches!(
                        error.code(),
                        ErrorCode::InvalidCatalog
                            | ErrorCode::IntegrityFailed
                            | ErrorCode::RecoveryRequired
                            | ErrorCode::NewerSchema
                            | ErrorCode::UnsupportedSchema
                            | ErrorCode::NotFound
                            | ErrorCode::SourceUnavailable
                    ) => {}
                Err(error) => return Err(error),
            }
        }
        listed.sort_by(|a, b| {
            b.catalog_revision
                .cmp(&a.catalog_revision)
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(listed)
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn open_snapshot(library: &Library, name: &str) -> Result<VerifiedSnapshot, Error> {
    let guards = crate::identity::directories(&library.root)?;
    open_snapshot_at(library, name, guards.last().unwrap())
}

#[cfg(target_os = "linux")]
pub(crate) fn open_snapshot_at(
    library: &Library,
    name: &str,
    root: &fs::File,
) -> Result<VerifiedSnapshot, Error> {
    let expected = backup_name(name, &library.id).ok_or_else(invalid_destination)?;
    let folder = crate::snapshot_linux::backup_dir(&library.root, root, false)?
        .ok_or_else(|| Error::new(ErrorCode::NotFound, "Backup folder is missing"))?;
    let (connection, bytes) = crate::snapshot_linux::memory_database(&folder, name)?;
    let version = db::validate(&connection, &library.id, db::MIGRATIONS)?;
    let (revision, settings) = db::metadata(&connection)?;
    if expected.version.is_some_and(|v| v != version)
        || expected.revision.is_some_and(|r| r != revision)
        || revision < 0
        || !serde_json::from_str::<serde_json::Value>(&settings).is_ok_and(|v| v.is_object())
    {
        return Err(Error::new(
            ErrorCode::InvalidCatalog,
            "Backup metadata does not match the catalog or its name",
        ));
    }
    db::check(&connection)?;
    crate::snapshot_linux::checked_directory(&library.root.join("backups"), &folder)?;
    Ok(VerifiedSnapshot {
        info: BackupInfo {
            name: name.to_owned(),
            kind: expected.kind,
            schema_version: version,
            catalog_revision: revision,
            bytes,
        },
        connection,
    })
}
