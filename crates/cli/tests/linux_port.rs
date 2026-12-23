#![cfg(target_os = "linux")]
use refshelf_core::{ImportRequest, Library, UpdateRequest};
use serde_json::Value;
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif")
}
fn cli(args: &[&std::ffi::OsStr], exit: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}
#[test]
fn cli_import_preserves_original_and_deduplicates() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    let source = area.path().join("Сова 🦉.gif");
    fs::copy(fixture(), &source).unwrap();
    let original = fs::read(&source).unwrap();
    let args = [
        "import".as_ref(),
        root.as_os_str(),
        source.as_os_str(),
        "--json".as_ref(),
    ];
    let report = cli(&args, 0);
    let id = report["added"][0]["id"].as_str().unwrap();
    let item = lib.item_info(id).unwrap();
    assert_eq!(item.media_type.as_deref(), Some("gif"));
    assert_eq!(
        fs::read(root.join(item.own_path.unwrap())).unwrap(),
        original
    );
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(cli(&args, 0)["duplicate"][0]["id"], id);
    let exported = lib.resolve_export(&[id.to_owned()], None).unwrap();
    assert_eq!(exported.files.len(), 1);
    assert!(exported.failed.is_empty());
    assert_eq!(fs::read(&exported.files[0].path).unwrap(), original);
}
#[test]
fn source_index_does_not_copy_or_mutate_and_is_case_sensitive() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    let source = area.path().join("Media");
    let other = area.path().join("media");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&other).unwrap();
    let original = source.join("file.gif");
    fs::copy(fixture(), &original).unwrap();
    let before = fs::read(&original).unwrap();
    let first = lib.add_source(&source).unwrap();
    let second = lib.add_source(&other).unwrap();
    assert_ne!(first.id, second.id);
    let report = lib.update(UpdateRequest::default()).unwrap();
    assert_eq!(report.added, 1, "{:?}", report.failures);
    assert!(report.failures.is_empty());
    let card = lib
        .search(&Default::default(), &Default::default())
        .unwrap()
        .items
        .remove(0);
    assert_eq!(fs::read(&original).unwrap(), before);
    assert_eq!(fs::read_dir(root.join("media")).unwrap().count(), 0);
    assert!(lib.item_info(&card.id).unwrap().own_path.is_none());
}
#[test]
fn truncated_and_symlink_files_are_rejected_without_catalog_changes() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    let real = area.path().join("real.gif");
    fs::copy(fixture(), &real).unwrap();
    let alias = area.path().join("alias.gif");
    symlink(&real, &alias).unwrap();
    let bad = area.path().join("bad.gif");
    let mut bytes = fs::read(&real).unwrap();
    bytes.truncate(bytes.len() / 2);
    fs::write(&bad, &bytes).unwrap();
    let r = lib.import(ImportRequest {
        sources: vec![alias.into(), bad.into()],
        ..Default::default()
    });
    assert_eq!(r.added.len(), 0);
    assert_eq!(r.failed.len(), 2);
    assert_eq!(fs::read_dir(root.join("media")).unwrap().count(), 0);
    assert_eq!(lib.info().unwrap().catalog_revision, 0);
}

#[test]
fn safe_owned_rename_and_recycle_preserve_exact_bytes_and_receipt() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    let source = area.path().join("source.gif");
    fs::copy(fixture(), &source).unwrap();
    let bytes = fs::read(&source).unwrap();
    let r = lib.import(ImportRequest {
        sources: vec![source.clone().into()],
        ..Default::default()
    });
    let id = r.added[0].id.clone();
    let old = root.join(lib.item_info(&id).unwrap().own_path.unwrap());
    let renamed = lib.rename(&id, "Новая сова").unwrap();
    let original = root.join(renamed.own_path.unwrap());
    assert!(original.ends_with("Новая сова.gif"));
    assert!(!old.exists());
    assert_eq!(fs::read(&original).unwrap(), bytes);
    let xdg = area.path().join("xdg-data");
    let output = Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .env("XDG_DATA_HOME", &xdg)
        .arg("item")
        .arg("trash")
        .arg(&root)
        .arg(&id)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let entries: Vec<_> = fs::read_dir(xdg.join("Trash/files")).unwrap().collect();
    assert_eq!(entries.len(), 1);
    let target = entries[0].as_ref().unwrap().path();
    assert_eq!(fs::read(&target).unwrap(), bytes);
    assert!(!original.exists());
    assert_eq!(fs::read(&source).unwrap(), bytes);
    let info = xdg.join("Trash/info").join(format!(
        "{}.trashinfo",
        target.file_name().unwrap().to_string_lossy()
    ));
    let text = fs::read_to_string(info).unwrap();
    assert!(text.starts_with("[Trash Info]\nPath=/"));
    assert!(text.contains("DeletionDate="));
    assert_eq!(lib.item_info(&id).unwrap().state, "archived");
}

