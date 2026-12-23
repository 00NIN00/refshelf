use std::{
    fs::{self, File, OpenOptions, TryLockError},
    io,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
    thread,
    time::{Duration, Instant},
};

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

use crate::{Error, ErrorCode, ItemInfo, Library, db, identity, item, library::recovery};

#[cfg(test)]
#[path = "file-operation-tests.rs"]
mod tests;

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ImportIntent {
    pub id: String,
    pub existing: bool,
    pub stage: String,
    pub name: String,
    pub target: String,
    pub fingerprint: String,
    pub size: u64,
    pub media_type: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub tags: Vec<String>,
    pub collections: Vec<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct RenameIntent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_id: Option<[u32; 3]>,
    pub id: String,
    pub owned: bool,
    pub original: String,
    pub target: String,
    pub name: String,
    pub fingerprint: String,
    pub size: u64,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct TrashIntent {
    pub id: String,
    pub owned: bool,
    pub original: String,
    pub fingerprint: String,
    pub size: u64,
    pub file_id: [u32; 3],
    #[serde(default)]
    pub observed_receipt: Option<String>,
    pub receipt: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) enum Intent {
    Import(ImportIntent),
    Rename(RenameIntent),
    Trash(TrashIntent),
}

pub(crate) fn require_windows_disk(path: &Path) -> Result<(), Error> {
    if path.has_root()
        && matches!(path.components().next(), Some(Component::Prefix(prefix))
        if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    {
        Ok(())
    } else {
        Err(Error::new(
            ErrorCode::InvalidDestination,
            "A local Windows drive path is required",
        ))
    }
}

pub(crate) fn staged(library: &Library) -> Result<PathBuf, Error> {
    let path = library.root.join("staging");
    require_windows_disk(&path)?;
    identity::folder(&path)?;
    Ok(path)
}

fn owned_path(library: &Library, path: &str) -> Result<PathBuf, Error> {
    let segments: Vec<_> = path.split('/').collect();
    let ["media", segments @ .., name] = segments.as_slice() else {
        return Err(pending("Invalid owned file path"));
    };
    let mut resolved = library.root.join("media");
    identity::folder(&resolved)?;
    for segment in segments {
        if !recovery::valid_destination_name(segment) {
            return Err(pending("Invalid owned directory component"));
        }
        resolved.push(segment);
        identity::folder(&resolved)?;
    }
    if !recovery::valid_destination_name(name) {
        return Err(pending("Invalid owned file name"));
    }
    Ok(resolved.join(name))
}

pub(crate) fn own_file(library: &Library, path: &str) -> Result<PathBuf, Error> {
    owned_path(library, path)
}

pub(crate) fn external_path(path: &str) -> Result<PathBuf, Error> {
    let path = PathBuf::from(path);
    require_windows_disk(&path)?;
    if path
        .components()
        .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
        || path
            .file_name()
            .and_then(|component| component.to_str())
            .is_none_or(|name| !recovery::valid_destination_name(name))
    {
        return Err(pending("Invalid external file path"));
    }
    Ok(path)
}

pub(crate) fn lock(library: &Library) -> Result<File, Error> {
    if !library.writable {
        return Err(Error::new(
            ErrorCode::AccessDenied,
            "The library was opened read-only",
        ));
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(staged(library)?.join("p03.lock"))?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(pending("Invalid file-operation lock"));
    }
    let started = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if started.elapsed() < Duration::from_secs(2) => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(TryLockError::WouldBlock) => {
                return Err(Error::new(
                    ErrorCode::Busy,
                    "Another process is changing library files",
                ));
            }
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
    }
}

fn pending(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::FileOperationPending, message)
}

fn read_intent(connection: &Connection) -> Result<Option<Intent>, Error> {
    let json: Option<String> = connection
        .query_row(
            "SELECT intent FROM pending_file_operation WHERE singleton=1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    json.map(|json| {
        serde_json::from_str(&json)
            .map_err(|error| pending(format!("Invalid file intent: {error}")))
    })
    .transpose()
}

pub(crate) fn recover_on_open(library: &Library) -> Result<(), Error> {
    let mut connection = db::read(&library.root)?;
    let probe = connection.transaction()?;
    if db::validate(&probe, &library.id, db::MIGRATIONS)? != db::SCHEMA_VERSION
        || read_intent(&probe)?.is_none()
    {
        return Ok(());
    }
    drop(probe);
    let _guard = lock(library)?;
    reconcile(library)
}

