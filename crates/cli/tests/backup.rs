use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn backup(op: &str, library: &Path) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .args(["backup", op])
        .arg(library)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn manual_snapshot_roundtrips_committed_catalog_and_list_filters_foreign_rows() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let other = area.path().join("unrelated");
    let lib = refshelf_core::Library::init(&root).unwrap();
    let foreign = refshelf_core::Library::init(&other).unwrap();
    assert_eq!(backup("list", &root)["backups"], serde_json::json!([]));
    let tag = lib.create_tag("Снимок").unwrap();
    let revision = lib.info().unwrap().catalog_revision;
    let first = backup("create", &root);
    let known = first["name"].as_str().unwrap();
    assert_eq!(first["catalog_revision"], revision);
    assert_eq!(first["kind"], "manual");
    assert_eq!(first["schema_version"], lib.info().unwrap().schema_version);
    let snapshot = root.join("backups").join(known);
    assert_eq!(
        first["bytes"].as_u64().unwrap(),
        fs::metadata(&snapshot).unwrap().len()
    );
    let original = fs::read(&snapshot).unwrap();

    let other_snapshot = backup("create", &other);
    let foreign_file = other
        .join("backups")
        .join(other_snapshot["name"].as_str().unwrap());
    assert_ne!(
        foreign.info().unwrap().library_id,
        lib.info().unwrap().library_id
    );
    let id = lib.info().unwrap().library_id;
    let folder = root.join("backups");
    // All these look plausible, so a safe file name or similar metadata is
    // not enough to list them: actual library ID and revision must be checked.
    fs::copy(
        &foreign_file,
        folder.join(format!("manual-{id}-0-foreign.sqlite")),
    )
    .unwrap();
    fs::copy(
        &snapshot,
        folder.join(format!("manual-{id}-999-wrongrev.sqlite")),
    )
    .unwrap();
    fs::write(
        folder.join(format!("manual-{id}-{revision}-broken.sqlite")),
        b"not SQLite",
    )
    .unwrap();
    let second = backup("create", &root);
    assert_ne!(second["name"], first["name"], "must not overwrite");
    assert_eq!(fs::read(&snapshot).unwrap(), original);
    let listing = backup("list", &root);
    let listed = listing["backups"].as_array().unwrap();
    assert_eq!(listed.len(), 2, "{listing}");
    assert!(listed.contains(&first));
    assert!(listed.contains(&second));

    // The catalog can continue to change while snapshots stay immutable and
    // contain a readable committed database, not the media tree.
    lib.rename_tag(&tag.id, "После снимка").unwrap();
    let db = rusqlite::Connection::open_with_flags(
        &snapshot,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let saved: String = db
        .query_row("SELECT name FROM tags WHERE id=?1", [&tag.id], |r| r.get(0))
        .unwrap();
    assert_eq!(saved, "Снимок");
    let check: String = db
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(check, "ok");
    assert_eq!(fs::read(&snapshot).unwrap(), original);

    drop(db);
    let reopened = refshelf_core::Library::open(&root).unwrap();
    assert_eq!(reopened.info().unwrap().catalog_revision, revision + 1);
    let with_daily = backup("list", &root);
    assert_eq!(with_daily["backups"].as_array().unwrap().len(), 3);
    assert!(
        with_daily["backups"]
            .as_array()
            .unwrap()
            .iter()
            .any(|snapshot| snapshot["kind"] == "daily")
    );

    // A live-catalog failure must not hide intact snapshots from the owner.
    fs::write(root.join("catalog.sqlite"), b"broken disposable catalog").unwrap();
    assert_eq!(backup("list", &root), with_daily);
}