#[test]
fn linux_owned_moves_reject_changed_bytes_before_staging() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    let source = area.path().join("source.gif");
    fs::copy(fixture(), &source).unwrap();
    let bytes = fs::read(&source).unwrap();
    let r = lib.import(ImportRequest {
        sources: vec![source.clone().into()],
        ..Default::default()
    });
    let id = r.added[0].id.clone();
    let card = lib.item_info(&id).unwrap();
    let rel = card.own_path.unwrap();
    let path = root.join(&rel);
    let moved = path.with_file_name("original-held.gif");
    fs::rename(&path, &moved).unwrap();
    let replacement = b"unrelated file must stay at the original name";
    fs::write(&path, replacement).unwrap();
    let revision = lib.info().unwrap().catalog_revision;
    assert_eq!(
        lib.rename(&id, "unsafe move").unwrap_err().code().as_str(),
        "conflict"
    );
    let xdg = area.path().join("xdg-data");
    let out = Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .env("XDG_DATA_HOME", &xdg)
        .arg("item")
        .arg("trash")
        .arg(&root)
        .arg(&id)
        .arg("--json")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["failed"][0]["code"], "conflict");
    assert!(!xdg.exists());
    assert_eq!(fs::read(&source).unwrap(), bytes);
    assert_eq!(fs::read(&moved).unwrap(), bytes);
    assert_eq!(fs::read(&path).unwrap(), replacement);
    assert_eq!(
        lib.item_info(&id).unwrap().own_path.as_deref(),
        Some(rel.as_str())
    );
    assert_eq!(lib.info().unwrap().catalog_revision, revision);
}

#[test]
fn connected_original_is_never_renamed_or_trashed_by_preview() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    let source = area.path().join("source");
    fs::create_dir(&source).unwrap();
    let file = source.join("keep.gif");
    fs::copy(fixture(), &file).unwrap();
    let before = fs::read(&file).unwrap();
    lib.add_source(&source).unwrap();
    lib.update(UpdateRequest::default()).unwrap();
    let id = lib
        .search(&Default::default(), &Default::default())
        .unwrap()
        .items
        .remove(0)
        .id;
    let err = lib.rename(&id, "do not move").unwrap_err();
    assert_eq!(err.code().as_str(), "unsupported_platform");
    let report = lib.trash(&[id], None);
    assert_eq!(report.failed[0].code, "unsupported_platform");
    assert_eq!(fs::read(&file).unwrap(), before);
}

