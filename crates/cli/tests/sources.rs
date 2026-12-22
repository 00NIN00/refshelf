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

#[test]
fn trash_rejects_replaced_primary_without_touching_it() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let source = area.path().join("source");
    fs::create_dir(&source).unwrap();
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets");
    let path = source.join("a.gif");
    fs::copy(assets.join("orbit.gif"), &path).unwrap();
    let root = root.to_str().unwrap();
    let source = source.to_str().unwrap();
    command(&["library", "init", root]);
    command(&["source", "add", root, source]);
    command(&["update", root]);
    let query = area.path().join("query.json");
    fs::write(&query, "{}").unwrap();
    let search = command(&["search", root, query.to_str().unwrap()]);
    let id = search["items"][0]["id"].as_str().unwrap();
    fs::copy(assets.join("pulse.gif"), &path).unwrap();
    let replacement = fs::read(&path).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .args(["item", "trash", root, id, "--json"])
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(10),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["failed"][0]["code"], "conflict");
    assert!(result["trashed"].as_array().unwrap().is_empty());
    assert_eq!(fs::read(path).unwrap(), replacement);
}

#[test]
#[ignore = "sends a newly created external fixture to Windows Recycle Bin"]
fn external_trash_and_rediscovery_use_same_card() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let a = area.path().join("a");
    let b = area.path().join("b");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
    fs::copy(&fixture, a.join("a.gif")).unwrap();
    fs::copy(&fixture, b.join("b.gif")).unwrap();
    let root = root.to_str().unwrap();
    command(&["library", "init", root]);
    command(&["source", "add", root, a.to_str().unwrap()]);
    command(&["source", "add", root, b.to_str().unwrap()]);
    command(&["update", root]);
    let query = area.path().join("query.json");
    fs::write(&query, "{}").unwrap();
    let found = command(&["search", root, query.to_str().unwrap()]);
    let item = &found["items"][0];
    let id = item["id"].as_str().unwrap();
    let primary = Path::new(item["external_path"].as_str().unwrap()).to_path_buf();
    let alternate = Path::new(item["alternate_paths"][0].as_str().unwrap()).to_path_buf();
    command(&["item", "edit", root, id, "note", "keep"]);
    let result = command(&["item", "trash", root, id]);
    assert_eq!(result["trashed"].as_array().unwrap().len(), 1);
    assert!(result["failed"].as_array().unwrap().is_empty());
    assert!(!primary.exists());
    assert!(alternate.exists());
    assert!(
        command(&["search", root, query.to_str().unwrap()])["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    command(&["update", root]);
    let restored = command(&["item", "info", root, id]);
    assert_eq!(restored["state"], "available");
    assert_eq!(restored["note"], "keep");
    assert_eq!(
        Path::new(restored["external_path"].as_str().unwrap()),
        alternate
    );
    let notices = command(&["notification", "list", root]);
    assert!(
        notices
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["kind"] == "rediscovered" && n["unread"] == true && n["card_id"] == id)
    );
}
