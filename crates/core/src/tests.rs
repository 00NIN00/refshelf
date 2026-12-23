use std::{
    fs,
    io::{Seek, SeekFrom, Write},
    path::Path,
};

use rusqlite::Connection;
use serde_json::json;

use crate::{ErrorCode, Library, db};

fn catalog(root: &Path) -> Connection {
    Connection::open(root.join("catalog.sqlite")).unwrap()
}

fn revision(connection: &Connection) -> i64 {
    connection
        .query_row("SELECT revision FROM library", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn init_is_portable() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("Библиотека 🗂");
    let id = Library::init(&root).unwrap().info().unwrap().library_id;
    fs::write(root.join("media/референс.png"), b"small media fixture").unwrap();
    let connection = catalog(&root);
    connection
        .execute(
            "INSERT INTO cards(id, name, state, own_path) VALUES ('card', 'Референс', 'available', ?1)",
            ["media/референс.png"],
        )
        .unwrap();
    drop(connection);
    let moved = area.path().join("Перенесённая папка");
    fs::rename(&root, &moved).unwrap();

    let library = Library::open(&moved).unwrap();
    assert_eq!(library.info().unwrap().library_id, id);
    library.check().unwrap();
    let path: String = catalog(&moved)
        .query_row("SELECT own_path FROM cards WHERE id = 'card'", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(path, "media/референс.png");
    assert_eq!(fs::read(moved.join(path)).unwrap(), b"small media fixture");
}

#[test]
fn open_newer_schema_is_read_only_error() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    Library::init(root).unwrap();
    catalog(root)
        .execute_batch("PRAGMA user_version=999")
        .unwrap();
    let manifest = fs::read(root.join("library.json")).unwrap();
    let database = fs::read(root.join("catalog.sqlite")).unwrap();

    assert_eq!(
        Library::open(root).unwrap_err().code(),
        ErrorCode::NewerSchema
    );
    assert_eq!(fs::read(root.join("library.json")).unwrap(), manifest);
    assert_eq!(fs::read(root.join("catalog.sqlite")).unwrap(), database);
    assert_eq!(fs::read_dir(root.join("backups")).unwrap().count(), 0);
    for suffix in ["-wal", "-shm", "-journal"] {
        assert!(!root.join(format!("catalog.sqlite{suffix}")).exists());
    }
}

#[test]
fn failed_migration_keeps_backup() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path();
    let id = Library::init_with_migrations(root, &[])
        .unwrap()
        .info()
        .unwrap()
        .library_id;
    let connection = catalog(root);
    connection
        .execute_batch("UPDATE library SET revision = 7")
        .unwrap();
    drop(connection);
    let metadata = fs::read(root.join("library.json")).unwrap();
    let error = db::prepare(
        root,
        &id,
        &["CREATE TABLE migrated(test); UPDATE library SET revision=99; invalid SQL;"],
        20,
    )
    .unwrap_err();
    assert_eq!(error.code(), ErrorCode::MigrationFailed);
    assert_eq!(fs::read(root.join("library.json")).unwrap(), metadata);

    let live = catalog(root);
    let table_count: i64 = live
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name = 'migrated'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(table_count, 0);
    assert_eq!(revision(&live), 7);
    assert_eq!(db::version(&live).unwrap(), 1);
    let snapshots: Vec<_> = fs::read_dir(root.join("backups"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(snapshots.len(), 1);
    assert!(
        snapshots[0]
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("pre-migration-")
    );
    let backup =
        Connection::open_with_flags(&snapshots[0], rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    db::check(&backup).unwrap();
    assert_eq!(revision(&backup), 7);
    assert_eq!(db::version(&backup).unwrap(), 1);
    let backed_up_id: String = backup
        .query_row("SELECT id FROM library", [], |row| row.get(0))
        .unwrap();
    assert_eq!(backed_up_id, id);
}

#[test]
fn daily_snapshots_require_changes_and_keep_ten() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path();
    let id = Library::init_with_migrations(root, &[])
        .unwrap()
        .info()
        .unwrap()
        .library_id;
    let store = root.join("backups");
    let daily = || {
        let mut files: Vec<_> = fs::read_dir(&store)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("daily-")
            })
            .collect();
        files.sort();
        files
    };
    fs::write(store.join("unrelated.txt"), "keep").unwrap();
    assert!(db::prepare(root, &id, &["invalid SQL"], 20).is_err());
    let pre_migration = fs::read_dir(&store)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("pre-migration-")
        })
        .unwrap();
    let connection = catalog(root);
    db::prepare(root, &id, &[], 20).unwrap();
    assert!(daily().is_empty());
    connection
        .execute_batch("UPDATE library SET revision=1")
        .unwrap();
    db::prepare(root, &id, &[], 20).unwrap();
    db::prepare(root, &id, &[], 21).unwrap();
    assert_eq!(daily().len(), 1);
    connection
        .execute_batch("UPDATE library SET revision=2")
        .unwrap();
    db::prepare(root, &id, &[], 20).unwrap();
    assert_eq!(daily().len(), 1);
    assert_eq!(revision(&Connection::open(&daily()[0]).unwrap()), 1);
    for day in 21..=32 {
        connection
            .execute("UPDATE library SET revision=?1", [day as i64])
            .unwrap();
        db::prepare(root, &id, &[], day).unwrap();
    }
    let daily = daily();
    assert_eq!(daily.len(), 10);
    #[cfg(not(target_os = "linux"))]
    for (path, expected) in daily.iter().zip(23..=32) {
        let copy = Connection::open(path).unwrap();
        db::check(&copy).unwrap();
        assert_eq!(revision(&copy), expected);
    }
    #[cfg(target_os = "linux")]
    {
        for path in &daily {
            db::check(&Connection::open(path).unwrap()).unwrap();
        }
        assert!(store.join(format!("daily-{id}-20-1.sqlite")).exists());
        assert!(!store.join(format!("daily-{id}-32-32.sqlite")).exists());
    }
    assert_eq!(
        fs::read_to_string(store.join("unrelated.txt")).unwrap(),
        "keep"
    );
    assert_eq!(
        db::version(&Connection::open(pre_migration).unwrap()).unwrap(),
        1
    );
    let unrelated = store.join(format!("daily-{id}-1-1.sqlite"));
    fs::write(&unrelated, b"unrelated data").unwrap();
    connection
        .execute_batch("UPDATE library SET revision=33")
        .unwrap();
    db::prepare(root, &id, &[], 33).unwrap();
    assert_eq!(fs::read(unrelated).unwrap(), b"unrelated data");
    #[cfg(not(target_os = "linux"))]
    {
        assert!(!store.join(format!("daily-{id}-23-23.sqlite")).exists());
        assert!(store.join(format!("daily-{id}-33-33.sqlite")).exists());
    }
    #[cfg(target_os = "linux")]
    {
        assert!(store.join(format!("daily-{id}-23-23.sqlite")).exists());
        assert!(!store.join(format!("daily-{id}-33-33.sqlite")).exists());
    }
    assert_eq!(fs::read_dir(store).unwrap().count(), 13);
}