fn write_transaction<'a>(
    connection: &'a mut Connection,
    id: &str,
) -> Result<Transaction<'a>, Error> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if db::validate(&transaction, id, db::MIGRATIONS)? != db::SCHEMA_VERSION {
        return Err(Error::new(
            ErrorCode::UnsupportedSchema,
            "Catalog changed while opening a file transaction",
        ));
    }
    Ok(transaction)
}

pub(crate) fn record(library: &Library, intent: &Intent) -> Result<(), Error> {
    let mut connection = db::write(&library.root, &library.id)?;
    let transaction = write_transaction(&mut connection, &library.id)?;
    let json = serde_json::to_string(intent).map_err(|error| pending(error.to_string()))?;
    transaction.execute("INSERT INTO pending_file_operation VALUES(1, ?1)", [json])?;
    transaction.commit()?;
    Ok(())
}

pub(crate) fn observe_trash(
    library: &Library,
    expected: &TrashIntent,
    receipt: String,
) -> Result<(), Error> {
    let mut connection = db::write(&library.root, &library.id)?;
    let transaction = write_transaction(&mut connection, &library.id)?;
    let Some(Intent::Trash(mut saved)) = read_intent(&transaction)? else {
        return Err(pending("Trash intent is missing"));
    };
    if saved.id != expected.id
        || saved.original != expected.original
        || saved.file_id != expected.file_id
        || saved.receipt.is_some()
    {
        return Err(pending("Trash intent changed"));
    }
    saved.observed_receipt = Some(receipt);
    let json =
        serde_json::to_string(&Intent::Trash(saved)).map_err(|error| pending(error.to_string()))?;
    transaction.execute(
        "UPDATE pending_file_operation SET intent=?1 WHERE singleton=1",
        [json],
    )?;
    transaction.commit()?;
    Ok(())
}
pub(crate) fn confirm_trash(
    library: &Library,
    expected: &TrashIntent,
    receipt: String,
) -> Result<(), Error> {
    if receipt.is_empty() {
        return Err(pending("Recycle receipt is empty"));
    }
    let mut connection = db::write(&library.root, &library.id)?;
    let transaction = write_transaction(&mut connection, &library.id)?;
    let Some(Intent::Trash(mut saved)) = read_intent(&transaction)? else {
        return Err(pending("Trash intent is missing"));
    };
    if saved.id != expected.id
        || saved.original != expected.original
        || saved.fingerprint != expected.fingerprint
        || saved.owned != expected.owned
        || saved.size != expected.size
        || saved.file_id != expected.file_id
        || saved.receipt.is_some()
    {
        return Err(pending("Trash intent changed before confirmation"));
    }
    saved.receipt = Some(receipt);
    let json =
        serde_json::to_string(&Intent::Trash(saved)).map_err(|error| pending(error.to_string()))?;
    transaction.execute(
        "UPDATE pending_file_operation SET intent=?1 WHERE singleton=1",
        [json],
    )?;
    transaction.commit()?;
    Ok(())
}
pub(crate) use crate::catalog::require_assignments;

fn apply_import(transaction: &Transaction<'_>, change: &ImportIntent) -> Result<(), Error> {
    let size =
        i64::try_from(change.size).map_err(|_| pending("File size exceeds the catalog range"))?;
    let fields = params![
        change.id,
        change.target,
        change.fingerprint,
        size,
        change.media_type,
        change.width,
        change.height,
        change.name,
    ];
    let was_archived: bool = if change.existing {
        transaction.query_row(
            "SELECT state='archived' FROM cards WHERE id=?1",
            [&change.id],
            |r| r.get(0),
        )?
    } else {
        false
    };
    let changed = if change.existing {
        transaction.execute(
            "UPDATE cards SET own_path=?2, fingerprint=?3, byte_size=?4, media_type=?5,
                width=?6, height=?7, original_name=coalesce(original_name, ?8), state='available',
                external_path=NULL, archived_fingerprint=NULL, last_own_path=NULL, last_own_fingerprint=NULL, state_reason=NULL, modified_at=CURRENT_TIMESTAMP
             WHERE id=?1 AND own_path IS NULL AND (fingerprint=?3 OR archived_fingerprint=?3)",
            fields,
        )?
    } else {
        transaction.execute(
            "INSERT INTO cards(id, own_path, fingerprint, byte_size, media_type, width, height,
                 name, original_name, state) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, 'available')",
            fields,
        )?
    };
    if changed != 1 {
        return Err(pending(
            "The selected card changed before import could finish",
        ));
    }
    if was_archived {
        let notice = crate::catalog::new_id(transaction)?;
        transaction.execute(
            "INSERT INTO notifications(id,card_id,kind,path) VALUES(?1,?2,'import_restored',?3)",
            params![notice, change.id, change.target],
        )?;
    }
    transaction.execute("DELETE FROM source_files WHERE card_id=?1", [&change.id])?;
    for tag in &change.tags {
        transaction.execute(
            "INSERT INTO card_tags VALUES(?1, ?2) ON CONFLICT DO NOTHING",
            params![change.id, tag],
        )?;
    }
    for collection in &change.collections {
        transaction.execute(
            "INSERT INTO collection_cards VALUES(?1, ?2) ON CONFLICT DO NOTHING",
            params![collection, change.id],
        )?;
    }
    Ok(())
}

