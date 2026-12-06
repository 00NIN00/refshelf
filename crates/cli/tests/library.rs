use std::{
    path::Path,
    process::{Command, Output},
};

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