#[test]
fn refuses_nonempty_folder_including_unrelated_catalog() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path();
    let unrelated = root.join("catalog.sqlite");
    fs::write(&unrelated, b"private existing file").unwrap();
    assert_eq!(
        Library::init(root).unwrap_err().code(),
        ErrorCode::AlreadyExists
    );
    assert_eq!(fs::read(unrelated).unwrap(), b"private existing file");
    assert!(!root.join("library.json").exists());
    assert_eq!(Library::open(root).unwrap_err().code(), ErrorCode::NotFound);
}

#[test]
fn rejects_owned_paths_outside_media() {
    let area = tempfile::tempdir().unwrap();
    Library::init(area.path()).unwrap();
    let connection = catalog(area.path());
    for path in [
        "../bad.png",
        "media/../bad.png",
        "media/a//b",
        "media/./a",
        "C:/bad",
        "media/a:b",
        "media/a\\b",
        "media/",
        "media/a/",
    ] {
        assert!(connection.execute(
            "INSERT INTO cards(id, name, state, own_path) VALUES ('bad', 'bad', 'available', ?1)",
            [path],
        ).is_err(), "{path}");
    }
}

#[test]
fn info_has_default_settings_and_zero_revision() {
    let area = tempfile::tempdir().unwrap();
    let info = Library::init(area.path()).unwrap().info().unwrap();
    assert_eq!(info.settings, json!({}));
    assert_eq!(info.catalog_revision, 0);
}

