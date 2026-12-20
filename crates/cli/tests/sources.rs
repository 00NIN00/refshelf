#![cfg(windows)]
use serde_json::Value;
use std::{fs, path::Path, process::Command};

fn command(args: &[&str]) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}
#[test]
fn source_update_and_notifications_cli_survive_restart() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let source = area.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif"),
        source.join("a.gif"),
    )
    .unwrap();
    let root = root.to_str().unwrap();
    let source = source.to_str().unwrap();
    command(&["library", "init", root]);
    let added = command(&["source", "add", root, source]);
    let id = added["id"].as_str().unwrap();
    assert_eq!(
        command(&["source", "list", root]).as_array().unwrap().len(),
        1
    );
    let report = command(&["update", root, "--source", id]);
    assert_eq!(report["added"], 1);
    assert_eq!(report["failures"].as_array().unwrap().len(), 0);
    command(&["source", "remove", root, id]);
    assert_eq!(
        command(&["source", "list", root]).as_array().unwrap().len(),
        0
    );
    assert_eq!(command(&["source", "add", root, source])["id"], id);
    command(&["update", root, "--source", id]);
    let notifications = command(&["notification", "list", root]);
    let notice = notifications.as_array().unwrap().first().unwrap();
    assert_eq!(notice["kind"], "source_readded");
    let notice_id = notice["id"].as_str().unwrap();
    command(&["notification", "read", root, notice_id]);
    assert_eq!(command(&["notification", "list", root])[0]["unread"], false);
}
