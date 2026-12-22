#![cfg(windows)]

use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn arg(path: &Path) -> &str {
    path.to_str().expect("Unicode fixture path")
}

fn invoke(args: &[&str], expected: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .args(args)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(expected),
        "{args:?}\nstdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("CLI command must return JSON")
}

fn info(root: &Path, id: &str) -> Value {
    invoke(&["item", "info", arg(root), id], 0)
}

#[test]
fn closed_library_move_preserves_owned_media_and_reconnects_external_without_losing_metadata() {
    let area = tempfile::tempdir().unwrap();
    let library = area.path().join("library-before");
    let relocated = area.path().join("library-after");
    let external = area.path().join("external-before");
    let external_moved = area.path().join("external-after");
    fs::create_dir(&external).unwrap();

    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets");
    let own_fixture = fixtures.join("orbit.gif");
    let external_fixture = external.join("outside.gif");
    fs::copy(fixtures.join("pulse.gif"), &external_fixture).unwrap();
    let own_bytes = fs::read(&own_fixture).unwrap();
    let external_bytes = fs::read(&external_fixture).unwrap();
    assert_ne!(own_bytes, external_bytes);

    let library_info = invoke(&["library", "init", arg(&library)], 0);
    let imported = invoke(&["import", arg(&library), arg(&own_fixture)], 0);
    let owned_id = imported["added"][0]["id"].as_str().unwrap();
    let attached = invoke(&["source", "add", arg(&library), arg(&external)], 0);
    let source_id = attached["id"].as_str().unwrap();
    let scan = invoke(&["update", arg(&library), "--source", source_id], 0);
    assert_eq!(scan["added"], 1);

    let query = area.path().join("all.json");
    fs::write(&query, "{}").unwrap();
    let result = invoke(&["search", arg(&library), arg(&query)], 0);
    let external_id = result["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|card| card["name"] == "outside.gif")
        .and_then(|card| card["id"].as_str())
        .unwrap();
    assert_ne!(owned_id, external_id);

    let tag = invoke(&["tag", "create", arg(&library), "Relocation tag"], 0);
    let collection = invoke(
        &[
            "collection",
            "create",
            arg(&library),
            "Relocation collection",
        ],
        0,
    );
    let patch = area.path().join("assign.json");
    fs::write(
        &patch,
        serde_json::to_vec(&json!({
            "add_tags": [tag["id"]],
            "add_collections": [collection["id"]]
        }))
        .unwrap(),
    )
    .unwrap();
    invoke(
        &[
            "item",
            "assign",
            arg(&library),
            arg(&patch),
            owned_id,
            external_id,
        ],
        0,
    );
    invoke(
        &[
            "item",
            "edit",
            arg(&library),
            owned_id,
            "note",
            "keep owned note",
        ],
        0,
    );
    invoke(
        &[
            "item",
            "edit",
            arg(&library),
            external_id,
            "note",
            "keep external note",
        ],
        0,
    );
    invoke(
        &[
            "item",
            "edit",
            arg(&library),
            external_id,
            "favorite",
            "true",
        ],
        0,
    );

    let owned_before = info(&library, owned_id);
    let external_before = info(&library, external_id);
    let relative = Path::new(owned_before["own_path"].as_str().unwrap());
    assert!(relative.starts_with("media"));
    assert!(!relative.is_absolute());
    assert_eq!(fs::read(library.join(relative)).unwrap(), own_bytes);
    let catalog_before = fs::read(library.join("catalog.sqlite")).unwrap();

    // Each CLI call exited, so these moves happen with no open RefShelf client.
    fs::rename(&library, &relocated).unwrap();
    fs::rename(&external, &external_moved).unwrap();
    assert!(!library.exists());
    assert!(!external.exists());

    let check = invoke(&["library", "check", arg(&relocated)], 0);
    assert_eq!(check["integrity"], "ok");
    assert_eq!(check["library_id"], library_info["library_id"]);
    assert_eq!(info(&relocated, owned_id), owned_before);
    assert_eq!(info(&relocated, external_id), external_before);
    assert_eq!(
        fs::read(relocated.join("catalog.sqlite")).unwrap(),
        catalog_before
    );
    assert_eq!(fs::read(relocated.join(relative)).unwrap(), own_bytes);

    let offline = invoke(&["update", arg(&relocated), "--source", source_id], 10);
    assert_eq!(offline["failures"].as_array().unwrap().len(), 1);
    let offline_card = info(&relocated, external_id);
    assert_eq!(offline_card["state"], "source_unavailable");
    assert_eq!(offline_card["state_reason"], "root_offline");
    for field in [
        "id",
        "note",
        "favorite",
        "tags",
        "collections",
        "fingerprint",
    ] {
        assert_eq!(offline_card[field], external_before[field], "{field}");
    }
    assert_eq!(
        invoke(&["source", "list", arg(&relocated)], 0)[0]["id"],
        source_id
    );
    assert_eq!(
        fs::read(external_moved.join("outside.gif")).unwrap(),
        external_bytes
    );

    // Reconnect explicitly at the new location; do not silently rewrite paths.
    invoke(&["source", "remove", arg(&relocated), source_id], 0);
    let attached = invoke(&["source", "add", arg(&relocated), arg(&external_moved)], 0);
    let new_source_id = attached["id"].as_str().unwrap();
    assert_ne!(new_source_id, source_id);
    invoke(&["update", arg(&relocated), "--source", new_source_id], 0);
    let rebound = info(&relocated, external_id);
    assert_eq!(rebound["state"], "available");
    let rebound_path = Path::new(rebound["external_path"].as_str().unwrap());
    assert_eq!(
        fs::canonicalize(rebound_path).unwrap(),
        fs::canonicalize(external_moved.join("outside.gif")).unwrap()
    );
    for field in [
        "id",
        "note",
        "favorite",
        "tags",
        "collections",
        "fingerprint",
    ] {
        assert_eq!(rebound[field], external_before[field], "{field}");
    }
    assert_eq!(fs::read(rebound_path).unwrap(), external_bytes);
    assert_eq!(info(&relocated, owned_id), owned_before);
    assert_eq!(fs::read(relocated.join(relative)).unwrap(), own_bytes);
    let final_result = invoke(&["search", arg(&relocated), arg(&query)], 0);
    assert_eq!(
        final_result["total"], 2,
        "relocation must not create duplicates"
    );
}

#[test]
fn backup_restore_cli_publishes_verified_owned_bytes_and_snapshot_metadata_without_changing_source()
{
    let area = tempfile::tempdir().unwrap();
    let source = area.path().join("source");
    let restored = area.path().join("restored");
    let asset = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
    let init = invoke(&["library", "init", arg(&source)], 0);
    let imported = invoke(&["import", arg(&source), arg(&asset)], 0);
    let id = imported["added"][0]["id"].as_str().unwrap();
    invoke(
        &["item", "edit", arg(&source), id, "note", "in snapshot"],
        0,
    );
    let captured = info(&source, id);
    let snapshot = invoke(&["backup", "create", arg(&source)], 0);
    let snapshot_name = snapshot["name"].as_str().unwrap();
    invoke(
        &[
            "item",
            "edit",
            arg(&source),
            id,
            "note",
            "newer source note",
        ],
        0,
    );

    let own_path = captured["own_path"].as_str().unwrap();
    let tracked = [
        source.join("catalog.sqlite"),
        source.join("library.json"),
        source.join("backups").join(snapshot_name),
        source.join(own_path),
    ];
    let before = tracked.each_ref().map(|p| fs::read(p).unwrap());

    let report = invoke(
        &[
            "backup",
            "restore",
            arg(&source),
            snapshot_name,
            arg(&restored),
        ],
        0,
    );
    assert_eq!(report["snapshot_name"], snapshot_name);
    assert_eq!(report["copied_owned"], 1);
    assert_eq!(report["issues"], json!([]));
    assert_eq!(report["library"]["library_id"], init["library_id"]);
    assert_eq!(
        invoke(&["library", "check", arg(&restored)], 0)["integrity"],
        "ok"
    );
    assert_eq!(info(&restored, id), captured);
    assert_eq!(fs::read(restored.join(own_path)).unwrap(), before[3]);
    assert_eq!(info(&source, id)["note"], "newer source note");
    assert_eq!(tracked.each_ref().map(|p| fs::read(p).unwrap()), before);
}
