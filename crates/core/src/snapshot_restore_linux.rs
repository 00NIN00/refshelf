//! Restore into a private, descriptor-anchored staging tree. SQLite mutations
//! take place only in a bounded in-memory DB; no on-disk journal is opened.
use super::*;
use crate::{
    backup, db, identity,
    library::{API_VERSION, FORMAT_VERSION, recovery},
    snapshot_linux as safe,
};
use refshelf_platform_linux as platform;
use std::{
    fs::{self, File},
    io::{self, Read, Seek},
};

fn invalid(msg: &str) -> Error {
    Error::new(ErrorCode::InvalidCatalog, msg)
}
fn destination_error(msg: &str) -> Error {
    Error::new(ErrorCode::InvalidDestination, msg)
}
fn changed(msg: &str) -> Error {
    Error::new(ErrorCode::SourceChanged, msg)
}
struct Item {
    id: String,
    path: String,
    fingerprint: Option<String>,
    size: Option<u64>,
}

fn copy_owned(source: &File, stage: &File, item: &Item) -> Result<Option<&'static str>, Error> {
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
    let mut source_dir = source.try_clone()?;
    for part in &parts[..parts.len() - 1] {
        source_dir = match platform::open_directory_at(&source_dir, part.as_ref()) {
            Ok(dir) => dir,
            Err(_) => return Ok(Some("owned_unavailable")),
        };
    }
    let leaf = parts.last().unwrap();
    let mut input = match platform::open_regular_at(&source_dir, leaf.as_ref()) {
        Ok(file) => file,
        Err(_) => return Ok(Some("owned_missing_or_unsafe")),
    };
    let stamp = identity::stamp(&input)?;
    if stamp.size != size {
        return Ok(Some("owned_bytes_changed"));
    }
    // First qualify the source by its recorded digest before creating an output.
    let check = platform::stream::<Error>(
        &mut (&mut input).take(size.saturating_add(1)),
        io::sink(),
        || Ok(()),
        |_| {},
    )?;
    if check != (hash.to_owned(), size)
        || identity::stamp(&input)? != stamp
        || identity::stamp(&platform::open_regular_at(&source_dir, leaf.as_ref())?)? != stamp
    {
        return Ok(Some("owned_bytes_changed"));
    }
    let mut out_dir = stage.try_clone()?;
    for part in &parts[..parts.len() - 1] {
        out_dir = match platform::open_directory_at(&out_dir, part.as_ref()) {
            Ok(dir) => dir,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                platform::create_directory_at(&out_dir, part.as_ref())?
            }
            Err(e) => return Err(e.into()),
        };
    }
    // A changed source during copy aborts the whole restoration, retaining any
    // uncertain private stage for inspection; never unlink a mutable path.
    let mut output = platform::anonymous_snapshot_at(&out_dir)?;
    input.rewind()?;
    let copied = platform::stream::<Error>(
        &mut (&mut input).take(size.saturating_add(1)),
        &mut output,
        || Ok(()),
        |_| {},
    )?;
    if copied != check
        || identity::stamp(&input)? != stamp
        || identity::stamp(&platform::open_regular_at(&source_dir, leaf.as_ref())?)? != stamp
    {
        return Err(changed("Owned original changed during restore"));
    }
    output.sync_all()?;
    output.rewind()?;
    if platform::stream::<Error>(
        &mut (&mut output).take(size.saturating_add(1)),
        io::sink(),
        || Ok(()),
        |_| {},
    )? != check
    {
        return Err(invalid("Restored media readback differs"));
    }
    platform::link_snapshot_at(&output, &out_dir, leaf.as_ref())?;
    out_dir.sync_all()?;
    let published = platform::open_regular_at(&out_dir, leaf.as_ref())?;
    if identity::stamp(&published)?.id != identity::stamp(&output)?.id {
        return Err(changed("Restored media pathname changed"));
    }
    Ok(None)
}