fn paths(library: &Library, intent: &Intent) -> Result<(PathBuf, PathBuf), Error> {
    match intent {
        Intent::Import(change) => {
            if !change.stage.starts_with("p03-import-")
                || !recovery::valid_destination_name(&change.stage)
            {
                return Err(pending("Invalid import staging name"));
            }
            Ok((
                staged(library)?.join(&change.stage),
                owned_path(library, &change.target)?,
            ))
        }
        Intent::Rename(change) => {
            let resolve = |path| {
                if change.owned {
                    owned_path(library, path)
                } else {
                    external_path(path)
                }
            };
            let old = resolve(&change.original)?;
            let new = resolve(&change.target)?;
            if old.parent() != new.parent() || old.file_name() == new.file_name() {
                return Err(pending("Invalid rename journal paths"));
            }
            Ok((old, new))
        }
        Intent::Trash(_) => Err(pending("Trash does not have a publish destination")),
    }
}

pub(crate) fn finalize(library: &Library, intent: Option<&Intent>) -> Result<(), Error> {
    let mut connection = db::write(&library.root, &library.id)?;
    let transaction = write_transaction(&mut connection, &library.id)?;
    match intent {
        Some(Intent::Import(change)) => apply_import(&transaction, change)?,
        Some(Intent::Rename(change)) => {
            let column = if change.owned {
                "own_path"
            } else {
                "external_path"
            };
            let updated = transaction.execute(
                &format!(
                    "UPDATE cards SET {column}=?2, name=?3, modified_at=CURRENT_TIMESTAMP
                          WHERE id=?1 AND {column}=?4"
                ),
                params![change.id, change.target, change.name, change.original],
            )?;
            if updated != 1 {
                return Err(pending(
                    "The selected card changed before rename could finish",
                ));
            }
            if !change.owned {
                transaction.execute(
                    "UPDATE source_files SET path=?2 WHERE card_id=?1 AND path=?3",
                    params![change.id, change.target, change.original],
                )?;
            }
        }
        Some(Intent::Trash(change)) => {
            if change.receipt.as_deref().is_none_or(str::is_empty) {
                return Err(pending("Trash operation has no durable recycle receipt"));
            }
            let changed = if change.owned {
                transaction.execute("UPDATE cards SET last_own_path=own_path,last_own_fingerprint=?3,own_path=NULL,external_path=NULL,state='archived',state_reason='trash',archived_fingerprint=fingerprint WHERE id=?1 AND own_path=?2 AND fingerprint=?3",params![change.id,change.original,change.fingerprint])?
            } else {
                transaction.execute("UPDATE cards SET state='archived',state_reason='trash',archived_fingerprint=fingerprint WHERE id=?1 AND external_path=?2 AND own_path IS NULL AND fingerprint=?3",params![change.id,change.original,change.fingerprint])?
            };
            if changed != 1 {
                return Err(pending("Card changed while recycle was pending"));
            }
            if !change.owned {
                transaction.execute(
                    "UPDATE source_files SET availability='missing' WHERE card_id=?1 AND path=?2",
                    params![change.id, change.original],
                )?;
            }
        }
        None => {}
    }
    if intent.is_some() {
        transaction.execute(
            "UPDATE library SET revision=revision+1 WHERE singleton=1",
            [],
        )?;
    }
    transaction.execute("DELETE FROM pending_file_operation WHERE singleton=1", [])?;
    transaction.commit()?;
    Ok(())
}

