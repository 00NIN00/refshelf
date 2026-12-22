use super::*;
use crate::{db, identity};
use rusqlite::{Connection, params};
use std::fs;

fn snapshot(lib: &Library) -> (String, std::path::PathBuf) {
    let name = lib.create_backup().unwrap().name;
    let path = lib.root.join("backups").join(&name);
    (name, path)
}
fn owned(lib: &Library, db: &Connection, id: &str, bytes: &[u8]) -> std::path::PathBuf {
    let relative = format!("media/{id}/sample.gif");
    let path = lib.root.join(&relative);
    fs::create_dir(path.parent().unwrap()).unwrap();
    fs::write(&path, bytes).unwrap();
    let (fp, size) = identity::stream(&mut identity::open(&path).unwrap(), std::io::sink(), || {
        Ok(())
    })
    .unwrap();
    db.execute("INSERT INTO cards(id,name,state,own_path,byte_size,fingerprint,note,favorite) VALUES(?1,'sample.gif','available',?2,?3,?4,'preserve me',1)",params![id,relative,i64::try_from(size).unwrap(),fp]).unwrap();
    path
}
#[test]
fn restores_metadata_from_closed_snapshot_without_using_corrupt_live_catalog() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::init(&tmp.path().join("source")).unwrap();
    let conn = db::write(&lib.root, &lib.id).unwrap();
    owned(&lib, &conn, "good", b"identical");
    let changed = owned(&lib, &conn, "changed", b"old");
    let removed = owned(&lib, &conn, "removed", b"gone");
    conn.execute(
        "INSERT INTO sources(id,path,availability) VALUES('s',?1,'online')",
        [tmp.path().join("external").to_str().unwrap()],
    )
    .unwrap();
    conn.execute("INSERT INTO cards(id,name,state,external_path,note) VALUES('ext','x.gif','available',?1,'external note')",[tmp.path().join("external/x.gif").to_str().unwrap()]).unwrap();
    conn.execute("INSERT INTO source_files(source_id,path,card_id,availability) SELECT 's',external_path,'ext','available' FROM cards WHERE id='ext'",[]).unwrap();
    conn.execute("INSERT INTO tags VALUES('t','kept','kept')", [])
        .unwrap();
    conn.execute("INSERT INTO card_tags VALUES('changed','t')", [])
        .unwrap();
    drop(conn);
    let (name, snap) = snapshot(&lib);
    let snapshot_bytes = fs::read(&snap).unwrap();
    let source_manifest = fs::read(lib.root.join("library.json")).unwrap();
    fs::write(&changed, b"new").unwrap();
    fs::remove_file(removed).unwrap();
    fs::write(lib.root.join(db::CATALOG), b"broken live catalog").unwrap();
    let dest = tmp.path().join("restored");
    let report = Library::restore_backup(&lib.root, &name, &dest).unwrap();
    assert_eq!(report.copied_owned, 1);
    assert_eq!(report.issues.len(), 2);
    assert_eq!(report.disconnected_sources, 1);
    assert_eq!(report.external_unavailable, 1);
    assert_eq!(report.library.library_id, lib.id);
    assert_eq!(
        fs::read(dest.join("media/good/sample.gif")).unwrap(),
        b"identical"
    );
    assert!(!dest.join("media/changed/sample.gif").exists());
    assert!(!dest.join("media/removed/sample.gif").exists());
    let c = db::read(&dest).unwrap();
    assert_eq!(c.query_row("SELECT state_reason FROM cards WHERE id='changed' AND state='missing' AND note='preserve me' AND favorite=1",[],|row|row.get::<_,String>(0)).unwrap(),"owned_bytes_changed");
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM card_tags WHERE card_id='changed' AND tag_id='t'",
            [],
            |row| row.get::<_, u32>(0)
        )
        .unwrap(),
        1
    );
    assert_eq!(c.query_row("SELECT count(*) FROM cards WHERE id='ext' AND state='source_unavailable' AND note='external note'",[],|row|row.get::<_,u32>(0)).unwrap(),1);
    assert_eq!(
        c.query_row(
            "SELECT count(*) FROM sources WHERE id='s' AND enabled=0 AND availability='unverified'",
            [],
            |row| row.get::<_, u32>(0)
        )
        .unwrap(),
        1
    );
    assert_eq!(fs::read(&snap).unwrap(), snapshot_bytes);
    assert_eq!(
        fs::read(lib.root.join("library.json")).unwrap(),
        source_manifest
    );
    assert_eq!(
        fs::read(lib.root.join(db::CATALOG)).unwrap(),
        b"broken live catalog"
    );
    assert_eq!(fs::read(changed).unwrap(), b"new");
}
#[test]
fn rejects_foreign_and_corrupt_snapshots_and_preserves_existing_destination() {
    let tmp = tempfile::tempdir().unwrap();
    let a = Library::init(&tmp.path().join("a")).unwrap();
    let b = Library::init(&tmp.path().join("b")).unwrap();
    let (name, snap) = snapshot(&a);
    let destination = tmp.path().join("destination");
    fs::copy(b.root.join(db::CATALOG), &snap).unwrap();
    assert!(Library::restore_backup(&a.root, &name, &destination).is_err());
    assert!(!destination.exists());
    fs::write(&snap, b"bad snapshot").unwrap();
    assert!(Library::restore_backup(&a.root, &name, &destination).is_err());
    assert!(!destination.exists());
    fs::copy(a.root.join(db::CATALOG), &snap).unwrap();
    assert!(Library::restore_backup(&a.root, &name, &a.root.join("nested")).is_err());
    fs::create_dir(&destination).unwrap();
    fs::write(destination.join("keep.txt"), b"keep").unwrap();
    assert_eq!(
        Library::restore_backup(&a.root, &name, &destination)
            .unwrap_err()
            .code(),
        ErrorCode::AlreadyExists
    );
    assert_eq!(fs::read(destination.join("keep.txt")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(destination).unwrap().count(), 1);
}
