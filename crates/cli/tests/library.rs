use std::{
    env, fs,
    path::Path,
    process::{Command, Output},
};

use rusqlite::{Connection, OpenFlags};
use serde_json::Value;

fn cli(command: &str, path: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .args(["library", command])
        .arg(path)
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
    assert_eq!(output.status.code(), Some(exit));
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
    assert_eq!(init["schema_version"], 1);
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
    let child = Command::new(env::current_exe().unwrap())
        .args(["--exact", "crash_writer_fixture", "--ignored"])
        .env("REFSHELF_TEST_CRASH_DATABASE", &database)
        .output()
        .unwrap();
    assert_eq!(child.status.code(), Some(42), "{child:?}");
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

    let recovered = area.path().join("recovered");
    fs::create_dir(&recovered).unwrap();
    for file in ["catalog.sqlite", "catalog.sqlite-journal", "library.json"] {
        fs::copy(original.join(file), recovered.join(file)).unwrap();
    }
    let connection = Connection::open_with_flags(
        recovered.join("catalog.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_WRITE,
    )
    .unwrap();
    let revision: i64 = connection
        .query_row("SELECT revision FROM library", [], |row| row.get(0))
        .unwrap();
    assert_eq!(revision, 0);
    drop(connection);
    assert_eq!(
        fs::read(recovered.join("catalog.sqlite")).unwrap(),
        committed
    );
    assert_eq!(result(cli("check", &recovered))["integrity"], "ok");
    assert_eq!(fs::read(&journal).unwrap(), hot);
}