#[test]
fn successful_migration_retains_pre_migration_snapshot() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path();
    let id = Library::init_with_migrations(root, &[])
        .unwrap()
        .info()
        .unwrap()
        .library_id;
    catalog(root).execute_batch("INSERT INTO cards(id, name, state, note, favorite) VALUES ('old', 'Original', 'archived', 'keep', 1)").unwrap();
    let migrated = Library::open(root).unwrap().info().unwrap();
    assert_eq!(migrated.library_id, id);

    let live = catalog(root);
    assert_eq!(db::version(&live).unwrap(), db::SCHEMA_VERSION);
    let fields = |connection: &Connection| {
        connection
            .query_row(
                "SELECT note, favorite FROM cards WHERE id='old'",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )
            .unwrap()
    };
    assert_eq!(fields(&live), ("keep".into(), 1));
    live.prepare("SELECT external_path FROM cards").unwrap();
    db::check(&live).unwrap();

    let path = fs::read_dir(root.join("backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let copy = Connection::open(path).unwrap();
    assert_eq!(db::version(&copy).unwrap(), 1);
    assert!(copy.prepare("SELECT external_path FROM cards").is_err());
    assert_eq!(fields(&copy), fields(&live));
    db::check(&copy).unwrap();
}

#[test]
fn concurrent_opens_publish_one_daily_snapshot() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path();
    Library::init(root).unwrap();
    catalog(root)
        .execute_batch("UPDATE library SET revision=1")
        .unwrap();
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let open = || {
            start.wait();
            Library::open(root).unwrap();
        };
        let first = scope.spawn(open);
        open();
        first.join().unwrap();
    });
    assert_eq!(fs::read_dir(root.join("backups")).unwrap().count(), 1);
}

#[test]
fn invalid_latest_snapshot_does_not_block_replacement_on_a_later_day() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path();
    let id = Library::init(root).unwrap().info().unwrap().library_id;
    let today = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        / 86_400;
    let connection = catalog(root);
    connection
        .execute_batch("UPDATE library SET revision=1")
        .unwrap();
    db::prepare(root, &id, db::MIGRATIONS, today - 2).unwrap();
    connection
        .execute_batch("UPDATE library SET revision=2")
        .unwrap();
    db::prepare(root, &id, db::MIGRATIONS, today - 1).unwrap();
    drop(connection);

    let backups = root.join("backups");
    let old_name = format!("daily-{id}-{}-2.sqlite", today - 1);
    let broken_path = backups.join(&old_name);
    let copy = Connection::open(&broken_path).unwrap();
    let page_size: u64 = copy
        .pragma_query_value(None, "page_size", |row| row.get::<_, u32>(0))
        .unwrap()
        .into();
    let cards_page: u64 = copy
        .query_row(
            "SELECT rootpage FROM sqlite_schema WHERE name = 'cards'",
            [],
            |row| row.get::<_, u32>(0),
        )
        .unwrap()
        .into();
    assert!(cards_page > 1);
    drop(copy);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .open(&broken_path)
        .unwrap();
    file.seek(SeekFrom::Start((cards_page - 1) * page_size))
        .unwrap();
    // Invalidate the B-tree page type without touching the manifest, identity or revision.
    file.write_all(&[0xff]).unwrap();
    drop(file);
    let broken =
        Connection::open_with_flags(&broken_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    assert_eq!(revision(&broken), 2);
    assert!(db::check(&broken).is_err());
    drop(broken);
    let broken_bytes = fs::read(&broken_path).unwrap();

    let collision = db::prepare(root, &id, db::MIGRATIONS, today - 1).unwrap_err();
    assert_eq!(collision.code().as_str(), "backup_failed");
    assert!(collision.to_string().contains(&old_name));
    assert_eq!(fs::read(&broken_path).unwrap(), broken_bytes);

    Library::open(root).unwrap();
    let replacement = fs::read_dir(&backups)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| {
            path != &broken_path
                && path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .ends_with("-2.sqlite")
        })
        .unwrap();
    let copy = Connection::open(replacement).unwrap();
    db::check(&copy).unwrap();
    assert_eq!(revision(&copy), 2);
    assert_eq!(fs::read(&broken_path).unwrap(), broken_bytes);
}