pub(super) fn restore(
    source: &Path,
    name: &str,
    destination: &Path,
) -> Result<RestoreReport, Error> {
    restore_with(source, name, destination, |_, _| Ok(()))
}

// A hook used only inside synthetic unit tests to deterministically exercise
// races at the publication boundary. Production supplies a no-op.
fn restore_with(
    source: &Path,
    name: &str,
    destination: &Path,
    before_publish: impl FnOnce(&Path, &Path) -> Result<(), Error>,
) -> Result<RestoreReport, Error> {
    let source = std::path::absolute(source)?;
    let source_guards = identity::directories(&source)?;
    let root = source_guards
        .last()
        .ok_or_else(|| invalid("Missing source library root"))?;
    let sid = identity::stamp(root)?.id;
    let manifest = safe::manifest_at(root)?;
    let original = Library::from_manifest_reader(source.clone(), manifest.as_slice())?;
    let snap = backup::open_snapshot_at(&original, name, root)?;
    let mut connection = snap.connection;
    let target = std::path::absolute(destination)?;
    let parent = target
        .parent()
        .ok_or_else(|| destination_error("Destination must have an existing parent"))?;
    let leaf = target
        .file_name()
        .and_then(|v| v.to_str())
        .filter(|v| recovery::valid_destination_name(v))
        .ok_or_else(|| destination_error("Invalid restore destination name"))?;
    let parents = identity::directories(parent)?;
    for dir in &parents {
        if identity::stamp(dir)?.id == sid {
            return Err(destination_error(
                "Destination must be outside source library",
            ));
        }
    }
    let parent_guard = parents
        .last()
        .ok_or_else(|| destination_error("Missing restore parent"))?;
    safe::require_private_parent(parent_guard)?;
    match fs::symlink_metadata(&target) {
        Ok(_) => {
            return Err(Error::new(
                ErrorCode::AlreadyExists,
                "Restore destination already exists",
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    };
    if snap.info.schema_version != db::SCHEMA_VERSION {
        db::migrate_memory(&mut connection, &original.id)?;
    }
    if connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM pending_file_operation)",
        [],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(Error::new(
            ErrorCode::FileOperationPending,
            "Snapshot captured a pending file operation and cannot be restored safely",
        ));
    }
    let items:Vec<_>=connection.prepare("SELECT id,own_path,fingerprint,byte_size FROM cards WHERE own_path IS NOT NULL AND state!='archived' ORDER BY id")?.query_map([],|r|Ok(Item{id:r.get(0)?,path:r.get(1)?,fingerprint:r.get(2)?,size:r.get::<_,Option<i64>>(3)?.and_then(|n|u64::try_from(n).ok())}))?.collect::<Result<_,_>>()?;
    let nonce: String =
        connection.query_row("SELECT lower(hex(randomblob(16)))", [], |r| r.get(0))?;
    let stage_name = format!(".refshelf-snapshot-{nonce}");
    let stage_path = parent.join(&stage_name);
    safe::checked_directory(parent, parent_guard)?;
    let stage = platform::create_directory_at(parent_guard, stage_name.as_ref())?;
    use std::os::unix::fs::MetadataExt;
    let stage_info = stage.metadata()?;
    if stage_info.uid() != platform::effective_uid() || stage_info.mode() & 0o077 != 0 {
        return Err(destination_error("Restore staging must be private"));
    }
    // From here, failures retain the stage and explicitly name it. No path
    // cleanup: the stage pathname may have been replaced by another process.
    let result = (|| -> Result<RestoreReport, Error> {
        let tx = connection.transaction()?;
        for folder in ["media", "staging", "previews", "backups"] {
            platform::create_directory_at(&stage, folder.as_ref())?.sync_all()?;
        }
        let mut issues = vec![];
        let mut copied_owned = 0;
        let mut copied_items = vec![];
        let mut changed_count = 0;
        for item in &items {
            if let Some(reason) = copy_owned(root, &stage, item)? {
                changed_count+=tx.execute("UPDATE cards SET state='missing',state_reason=?1 WHERE id=?2 AND (state!='missing' OR state_reason IS NOT ?1)",rusqlite::params![reason,item.id])?;
                issues.push(RestoreIssue {
                    id: item.id.clone(),
                    own_path: item.path.clone(),
                    reason,
                });
            } else {
                changed_count+=tx.execute("UPDATE cards SET state='available',state_reason=NULL WHERE id=?1 AND (state!='available' OR state_reason IS NOT NULL)",[&item.id])?;
                copied_items.push(item);
                copied_owned += 1;
            }
        }
        let disconnected_sources=tx.execute("UPDATE sources SET enabled=0,generation=generation+1,availability='unverified' WHERE enabled=1",[])?;
        changed_count += disconnected_sources;
        changed_count += tx.execute(
            "UPDATE sources SET availability='unverified' WHERE availability!='unverified'",
            [],
        )?;
        changed_count+=tx.execute("UPDATE source_files SET availability='unverified',file_identity=NULL WHERE availability!='unverified' OR file_identity IS NOT NULL",[])?;
        let external_unavailable=tx.execute("UPDATE cards SET state='source_unavailable',state_reason='restore_reconnect_required' WHERE own_path IS NULL AND state!='archived' AND (external_path IS NOT NULL OR EXISTS (SELECT 1 FROM source_files f WHERE f.card_id=cards.id)) AND (state!='source_unavailable' OR state_reason IS NOT 'restore_reconnect_required')",[])?;
        changed_count += external_unavailable;
        if changed_count > 0 {
            tx.execute(
                "UPDATE library SET revision=revision+1 WHERE singleton=1",
                [],
            )?;
        }
        tx.commit()?;
        let schema_version = db::validate(&connection, &original.id, db::MIGRATIONS)?;
        let (catalog_revision, settings) = db::metadata(&connection)?;
        let settings: serde_json::Value =
            serde_json::from_str(&settings).map_err(|_| invalid("Invalid settings"))?;
        if !settings.is_object() {
            return Err(invalid("Invalid settings"));
        }
        let data = safe::serialized(&mut connection)?;
        safe::write_verified_at(&stage, db::CATALOG, &data)?;
        safe::write_verified_at(&stage, "library.json", &manifest)?;
        // Verify bytes by reopening via held parent descriptor, not SQLite path.
        let (check, _) = safe::memory_database(&stage, db::CATALOG)?;
        db::validate(&check, &original.id, db::MIGRATIONS)?;
        db::check(&check)?;
        stage.sync_all()?;
        before_publish(parent, &stage_path)?;
        safe::checked_directory(&source, root)?;
        if safe::manifest_at(root)? != manifest {
            return Err(changed("Source manifest changed"));
        }
        safe::checked_directory(parent, parent_guard)?;
        safe::checked_directory(&stage_path, &stage)?;
        verify_tree(&stage, &data, &manifest, &copied_items)?;
        platform::publish_noreplace_at(
            parent_guard,
            stage_name.as_ref(),
            parent_guard,
            leaf.as_ref(),
        )?;
        parent_guard.sync_all()?;
        safe::checked_directory(parent, parent_guard)?;
        safe::checked_directory(&target, &stage)?;
        verify_tree(&stage, &data, &manifest, &copied_items)?;
        let (reopened, _) = safe::memory_database(&stage, db::CATALOG)?;
        db::validate(&reopened, &original.id, db::MIGRATIONS)?;
        db::check(&reopened)?;
        if safe::manifest_at(&stage)? != manifest {
            return Err(changed("Published manifest changed"));
        }
        Ok(RestoreReport {
            library: LibraryInfo {
                api_version: API_VERSION,
                library_id: original.id.clone(),
                format_version: FORMAT_VERSION,
                schema_version,
                catalog_revision,
                settings,
            },
            snapshot_name: name.to_owned(),
            copied_owned,
            issues,
            disconnected_sources,
            external_unavailable,
        })
    })();
    result.map_err(|e| {
        Error::new(
            e.code(),
            format!(
                "{e}; preserve and review any stage {} or destination {}",
                stage_path.display(),
                target.display()
            ),
        )
    })
}

fn verify_tree(stage: &File, data: &[u8], manifest: &[u8], items: &[&Item]) -> Result<(), Error> {
    if safe::capture_at(stage, db::CATALOG, safe::MAX_CATALOG)? != data
        || safe::manifest_at(stage)? != manifest
    {
        return Err(changed("Restore metadata changed before/after publication"));
    }
    for folder in ["media", "staging", "previews", "backups"] {
        platform::open_directory_at(stage, folder.as_ref())?;
    }
    for item in items {
        let parts: Vec<_> = item.path.split('/').collect();
        let mut dir = stage.try_clone()?;
        for part in &parts[..parts.len() - 1] {
            dir = platform::open_directory_at(&dir, part.as_ref())?;
        }
        let name = parts.last().unwrap();
        let mut file = platform::open_regular_at(&dir, name.as_ref())?;
        let stamp = identity::stamp(&file)?;
        let size = item.size.unwrap();
        if stamp.size != size
            || platform::stream::<Error>(
                &mut (&mut file).take(size.saturating_add(1)),
                io::sink(),
                || Ok(()),
                |_| {},
            )? != (item.fingerprint.clone().unwrap(), size)
            || identity::stamp(&file)? != stamp
            || identity::stamp(&platform::open_regular_at(&dir, name.as_ref())?)? != stamp
        {
            return Err(changed("Restored media changed before/after publication"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn parent_swap_preserves_stage_and_unrelated_directory() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("source");
        let lib = Library::init(&root).unwrap();
        let snap = lib.create_backup().unwrap();
        let parent = area.path().join("parent");
        let held = area.path().join("held");
        let outside = area.path().join("outside");
        fs::create_dir(&parent).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep"), b"keep").unwrap();
        let target = parent.join("destination");
        let original = fs::read(root.join(db::CATALOG)).unwrap();
        let err = restore_with(&root, &snap.name, &target, |p, _| {
            fs::rename(p, &held)?;
            symlink(&outside, p)?;
            Ok(())
        })
        .unwrap_err();
        assert!(err.to_string().contains("preserve and review"));
        assert!(!target.exists());
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&held).unwrap().count(), 1);
        assert_eq!(fs::read(root.join(db::CATALOG)).unwrap(), original);
    }

    #[test]
    fn destination_leaf_collision_preserves_existing_file_and_stage() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("source");
        let lib = Library::init(&root).unwrap();
        let snap = lib.create_backup().unwrap();
        let target = area.path().join("destination");
        let err = restore_with(&root, &snap.name, &target, |_, _| {
            fs::write(&target, b"keep")?;
            Ok(())
        })
        .unwrap_err();
        assert_eq!(err.code(), ErrorCode::AlreadyExists);
        assert_eq!(fs::read(&target).unwrap(), b"keep");
        assert!(err.to_string().contains("preserve and review"));
        assert_eq!(fs::read_dir(area.path()).unwrap().count(), 3);
    }

    #[test]
    fn modified_stage_catalog_is_not_published() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("source");
        let lib = Library::init(&root).unwrap();
        let snap = lib.create_backup().unwrap();
        let target = area.path().join("destination");
        let err = restore_with(&root, &snap.name, &target, |_, stage| {
            fs::write(stage.join(db::CATALOG), b"changed")?;
            Ok(())
        })
        .unwrap_err();
        assert!(err.to_string().contains("preserve and review"));
        assert!(!target.exists());
    }

    #[test]
    fn replaced_stage_leaf_never_publishes_symlink() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("source");
        let lib = Library::init(&root).unwrap();
        let snap = lib.create_backup().unwrap();
        let target = area.path().join("destination");
        let held = area.path().join("held");
        let unrelated = area.path().join("outside");
        fs::create_dir(&unrelated).unwrap();
        fs::write(unrelated.join("keep"), b"keep").unwrap();
        let err = restore_with(&root, &snap.name, &target, |_, stage| {
            fs::rename(stage, &held)?;
            symlink(&unrelated, stage)?;
            Ok(())
        })
        .unwrap_err();
        assert!(err.to_string().contains("preserve and review"));
        assert!(!target.exists());
        assert_eq!(fs::read(unrelated.join("keep")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&unrelated).unwrap().count(), 1);
        assert!(held.join(db::CATALOG).exists());
    }

    #[test]
    fn shared_parent_and_snapshot_symlink_fail_without_destination() {
        use std::os::unix::fs::PermissionsExt;
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("source");
        let lib = Library::init(&root).unwrap();
        let snap = lib.create_backup().unwrap();
        let shared = area.path().join("shared");
        fs::create_dir(&shared).unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o777)).unwrap();
        let dest = shared.join("target");
        assert_eq!(
            Library::restore_backup(&root, &snap.name, &dest)
                .unwrap_err()
                .code(),
            ErrorCode::AccessDenied
        );
        assert_eq!(fs::read_dir(&shared).unwrap().count(), 0);
        let path = root.join("backups").join(&snap.name);
        let donor = area.path().join("donor.sqlite");
        fs::rename(&path, &donor).unwrap();
        symlink(&donor, &path).unwrap();
        let bytes = fs::read(&donor).unwrap();
        let dest = area.path().join("new");
        assert!(Library::restore_backup(&root, &snap.name, &dest).is_err());
        assert!(!dest.exists());
        assert_eq!(fs::read(&donor).unwrap(), bytes);
    }

    #[test]
    fn old_schema_snapshot_migrates_in_memory_without_changing_original() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("source");
        let old = Library::init_with_migrations(&root, &[]).unwrap();
        let id = old.info().unwrap().library_id;
        let _current = Library::open(&root).unwrap();
        let snapshot = Library::list_backups(&root)
            .unwrap()
            .into_iter()
            .find(|s| s.kind == crate::BackupKind::PreMigration)
            .unwrap();
        assert_eq!(snapshot.schema_version, 1);
        let source = fs::read(root.join("backups").join(&snapshot.name)).unwrap();
        let live = fs::read(root.join(db::CATALOG)).unwrap();
        let target = area.path().join("restored");
        let report = Library::restore_backup(&root, &snapshot.name, &target).unwrap();
        assert_eq!(report.library.schema_version, db::SCHEMA_VERSION);
        assert_eq!(report.library.library_id, id);
        assert_eq!(
            Library::open_read_only(&target)
                .unwrap()
                .check()
                .unwrap()
                .schema_version,
            db::SCHEMA_VERSION
        );
        assert_eq!(
            fs::read(root.join("backups").join(&snapshot.name)).unwrap(),
            source
        );
        assert_eq!(fs::read(root.join(db::CATALOG)).unwrap(), live);
    }

    #[test]
    fn pending_snapshot_and_oversized_snapshot_do_not_create_target() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("source");
        let lib = Library::init(&root).unwrap();
        let snap = lib.create_backup().unwrap();
        let target = area.path().join("destination");
        let path = root.join("backups").join(&snap.name);
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute("INSERT INTO pending_file_operation VALUES(1,'{}')", [])
            .unwrap();
        drop(db);
        assert_eq!(
            Library::restore_backup(&root, &snap.name, &target)
                .unwrap_err()
                .code(),
            ErrorCode::FileOperationPending
        );
        assert!(!target.exists());
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(safe::MAX_CATALOG + 1)
            .unwrap();
        assert!(Library::restore_backup(&root, &snap.name, &target).is_err());
        assert!(!target.exists());
        assert_eq!(fs::read_dir(area.path()).unwrap().count(), 1);
    }
}