pub(crate) fn exact_exists(path: &Path) -> Result<bool, Error> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
        Ok(_) => {}
    }
    // A case-insensitive lookup can resolve both spellings during case-only rename.
    let parent = path
        .parent()
        .ok_or_else(|| pending("File operation path has no parent"))?;
    let name = path
        .file_name()
        .ok_or_else(|| pending("File operation path has no name"))?;
    for entry in fs::read_dir(parent)? {
        if entry?.file_name() == name {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn reconcile(library: &Library) -> Result<(), Error> {
    let connection = db::read(&library.root)?;
    let Some(intent) = read_intent(&connection)? else {
        return Ok(());
    };
    drop(connection);
    if let Intent::Trash(change) = &intent {
        if change.receipt.as_deref().is_none_or(str::is_empty) {
            let original = if change.owned {
                library.root.join(&change.original).display().to_string()
            } else {
                change.original.clone()
            };
            let receipt = change.observed_receipt.as_deref().unwrap_or("unknown");
            return Err(pending(format!(
                "Recycle outcome is ambiguous; preserve the catalog and files. Original path: {original}; observed recycle path: {receipt}"
            )));
        }
        return finalize(library, Some(&intent));
    }
    let (old, new) = paths(library, &intent)?;
    let _rename_directories = if matches!(intent, Intent::Rename(_)) {
        Some(identity::directories(
            old.parent()
                .ok_or_else(|| pending("Rename source has no parent"))?,
        )?)
    } else {
        None
    };
    let check_rename_identity = |file: &File| -> Result<(), Error> {
        if let Intent::Rename(change) = &intent
            && let Some(file_id) = change.file_id
            && identity::stamp(file)?.id != file_id
        {
            return Err(pending(
                "Rename journal file identity differs; preserve both locations",
            ));
        }
        Ok(())
    };
    let (fingerprint, size) = match &intent {
        Intent::Import(change) => (&change.fingerprint, change.size),
        Intent::Rename(change) => (&change.fingerprint, change.size),
        Intent::Trash(_) => unreachable!("trash was reconciled above"),
    };
    match (exact_exists(&old)?, exact_exists(&new)?) {
        (true, false) => {
            let original = identity::verify(&old, fingerprint, size)
                .map_err(|error| pending(format!("Cannot verify unpublished file: {error}")))?;
            check_rename_identity(&original)?;
            finalize(library, None)?;
            drop(original);
            if matches!(intent, Intent::Import(_)) {
                fs::remove_file(old)?;
            }
        }
        (false, true) => {
            let published = identity::verify(&new, fingerprint, size)
                .map_err(|error| pending(format!("Cannot verify published file: {error}")))?;
            check_rename_identity(&published)?;
            finalize(library, Some(&intent))?;
        }
        _ => {
            return Err(pending(format!(
                "Cannot reconcile file operation. Preserve both locations: {} and {}",
                old.display(),
                new.display()
            )));
        }
    }
    Ok(())
}

pub(crate) fn run(
    library: &Library,
    intent: &Intent,
    expected: &identity::Stamp,
) -> Result<(), Error> {
    let (old, new) = paths(library, intent)?;
    record(library, intent)?;
    if let Err(error) = recovery::publish(&old, &new) {
        finalize(library, None).map_err(|cleanup| {
            pending(format!("Move failed ({error}). Journal remains: {cleanup}"))
        })?;
        if matches!(intent, Intent::Import(_)) {
            fs::remove_file(old)?;
        }
        return Err(error);
    }
    let verified = identity::open(&new).and_then(|file| {
        if identity::stamp(&file)? == *expected {
            Ok(file)
        } else {
            Err(pending("The file changed during publication"))
        }
    });
    let _published =
        verified.map_err(|error| pending(format!("Cannot confirm published file: {error}")))?;
    finalize(library, Some(intent)).map_err(|error| {
        pending(format!(
            "File moved but catalog commit needs recovery: {error}"
        ))
    })
}

pub(crate) fn require_external_primary_identity(
    connection: &Connection,
    id: &str,
    original: &str,
    parent: &Path,
    expected: &identity::Stamp,
) -> Result<(), Error> {
    let mut statement = connection.prepare(
        "SELECT s.path, f.file_identity FROM source_files f JOIN sources s ON s.id=f.source_id
         WHERE f.card_id=?1 AND f.path=?2 AND s.enabled=1 AND f.availability='available'",
    )?;
    let identity = serde_json::to_string(&expected.id)
        .map_err(|error| Error::new(ErrorCode::Storage, error.to_string()))?;
    let roots = statement
        .query_map(params![id, original], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    if roots.iter().any(|(root, saved)| {
        parent.starts_with(root)
            && saved.as_deref() == Some(identity.as_str())
            && crate::sources::regular_directory_chain(Path::new(root))
                .is_ok_and(|resolved| resolved == Path::new(root))
    }) {
        Ok(())
    } else {
        Err(Error::new(
            ErrorCode::Conflict,
            "The external file is no longer the indexed original in an enabled source; rescan the folder first",
        ))
    }
}

fn run_rename(
    library: &Library,
    intent: &Intent,
    file: &File,
    expected: &identity::Stamp,
) -> Result<(), Error> {
    let (old, new) = paths(library, intent)?;
    // Reject unsupported file-identity semantics before journaling or renaming.
    identity::require_rename_volume(file)?;
    record(library, intent)?;
    if !identity::rename_path_matches(&old, file, expected) {
        return Err(pending(
            "Original changed before rename; preserve the pending operation",
        ));
    }
    if let Err(error) = identity::rename_noreplace(file, &new) {
        if identity::rename_path_matches(&old, file, expected) {
            finalize(library, None).map_err(|cleanup| {
                pending(format!(
                    "Rename failed ({error}). Journal remains: {cleanup}"
                ))
            })?;
            return Err(error);
        }
        return Err(pending(format!("Could not confirm rename result: {error}")));
    }
    if !identity::rename_path_matches(&new, file, expected) || !exact_exists(&new)? {
        return Err(pending(
            "Cannot confirm renamed file; preserve both locations",
        ));
    }
    finalize(library, Some(intent)).map_err(|error| {
        pending(format!(
            "File renamed but catalog commit needs recovery: {error}"
        ))
    })
}

impl Library {
    pub fn rename(&self, id: &str, new_name: &str) -> Result<ItemInfo, Error> {
        if !recovery::valid_destination_name(new_name) {
            return Err(Error::new(
                ErrorCode::InvalidName,
                "Expected a valid Windows file name stem",
            ));
        }
        let _guard = lock(self)?;
        reconcile(self)?;
        let connection = db::read(&self.root)?;
        let current = item::read(&connection, id)?;
        if current.state != "available" {
            return Err(Error::new(
                ErrorCode::SourceUnavailable,
                "The primary file is unavailable",
            ));
        }
        let (original, old, owned) = if let Some(path) = current.own_path.as_deref() {
            (path, owned_path(self, path)?, true)
        } else if let Some(path) = current.external_path.as_deref() {
            (path, external_path(path)?, false)
        } else {
            return Err(Error::new(
                ErrorCode::SourceUnavailable,
                "The card has no primary file",
            ));
        };
        let name = match old.extension().and_then(|extension| extension.to_str()) {
            Some(extension) => format!("{new_name}.{extension}"),
            None => new_name.to_owned(),
        };
        if !recovery::valid_destination_name(&name) || name.encode_utf16().count() > 255 {
            return Err(Error::new(
                ErrorCode::InvalidName,
                "The new name with its extension is invalid",
            ));
        }
        let parent = old
            .parent()
            .ok_or_else(|| pending("Rename source has no parent"))?;
        let _directories = identity::directories(parent)?;
        let mut file = identity::open_for_rename(&old)?;
        if old
            .file_name()
            .is_some_and(|old_name| old_name == name.as_str())
        {
            return Ok(current);
        }
        let new = old.with_file_name(&name);
        if exact_exists(&new)? {
            return Err(Error::new(
                ErrorCode::AlreadyExists,
                "The renamed file would overwrite an existing file",
            ));
        }
        let target = if owned {
            let (directory, _) = original
                .rsplit_once('/')
                .ok_or_else(|| pending("Invalid owned path"))?;
            format!("{directory}/{name}")
        } else {
            new.to_str()
                .ok_or_else(|| {
                    Error::new(
                        ErrorCode::InvalidName,
                        "The path cannot be encoded as UTF-8",
                    )
                })?
                .to_owned()
        };
        let expected = identity::stamp(&file)?;
        let (fingerprint, size) = identity::stream(&mut file, io::sink(), || Ok(()))?;
        if !owned {
            require_external_primary_identity(&connection, id, original, parent, &expected)?;
        }
        if !identity::rename_path_matches(&old, &file, &expected) {
            return Err(Error::new(
                ErrorCode::SourceChanged,
                "Original changed before rename",
            ));
        }
        if current.fingerprint.as_deref() != Some(fingerprint.as_str())
            || current.byte_size.and_then(|size| u64::try_from(size).ok()) != Some(size)
        {
            return Err(Error::new(
                ErrorCode::Conflict,
                format!(
                    "Card {id} no longer matches its primary file: {}",
                    old.display()
                ),
            ));
        }
        let intent = Intent::Rename(RenameIntent {
            file_id: Some(expected.id),
            id: id.into(),
            owned,
            original: original.into(),
            target,
            name,
            fingerprint,
            size,
        });
        run_rename(self, &intent, &file, &expected)?;
        self.item_info(id)
    }
}