#[test]
fn pending_linux_trash_receipt_recovers_without_deleting() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    let source = area.path().join("original.gif");
    fs::copy(fixture(), &source).unwrap();
    let bytes = fs::read(&source).unwrap();
    let report = lib.import(ImportRequest {
        sources: vec![source.into()],
        ..Default::default()
    });
    let id = report.added[0].id.clone();
    let card = lib.item_info(&id).unwrap();
    let rel = card.own_path.unwrap();
    let original = root.join(&rel);
    let m = fs::metadata(&original).unwrap();
    let xdg = area.path().join("xdg");
    for path in [
        xdg.join("Trash"),
        xdg.join("Trash/files"),
        xdg.join("Trash/info"),
    ] {
        fs::create_dir_all(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let name = "refshelf-recovery.gif";
    let target = xdg.join("Trash/files").join(name);
    let info = xdg.join("Trash/info").join(format!("{name}.trashinfo"));
    let receipt = format!(
        "[Trash Info]\nPath={}\nDeletionDate=2026-12-23T12:00:00\n",
        original.display()
    );
    fs::write(&info, &receipt).unwrap();
    fs::rename(&original, &target).unwrap();
    let intent = serde_json::json!({"LinuxTrash":{"id":id,"original":rel,"fingerprint":card.fingerprint.unwrap(),"size":m.len(),"file_id":[m.dev(),m.ino()],"name":name,"info":receipt}});
    let conn = rusqlite::Connection::open(root.join("catalog.sqlite")).unwrap();
    conn.execute(
        "INSERT INTO pending_file_operation VALUES(1,?1)",
        [intent.to_string()],
    )
    .unwrap();
    drop(conn);
    let result = Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .env("XDG_DATA_HOME", &xdg)
        .arg("update")
        .arg(&root)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    assert_eq!(lib.item_info(&id).unwrap().state, "archived");
    assert_eq!(fs::read(&target).unwrap(), bytes);
    assert!(!original.exists());
}

#[test]
fn stale_linux_trash_receipt_retains_journal_and_both_originals() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    let source = area.path().join("original.gif");
    fs::copy(fixture(), &source).unwrap();
    let bytes = fs::read(&source).unwrap();
    let report = lib.import(ImportRequest {
        sources: vec![source.clone().into()],
        ..Default::default()
    });
    let id = report.added[0].id.clone();
    let card = lib.item_info(&id).unwrap();
    let rel = card.own_path.unwrap();
    let original = root.join(&rel);
    let m = fs::metadata(&original).unwrap();
    let xdg = area.path().join("xdg");
    for path in [
        xdg.join("Trash"),
        xdg.join("Trash/files"),
        xdg.join("Trash/info"),
    ] {
        fs::create_dir_all(&path).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let name = "refshelf-cancelled.gif";
    let target = xdg.join("Trash/files").join(name);
    let info = xdg.join("Trash/info").join(format!("{name}.trashinfo"));
    let receipt = format!(
        "[Trash Info]\nPath={}\nDeletionDate=2026-12-23T12:00:00\n",
        original.display()
    );
    fs::write(&info, &receipt).unwrap();
    let intent = serde_json::json!({"LinuxTrash":{"id":id,"original":rel,"fingerprint":card.fingerprint.unwrap(),"size":m.len(),"file_id":[m.dev(),m.ino()],"name":name,"info":receipt}});
    let conn = rusqlite::Connection::open(root.join("catalog.sqlite")).unwrap();
    conn.execute(
        "INSERT INTO pending_file_operation VALUES(1,?1)",
        [intent.to_string()],
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .env("XDG_DATA_HOME", &xdg)
        .arg("update")
        .arg(&root)
        .arg("--json")
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert_eq!(fs::read(&source).unwrap(), bytes);
    assert_eq!(fs::read(&original).unwrap(), bytes);
    assert!(!target.exists());
    assert_eq!(fs::read_to_string(info).unwrap(), receipt);
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM pending_file_operation", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn import_parent_swap_never_writes_to_redirected_directory() {
    use refshelf_core::{ImportPhase, VideoValidation};
    for phase in [ImportPhase::Copying, ImportPhase::Saving] {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("library");
        let lib = Library::init(&root).unwrap();
        let outside = area.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep"), b"unrelated").unwrap();
        let source = area.path().join("source.gif");
        fs::copy(fixture(), &source).unwrap();
        let parent = if matches!(phase, ImportPhase::Copying) {
            "staging"
        } else {
            "media"
        };
        let observed = root.join(parent);
        let held = root.join(format!("{parent}-held"));
        let mut swapped = false;
        let result = lib.import_with_progress(
            ImportRequest {
                sources: vec![source.clone().into()],
                ..Default::default()
            },
            VideoValidation::Quick,
            |progress| {
                if !swapped
                    && std::mem::discriminant(&progress.phase) == std::mem::discriminant(&phase)
                {
                    fs::rename(&observed, &held).unwrap();
                    symlink(&outside, &observed).unwrap();
                    swapped = true;
                }
            },
        );
        assert!(swapped);
        assert!(result.added.is_empty(), "{:?}", result.failed);
        assert_eq!(result.failed.len(), 1);
        assert_eq!(fs::read(outside.join("keep")).unwrap(), b"unrelated");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        assert_eq!(fs::read(&source).unwrap(), fs::read(fixture()).unwrap());
        assert_eq!(lib.info().unwrap().catalog_revision, 0);
    }
}

#[test]
fn linux_snapshot_restore_creates_a_fresh_checked_library() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    let snapshot = lib.create_backup().unwrap();
    let manifest = fs::read(root.join("library.json")).unwrap();
    let dest = area.path().join("dest");
    let report = cli(
        &[
            "backup".as_ref(),
            "restore".as_ref(),
            root.as_os_str(),
            snapshot.name.as_ref(),
            dest.as_os_str(),
            "--json".as_ref(),
        ],
        0,
    );
    assert_eq!(
        report["library"]["library_id"],
        lib.info().unwrap().library_id
    );
    assert!(dest.exists());
    assert_eq!(
        Library::open_read_only(&dest)
            .unwrap()
            .check()
            .unwrap()
            .library_id,
        report["library"]["library_id"].as_str().unwrap()
    );
    assert_eq!(fs::read(root.join("library.json")).unwrap(), manifest);
}

#[test]
fn linux_backup_list_reports_paused_automatic_daily_slots() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    let id = lib.info().unwrap().library_id;
    for i in 1..=10 {
        fs::write(
            root.join("backups")
                .join(format!("daily-{id}-{i}-{i}.sqlite")),
            b"unrelated invalid snapshot bytes",
        )
        .unwrap();
    }
    let list = cli(
        &[
            "backup".as_ref(),
            "list".as_ref(),
            root.as_os_str(),
            "--json".as_ref(),
        ],
        0,
    );
    assert_eq!(list["automatic_daily"]["limit"], 10);
    assert_eq!(list["automatic_daily"]["retained"], 10);
    assert_eq!(list["automatic_daily"]["paused"], true);
    assert_eq!(list["backups"].as_array().unwrap().len(), 0);
    assert_eq!(fs::read_dir(root.join("backups")).unwrap().count(), 10);
}
