use std::{
    env, fs,
    path::Path,
    process::{Command, Output},
};

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

fn cli(command: &str, path: &Path) -> Output {
    library_command(command, [path])
}

fn library_command<'a>(command: &str, paths: impl IntoIterator<Item = &'a Path>) -> Output {
    Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .args(["library", command])
        .args(paths)
        .arg("--json")
        .output()
        .unwrap()
}

fn result(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    serde_json::from_slice(&output.stdout).unwrap()
}

fn error(output: Output, exit: i32, code: &str) {
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    let json: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(json["error"]["code"], code);
    assert!(json["error"]["message"].is_string());
}

#[test]
fn library_commands_return_clean_json() {
    let area = tempfile::tempdir().unwrap();
    let path = area.path().join("Тестовая библиотека");
    let init = result(cli("init", &path));
    let info = result(cli("info", &path));
    let check = result(cli("check", &path));
    assert_eq!(init, info);
    assert_eq!(init["api_version"], 1);
    assert_eq!(init["schema_version"], 3);
    assert_eq!(init["format_version"], 1);
    assert_eq!(init["library_id"].as_str().unwrap().len(), 32);
    assert_eq!(check["library_id"], init["library_id"]);
    assert_eq!(check["integrity"], "ok");
    error(cli("init", &path), 3, "already_exists");
}

#[test]
fn library_errors_use_exit_code_and_stderr() {
    let area = tempfile::tempdir().unwrap();
    let path = area.path().join("missing");
    error(cli("info", &path), 3, "library_not_found");
    error(cli("unknown", &path), 2, "usage");
    result(cli("init", &path));
    std::fs::write(path.join("catalog.sqlite"), "broken").unwrap();
    error(cli("check", &path), 5, "invalid_catalog");
}

#[test]
fn cli_info_and_check_leave_library_unchanged() {
    let area = tempfile::tempdir().unwrap();
    let path = area.path();
    result(cli("init", path));
    let database = path.join("catalog.sqlite");
    let manifest = path.join("library.json");
    let backups = path.join("backups");
    let note = backups.join("keep.txt");
    fs::write(&note, b"preserve me").unwrap();
    Connection::open(&database)
        .unwrap()
        .execute_batch("UPDATE library SET revision=1")
        .unwrap();
    let database_bytes = fs::read(&database).unwrap();
    let manifest_bytes = fs::read(&manifest).unwrap();
    let database_time = fs::metadata(&database).unwrap().modified().unwrap();
    let manifest_time = fs::metadata(&manifest).unwrap().modified().unwrap();
    let backups_time = fs::metadata(&backups).unwrap().modified().unwrap();

    for command in ["info", "check"] {
        assert_eq!(result(cli(command, path))["catalog_revision"], 1);
        assert_eq!(fs::read(&database).unwrap(), database_bytes);
        assert_eq!(fs::read(&manifest).unwrap(), manifest_bytes);
        assert_eq!(
            fs::metadata(&database).unwrap().modified().unwrap(),
            database_time
        );
        assert_eq!(
            fs::metadata(&manifest).unwrap().modified().unwrap(),
            manifest_time
        );
        assert_eq!(
            fs::metadata(&backups).unwrap().modified().unwrap(),
            backups_time
        );
        assert_eq!(fs::read(&note).unwrap(), b"preserve me");
        assert_eq!(fs::read_dir(&backups).unwrap().count(), 1);
        assert_eq!(fs::read_dir(path).unwrap().count(), 6);
    }
}

#[test]
#[ignore = "spawned by the hot journal regression"]
fn crash_writer_fixture() {
    let database = env::var_os("REFSHELF_TEST_CRASH_DATABASE").unwrap();
    let connection =
        Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    connection
        .execute_batch("PRAGMA synchronous=FULL; BEGIN IMMEDIATE; UPDATE library SET revision=41;")
        .unwrap();
    connection.cache_flush().unwrap();
    connection
        .execute_batch("UPDATE cards SET note='uncommitted';")
        .unwrap();
    connection.cache_flush().unwrap();
    std::process::exit(42);
}

#[test]
fn cli_reports_recovery_required_and_preserves_a_real_hot_journal() {
    let area = tempfile::tempdir().unwrap();
    let original = area.path().join("original");
    result(cli("init", &original));
    let database = original.join("catalog.sqlite");
    let journal = original.join("catalog.sqlite-journal");
    let committed = fs::read(&database).unwrap();
    crash_writer(&database);
    let uncommitted = fs::read(&database).unwrap();
    let hot = fs::read(&journal).unwrap();
    assert_ne!(uncommitted, committed);
    assert!(hot.len() > 512);

    for command in ["info", "check"] {
        error(cli(command, &original), 9, "recovery_required");
        assert_eq!(fs::read(&database).unwrap(), uncommitted);
        assert_eq!(fs::read(&journal).unwrap(), hot);
    }
    assert_eq!(
        refshelf_core::Library::open(&original)
            .unwrap_err()
            .code()
            .as_str(),
        "recovery_required"
    );
}

fn crash_writer(database: &Path) {
    let child = Command::new(env::current_exe().unwrap())
        .args(["--exact", "crash_writer_fixture", "--ignored"])
        .env("REFSHELF_TEST_CRASH_DATABASE", database)
        .output()
        .unwrap();
    assert_eq!(child.status.code(), Some(42), "{child:?}");
}

#[cfg(windows)]
fn recover(source: &Path, destination: &Path) -> Output {
    library_command("recover", [source, destination])
}

#[cfg(windows)]
#[test]
fn cli_recovers_committed_catalog_and_media_in_a_new_folder() {
    let area = tempfile::tempdir().unwrap();
    let original = area.path().join("Оригинал");
    let id = result(cli("init", &original))["library_id"].clone();
    let database = original.join("catalog.sqlite");
    let relative_path = "media/подборка/свой.png";
    fs::create_dir(original.join("media/подборка")).unwrap();
    fs::write(original.join(relative_path), b"owned media").unwrap();
    fs::write(original.join("backups/keep.txt"), b"keep existing backups").unwrap();
    let connection = Connection::open(&database).unwrap();
    connection
        .execute_batch("UPDATE library SET revision=7;")
        .unwrap();
    connection.execute(
        "INSERT INTO cards(id, name, note, favorite, state, own_path) VALUES ('card', 'name', 'note', 1, 'available', ?1)",
        [relative_path],
    ).unwrap();
    drop(connection);
    let lib = refshelf_core::Library::open(&original).unwrap();
    let tag = lib.create_tag("Recovery tag").unwrap();
    let collection = lib.create_collection("Recovery collection").unwrap();
    lib.update_assignments(
        &["card".into()],
        &refshelf_core::AssignmentPatch {
            add_tags: vec![tag.id.clone()],
            add_collections: vec![collection.id.clone()],
            ..Default::default()
        },
    )
    .unwrap();
    let smart = lib
        .create_smart_collection(
            "Recovery smart",
            &refshelf_core::QuerySpec {
                include: vec![tag.id.clone()],
                collection: Some(collection.id.clone()),
                ..Default::default()
            },
        )
        .unwrap();
    let revision = lib.info().unwrap().catalog_revision;
    let committed = fs::read(&database).unwrap();
    crash_writer(&database);
    uppercase_entry(&original, "catalog.sqlite-journal");
    let tracked = [
        "catalog.sqlite",
        "catalog.sqlite-journal",
        "library.json",
        relative_path,
        "backups/keep.txt",
    ];
    let before = tracked.map(|name| fs::read(original.join(name)).unwrap());
    assert_ne!(before[0], committed);

    let recovered = area.path().join("Восстановленная");
    let info = result(recover(&original, &recovered));
    assert_eq!(info["recovery"], "rolled_back");
    assert_eq!(info["integrity"], "ok");
    assert_eq!(info["library_id"], id);
    assert_eq!(info["catalog_revision"], revision);
    let restored = refshelf_core::Library::open_read_only(&recovered).unwrap();
    assert_eq!(restored.item_info("card").unwrap().tags, vec![tag.id]);
    assert_eq!(
        restored.item_info("card").unwrap().collections,
        vec![collection.id]
    );
    assert_eq!(restored.smart_collections().unwrap()[0].query, smart.query);
    assert_eq!(
        restored
            .search_smart_collection(&smart.id, &refshelf_core::Page::default())
            .unwrap()
            .total,
        1
    );
    assert_eq!(result(cli("check", &recovered))["library_id"], id);
    assert_eq!(
        fs::read(recovered.join("catalog.sqlite")).unwrap(),
        committed
    );
    assert!(!recovered.join("catalog.sqlite-journal").exists());
    let card: (String, String, i64, String) = Connection::open(recovered.join("catalog.sqlite"))
        .unwrap()
        .query_row(
            "SELECT id, note, favorite, own_path FROM cards",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(
        card,
        ("card".into(), "note".into(), 1, relative_path.into())
    );
    assert_eq!(fs::read(recovered.join(card.3)).unwrap(), before[3]);
    assert_eq!(
        fs::read(recovered.join("backups/keep.txt")).unwrap(),
        before[4]
    );
    assert_eq!(fs::read(recovered.join("library.json")).unwrap(), before[2]);
    assert_eq!(
        tracked.map(|name| fs::read(original.join(name)).unwrap()),
        before
    );
    error(cli("check", &original), 9, "recovery_required");
}

#[cfg(windows)]
#[test]
fn recovery_rejects_clean_invalid_or_incompatible_catalogs() {
    let area = tempfile::tempdir().unwrap();
    let destination = area.path().join("new");
    for (name, sql, exit, code) in [
        ("clean", "", 9, "no_recovery_needed"),
        ("newer", "PRAGMA user_version=999;", 4, "newer_schema"),
        ("foreign", "PRAGMA application_id=1;", 5, "invalid_catalog"),
        (
            "wrong-id",
            "UPDATE library SET id='00000000000000000000000000000000';",
            5,
            "invalid_catalog",
        ),
        ("damaged-journal", "", 5, "invalid_catalog"),
        ("damaged-db", "", 5, "invalid_catalog"),
    ] {
        let source = area.path().join(name);
        result(cli("init", &source));
        let database = source.join("catalog.sqlite");
        let journal = source.join("catalog.sqlite-journal");
        Connection::open(&database)
            .unwrap()
            .execute_batch(sql)
            .unwrap();
        if matches!(name, "newer" | "foreign" | "wrong-id" | "damaged-journal") {
            crash_writer(&database);
        }
        if name == "damaged-journal" {
            let mut bytes = fs::read(&journal).unwrap();
            let sector = u32::from_be_bytes(bytes[20..24].try_into().unwrap()) as usize;
            let page = u32::from_be_bytes(bytes[24..28].try_into().unwrap()) as usize;
            bytes[sector + 4 + page] ^= 1;
            fs::write(&journal, bytes).unwrap();
        } else if name == "damaged-db" {
            fs::write(&database, b"broken catalog").unwrap();
        }
        let before = fs::read(&database).unwrap();
        let hot = fs::read(&journal).ok();
        error(recover(&source, &destination), exit, code);
        assert!(!destination.exists());
        assert_eq!(fs::read(database).unwrap(), before);
        assert_eq!(fs::read(journal).ok(), hot);
    }
    assert_eq!(fs::read_dir(area.path()).unwrap().count(), 6);
}

#[cfg(windows)]
#[test]
fn recovery_refuses_busy_source_aliases_and_partial_copy() {
    let area = tempfile::tempdir().unwrap();
    let source = area.path().join("source");
    result(cli("init", &source));
    let database = source.join("catalog.sqlite");
    let destination = area.path().join("new");
    let writer = Connection::open(&database).unwrap();
    writer
        .execute_batch("BEGIN IMMEDIATE; UPDATE library SET revision=2;")
        .unwrap();
    error(recover(&source, &destination), 6, "busy");
    assert!(!destination.exists());
    drop(writer);
    crash_writer(&database);
    let hot = fs::read(source.join("catalog.sqlite-journal")).unwrap();
    let unchanged = fs::read(&database).unwrap();

    error(recover(&source, &source), 3, "already_exists");
    error(
        recover(&source, &source.join("media/new")),
        3,
        "invalid_destination",
    );
    fs::create_dir(&destination).unwrap();
    fs::write(destination.join("keep.txt"), b"keep").unwrap();
    error(recover(&source, &destination), 3, "already_exists");
    assert_eq!(fs::read(destination.join("keep.txt")).unwrap(), b"keep");

    let new = area.path().join("retry");
    let media = source.join("media/in-use.png");
    let media_writer = fs::File::create(&media).unwrap();
    error(recover(&source, &new), 6, "busy");
    assert!(!new.exists());
    drop(media_writer);

    fs::create_dir(area.path().join("outside")).unwrap();
    let junction = |link: &str, target: &str| {
        let result = Command::new("cmd.exe")
            .args(["/D", "/C", "mklink", "/J", link, target])
            .current_dir(area.path())
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
    };
    junction("alias", "source");
    error(
        recover(&source, &area.path().join("alias/new")),
        3,
        "invalid_destination",
    );
    junction(r"source\media\external", "outside");
    let refused = recover(&source, &new);
    assert!(!refused.status.success());
    assert!(refused.stdout.is_empty());
    assert!(!new.exists());
    fs::remove_dir(source.join("media/external")).unwrap();
    fs::remove_dir(area.path().join("alias")).unwrap();

    assert_eq!(fs::read(&database).unwrap(), unchanged);
    assert_eq!(
        fs::read(source.join("catalog.sqlite-journal")).unwrap(),
        hot
    );
    assert_eq!(fs::read_dir(area.path()).unwrap().count(), 3);
    result(recover(&source, &new));
}

#[cfg(windows)]
fn uppercase_entry(folder: &Path, name: &str) {
    let intermediate = folder.join("case-change.fixture");
    fs::rename(folder.join(name), &intermediate).unwrap();
    fs::rename(&intermediate, folder.join(name.to_ascii_uppercase())).unwrap();
}

#[cfg(windows)]
#[test]
fn recovery_skips_uppercase_control_files_only_at_the_root() {
    let area = tempfile::tempdir().unwrap();
    let source = area.path().join("source");
    let id = result(cli("init", &source))["library_id"].clone();
    crash_writer(&source.join("catalog.sqlite"));
    let names = ["catalog.sqlite", "catalog.sqlite-journal", "library.json"];
    let before = names.map(|name| fs::read(source.join(name)).unwrap());
    for name in names {
        uppercase_entry(&source, name);
        fs::write(source.join("media").join(name.to_ascii_uppercase()), name).unwrap();
    }

    let destination = area.path().join("recovered");
    let mut recovered = result(recover(&source, &destination));
    assert_eq!(
        recovered
            .as_object_mut()
            .unwrap()
            .remove("recovery")
            .unwrap(),
        "rolled_back"
    );
    assert_eq!(result(cli("check", &destination)), recovered);
    assert_eq!(recovered["library_id"], id);
    assert!(!destination.join("CATALOG.SQLITE-JOURNAL").exists());
    for (name, contents) in names.into_iter().zip(before) {
        let uppercase = name.to_ascii_uppercase();
        assert_eq!(fs::read(source.join(&uppercase)).unwrap(), contents);
        assert_eq!(
            fs::read(destination.join("media").join(uppercase)).unwrap(),
            name.as_bytes()
        );
    }
}

#[cfg(windows)]
#[test]
fn recovery_rejects_unusable_destination_names() {
    let area = tempfile::tempdir().unwrap();
    let source = area.path().join("source");
    result(cli("init", &source));
    crash_writer(&source.join("catalog.sqlite"));
    let existing = area.path().join("existing");
    fs::create_dir(&existing).unwrap();
    fs::write(existing.join("keep.txt"), b"keep").unwrap();

    for name in ["existing.", "existing ", "NUL.txt", "COM¹", "new:stream"] {
        error(
            recover(&source, &area.path().join(name)),
            3,
            "invalid_destination",
        );
    }
    assert_eq!(fs::read(existing.join("keep.txt")).unwrap(), b"keep");
    assert_eq!(fs::read_dir(area.path()).unwrap().count(), 2);
    error(cli("check", &source), 9, "recovery_required");
}

#[cfg(windows)]
#[test]
fn import_publishes_original_and_skips_duplicate() {
    let area = tempfile::tempdir().unwrap();
    let library = area.path().join("Библиотека");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
    let info = result(cli("init", &library));
    assert_eq!(info["format_version"], 1);

    let report = result(
        Command::new(env!("CARGO_BIN_EXE_refshelf"))
            .arg("import")
            .arg(&library)
            .arg(&source)
            .arg(&source)
            .arg("--json")
            .output()
            .unwrap(),
    );
    let id = report["added"][0]["id"].as_str().unwrap();
    assert_eq!(report["duplicate"][0]["id"], id);
    let item = result(
        Command::new(env!("CARGO_BIN_EXE_refshelf"))
            .args(["item", "info"])
            .arg(&library)
            .arg(id)
            .arg("--json")
            .output()
            .unwrap(),
    );
    let own = library.join(item["own_path"].as_str().unwrap());
    assert_eq!(fs::read(own).unwrap(), fs::read(&source).unwrap());
    assert_eq!(result(cli("info", &library))["schema_version"], 3);
}
