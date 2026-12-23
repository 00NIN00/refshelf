#![cfg(windows)]

use std::{
    env, fs,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use refshelf_core::{ImportRequest, Library};
use rusqlite::{Connection, params};
use serde_json::Value;

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_refshelf"))
}

fn json(output: Output, exit: i32) -> Value {
    assert_eq!(
        output.status.code(),
        Some(exit),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    serde_json::from_slice(&output.stdout).unwrap()
}

fn run_import(root: &Path, file: &Path) -> Value {
    json(
        cli()
            .arg("import")
            .arg(root)
            .arg(file)
            .arg("--json")
            .output()
            .unwrap(),
        0,
    )
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../work/assets")
        .join(name)
}

fn seed_assignments(root: &Path) -> Connection {
    let conn = Connection::open(root.join("catalog.sqlite")).unwrap();
    conn.execute_batch(
        "PRAGMA foreign_keys=ON;
         INSERT INTO tags VALUES('old','Old','old'), ('new','New','new');
         INSERT INTO manual_collections VALUES('old','Old'), ('new','New');",
    )
    .unwrap();
    conn
}

fn label_card(conn: &Connection, id: &str) {
    conn.execute("UPDATE cards SET note='keep', favorite=1 WHERE id=?1", [id])
        .unwrap();
    conn.execute("INSERT INTO card_tags VALUES(?1, 'old')", [id])
        .unwrap();
    conn.execute("INSERT INTO collection_cards VALUES('old', ?1)", [id])
        .unwrap();
}

fn assigned_import(root: &Path, source: &Path) -> Value {
    json(
        cli()
            .arg("import")
            .arg(root)
            .args(["--tag", "new", "--collection", "new"])
            .arg(source)
            .arg("--json")
            .output()
            .unwrap(),
        0,
    )
}

#[test]
fn same_bytes_skip_owned_without_merging_tags() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    let source = fixture("orbit.gif");
    let added = run_import(&root, &source);
    let id = added["added"][0]["id"].as_str().unwrap();
    let conn = seed_assignments(&root);
    label_card(&conn, id);
    let same = area.path().join("copy 🦉.gif");
    fs::copy(&source, &same).unwrap();
    let repeated = assigned_import(&root, &same);
    assert_eq!(repeated["duplicate"][0]["id"], id);
    let card = lib.item_info(id).unwrap();
    assert_eq!(card.tags, ["old"]);
    assert_eq!(card.collections, ["old"]);
    assert!(card.favorite);
    assert_eq!(card.note, "keep");
    assert_eq!(lib.info().unwrap().catalog_revision, 1);
    assert_eq!(fs::read_dir(root.join("media")).unwrap().count(), 1);
    assert!(
        fs::read_dir(root.join("staging"))
            .unwrap()
            .all(|entry| entry.unwrap().file_name() == "p03.lock")
    );
}

#[test]
fn promote_external_keeps_id() {
    let area = tempfile::tempdir().unwrap();
    let fingerprints = area.path().join("fingerprints");
    Library::init(&fingerprints).unwrap();
    let source = fixture("orbit.gif").canonicalize().unwrap();
    let fingerprint: String = {
        let added = run_import(&fingerprints, &source);
        let id = added["added"][0]["id"].as_str().unwrap();
        Library::open_read_only(&fingerprints)
            .unwrap()
            .item_info(id)
            .unwrap()
            .fingerprint
            .unwrap()
    };
    for state in ["available", "source_unavailable", "archived"] {
        let archived = state == "archived";
        let root = area.path().join(state);
        let lib = Library::init(&root).unwrap();
        let db = seed_assignments(&root);
        if archived {
            db.execute("INSERT INTO cards(id,name,state,archived_fingerprint) VALUES('seed','Previously seen','archived',?1)",
                [&fingerprint]).unwrap();
        } else {
            let external = if state == "available" {
                source.clone()
            } else {
                area.path().join("offline.gif")
            };
            db.execute("INSERT INTO cards(id,name,state,external_path,fingerprint) VALUES('seed','Previously seen',?1,?2,?3)",
                params![state, external.to_str().unwrap(), fingerprint]).unwrap();
        }
        label_card(&db, "seed");
        let report = assigned_import(&root, &source);
        assert_eq!(report["promoted"][0]["id"], "seed");
        assert_eq!(report["promoted"][0]["restored"], archived);
        let item = Library::open_read_only(&root)
            .unwrap()
            .item_info("seed")
            .unwrap();
        assert_eq!(item.tags, ["new", "old"]);
        assert_eq!(item.collections, ["new", "old"]);
        assert_eq!(item.name, "Previously seen");
        assert_eq!(item.note, "keep");
        assert!(item.favorite);
        assert!(item.external_path.is_none());
        assert_eq!(
            fs::read(root.join(item.own_path.unwrap())).unwrap(),
            fs::read(&source).unwrap()
        );
        assert_eq!(lib.info().unwrap().catalog_revision, 1);
    }
}

#[test]
fn rename_external_primary_file_preserves_links() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    let lib = Library::init(&root).unwrap();
    let folder = dir.path().join("source");
    fs::create_dir(&folder).unwrap();
    let source = folder.join("original.gif");
    let other = dir.path().join("identical.gif");
    fs::copy(fixture("orbit.gif"), &source).unwrap();
    fs::copy(&source, &other).unwrap();
    lib.add_source(&folder).unwrap();
    let scan = lib.update(Default::default()).unwrap();
    assert!(scan.failures.is_empty(), "{:?}", scan.failures);
    let id = lib
        .search(&Default::default(), &Default::default())
        .unwrap()
        .items
        .remove(0)
        .id;
    let conn = seed_assignments(&root);
    label_card(&conn, &id);
    let card = lib.rename(&id, "Птица 🦉").unwrap();
    assert_eq!(card.tags, ["old"]);
    assert_eq!(card.collections, ["old"]);
    assert_eq!(card.note, "keep");
    assert!(card.favorite);
    assert_eq!(
        Path::new(card.external_path.as_deref().unwrap()),
        fs::canonicalize(folder.join("Птица 🦉.gif")).unwrap()
    );
    assert_eq!(
        fs::read(card.external_path.unwrap()).unwrap(),
        fs::read(&other).unwrap()
    );
    assert!(!source.exists());
}

#[test]
fn rename_unbound_external_card_is_rejected_without_touching_original() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    let lib = Library::init(&root).unwrap();
    let source = dir.path().join("original.gif");
    fs::copy(fixture("orbit.gif"), &source).unwrap();
    let before = fs::read(&source).unwrap();
    let conn = seed_assignments(&root);
    conn.execute(
        "INSERT INTO cards(id,name,state,external_path) VALUES('outside','original.gif','available',?1)",
        [source.to_str().unwrap()],
    ).unwrap();
    label_card(&conn, "outside");
    let metadata = serde_json::to_value(lib.item_info("outside").unwrap()).unwrap();
    assert_eq!(
        lib.rename("outside", "new").unwrap_err().code().as_str(),
        "conflict"
    );
    assert_eq!(fs::read(&source).unwrap(), before);
    assert!(!source.with_file_name("new.gif").exists());
    assert_eq!(
        serde_json::to_value(lib.item_info("outside").unwrap()).unwrap(),
        metadata
    );
}

#[test]
fn same_name_different_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    Library::init(&root).unwrap();
    let one = dir.path().join("one");
    let two = dir.path().join("two");
    fs::create_dir(&one).unwrap();
    fs::create_dir(&two).unwrap();
    let original = [one.join("ref.gif"), two.join("ref.gif")];
    fs::copy(fixture("orbit.gif"), &original[0]).unwrap();
    fs::copy(fixture("pulse.gif"), &original[1]).unwrap();
    let report = json(
        cli()
            .arg("import")
            .arg(&root)
            .args(&original)
            .arg("--json")
            .output()
            .unwrap(),
        0,
    );
    let items = report["added"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_ne!(items[0]["own_path"], items[1]["own_path"]);
    for (item, path) in items.iter().zip(original) {
        assert_eq!(
            fs::read(root.join(item["own_path"].as_str().unwrap())).unwrap(),
            fs::read(path).unwrap()
        );
    }
}

#[test]
fn concurrent_duplicate_import() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    let lib = Library::init(&root).unwrap();
    let file = fixture("orbit.gif");
    let start = || {
        cli()
            .arg("import")
            .arg(&root)
            .arg(&file)
            .arg("--json")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let children = [start(), start()];
    let outputs = children.map(|child| child.wait_with_output().unwrap());
    let reports = outputs.map(|output| json(output, 0));
    let entries = |outcome: &str| {
        reports
            .iter()
            .map(|value| value[outcome].as_array().unwrap().len())
            .sum::<usize>()
    };
    assert_eq!(entries("added"), 1);
    assert_eq!(entries("duplicate"), 1);
    assert_eq!(lib.info().unwrap().catalog_revision, 1);
    assert_eq!(fs::read_dir(root.join("media")).unwrap().count(), 1);
}

fn owned(root: &Path) -> (Library, String, PathBuf) {
    let lib = Library::init(root).unwrap();
    let report = run_import(root, &fixture("orbit.gif"));
    let item = &report["added"][0];
    (
        lib,
        item["id"].as_str().unwrap().into(),
        root.join(item["own_path"].as_str().unwrap()),
    )
}

#[test]
fn rename_conflict_does_not_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, id, path) = owned(dir.path());
    let other = path.with_file_name("занято.gif");
    fs::write(&other, b"sentinel").unwrap();
    let before = lib.item_info(&id).unwrap().own_path;
    assert_eq!(
        lib.rename(&id, "занято").unwrap_err().code().as_str(),
        "already_exists"
    );
    assert_eq!(fs::read(&other).unwrap(), b"sentinel");
    assert_eq!(lib.item_info(&id).unwrap().own_path, before);
    assert!(path.exists());
}

#[test]
fn rename_denied_keeps_old_name() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, id, path) = owned(dir.path());
    let _hold = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&path)
        .unwrap();
    let before = lib.item_info(&id).unwrap().own_path;
    assert_eq!(
        lib.rename(&id, "denied").unwrap_err().code().as_str(),
        "access_denied"
    );
    assert_eq!(lib.item_info(&id).unwrap().own_path, before);
    assert!(path.exists());
    assert!(!path.with_file_name("denied.gif").exists());
    assert_eq!(lib.info().unwrap().catalog_revision, 1);
}

#[test]
fn rename_handles_case_unicode_and_windows_names() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, id, path) = owned(dir.path());
    let before = fs::read(path).unwrap();
    assert_eq!(lib.rename(&id, "orbit").unwrap().name, "orbit.gif");
    assert_eq!(lib.info().unwrap().catalog_revision, 1);
    assert_eq!(lib.rename(&id, "ORBIT").unwrap().name, "ORBIT.gif");
    for invalid in [
        "CON",
        "COnIn$",
        "../elsewhere",
        "trailing ",
        "alternate:stream",
    ] {
        assert_eq!(
            lib.rename(&id, invalid).unwrap_err().code().as_str(),
            "invalid_name"
        );
    }
    let item = lib.rename(&id, "Референс 🦉").unwrap();
    assert_eq!(item.id, id);
    assert_eq!(item.name, "Референс 🦉.gif");
    assert_eq!(
        fs::read(dir.path().join(item.own_path.unwrap())).unwrap(),
        before
    );
    assert_eq!(lib.info().unwrap().catalog_revision, 3);
}

#[test]
fn partial_batch_can_retry_only_failed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    Library::init(&root).unwrap();
    let file = fixture("orbit.gif");
    let broken = dir.path().join("broken.gif");
    fs::write(&broken, b"GIF89a\x01").unwrap();
    let report = json(
        cli()
            .arg("import")
            .arg(&root)
            .args([&file, &broken, &file])
            .arg("--json")
            .output()
            .unwrap(),
        10,
    );
    assert_eq!(report["added"][0]["index"], 0);
    assert_eq!(report["duplicate"][0]["index"], 2);
    assert_eq!(report["failed"][0]["index"], 1);
    assert_eq!(report["failed"][0]["code"], "invalid_media");
    let retry = PathBuf::from(report["failed"][0]["source"].as_str().unwrap());
    fs::copy(fixture("pulse.gif"), &retry).unwrap();
    assert_eq!(
        run_import(&root, &retry)["added"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        Library::open_read_only(&root)
            .unwrap()
            .info()
            .unwrap()
            .catalog_revision,
        2
    );
}

#[test]
fn stale_catalog_copy_is_not_a_duplicate() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, _, path) = owned(dir.path());
    fs::write(path, b"tampered").unwrap();
    let report = lib.import(ImportRequest {
        sources: vec![fixture("orbit.gif").into()],
        ..Default::default()
    });
    assert!(report.duplicate.is_empty());
    assert_eq!(report.failed[0].code, "conflict");
}

#[test]
fn mp4_refuses_absent_decoder() {
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::init(dir.path()).unwrap();
    let report = lib.import(ImportRequest {
        sources: vec![fixture("flower.mp4").into()],
        ffmpeg: Some(dir.path().join("missing.exe")),
        ..Default::default()
    });
    assert_eq!(report.failed[0].code, "decoder_unavailable");
    assert_eq!(lib.info().unwrap().catalog_revision, 0);
}

#[test]
#[ignore = "uses the developer's verified P01 fixtures and decoder bundle"]
fn real_p01_formats_preserve_original_bytes() {
    let get = |name| PathBuf::from(env::var_os(name).unwrap());
    let fixtures = get("REFSHELF_TEST_P01_FIXTURES");
    let ffmpeg = get("REFSHELF_TEST_FFMPEG");
    let heif_directory = get("REFSHELF_TEST_HEIF_DIRECTORY");
    let dir = tempfile::tempdir().unwrap();
    let library_path = dir.path().join("Медиатека 🦉");
    Library::init(&library_path).unwrap();
    for (name, kind) in [
        ("sample.jpg", "jpeg"),
        ("sample.png", "png"),
        ("sample.webp", "webp"),
        ("sample.gif", "gif"),
        ("example.heic", "heif"),
        ("sample.mp4", "mp4"),
        ("sample.webm", "webm"),
    ] {
        let path = fixtures.join(name);
        let report = json(
            cli()
                .arg("import")
                .arg(&library_path)
                .arg("--ffmpeg")
                .arg(&ffmpeg)
                .arg("--heif-directory")
                .arg(&heif_directory)
                .arg(&path)
                .arg("--json")
                .output()
                .unwrap(),
            0,
        );
        assert!(
            report["failed"].as_array().unwrap().is_empty(),
            "{name}: {report}"
        );
        let item = &report["added"][0];
        let id = item["id"].as_str().unwrap();
        let card = Library::open_read_only(&library_path)
            .unwrap()
            .item_info(id)
            .unwrap();
        assert_eq!(card.media_type.as_deref(), Some(kind));
        assert_eq!(
            fs::read(library_path.join(card.own_path.unwrap())).unwrap(),
            fs::read(&path).unwrap()
        );
        println!("{name}: imported with validated {kind} contents");
    }
    for (sample, alias, kind) in [
        ("sample.jpg", "sample.jfif", "jpeg"),
        ("example.heic", "example.heif", "heif"),
    ] {
        let path = dir.path().join(alias);
        fs::copy(fixtures.join(sample), &path).unwrap();
        let other_library = dir.path().join(format!("{kind}-alias"));
        Library::init(&other_library).unwrap();
        let report = json(
            cli()
                .arg("import")
                .arg(&other_library)
                .arg("--heif-directory")
                .arg(&heif_directory)
                .arg(&path)
                .arg("--json")
                .output()
                .unwrap(),
            0,
        );
        let id = report["added"][0]["id"].as_str().unwrap();
        let item = Library::open_read_only(&other_library)
            .unwrap()
            .item_info(id)
            .unwrap();
        assert_eq!(item.media_type.as_deref(), Some(kind));
        assert_eq!(
            fs::read(other_library.join(item.own_path.unwrap())).unwrap(),
            fs::read(&path).unwrap()
        );
        println!("{alias}: imported with validated {kind} contents");
    }
    for sample in ["example.heic", "sample.mp4", "sample.webm"] {
        let mut bytes = fs::read(fixtures.join(sample)).unwrap();
        bytes.truncate(bytes.len() / 4);
        let broken = dir.path().join(sample);
        fs::write(&broken, bytes).unwrap();
        let report = json(
            cli()
                .arg("import")
                .arg(&library_path)
                .arg("--ffmpeg")
                .arg(&ffmpeg)
                .arg("--heif-directory")
                .arg(&heif_directory)
                .arg(&broken)
                .arg("--json")
                .output()
                .unwrap(),
            10,
        );
        assert_eq!(
            report["failed"][0]["code"], "invalid_media",
            "{sample}: {report}"
        );
        println!("{sample}: truncated container refused");
    }
    let missing = dir.path().join("missing-dlls");
    let decoders = json(
        cli()
            .arg("import")
            .arg(&library_path)
            .arg("--heif-directory")
            .arg(&missing)
            .arg(fixtures.join("example.heic"))
            .arg("--json")
            .output()
            .unwrap(),
        0,
    );
    assert_eq!(decoders["duplicate"].as_array().unwrap().len(), 1);
    let no_bundle = dir.path().join("no-bundle");
    Library::init(&no_bundle).unwrap();
    let report = json(
        cli()
            .arg("import")
            .arg(&no_bundle)
            .arg("--heif-directory")
            .arg(&missing)
            .arg(fixtures.join("example.heic"))
            .arg("--json")
            .output()
            .unwrap(),
        10,
    );
    assert_eq!(report["failed"][0]["code"], "decoder_unavailable");
    assert_eq!(
        Library::open_read_only(&no_bundle)
            .unwrap()
            .info()
            .unwrap()
            .catalog_revision,
        0
    );
}

#[test]
fn promotion_rejects_replaced_external_file() {
    let dir = tempfile::tempdir().unwrap();
    let (reference, id, _) = owned(&dir.path().join("reference"));
    let fingerprint = reference.item_info(&id).unwrap().fingerprint.unwrap();
    let root = dir.path().join("lib");
    let lib = Library::init(&root).unwrap();
    let incoming = fixture("orbit.gif");
    let original = fs::read(&incoming).unwrap();
    let external = dir.path().join("external.gif");
    fs::write(&external, &original).unwrap();
    let conn = seed_assignments(&root);
    conn.execute(
        "INSERT INTO cards(id,name,state,external_path,fingerprint) VALUES('outside','external.gif','available',?1,?2)",
        params![external.to_str().unwrap(), fingerprint],
    ).unwrap();
    label_card(&conn, "outside");
    let before = serde_json::to_value(lib.item_info("outside").unwrap()).unwrap();
    let revision = lib.info().unwrap().catalog_revision;
    // Change the first palette color while keeping the GIF valid and the size unchanged.
    let mut replacement = original.clone();
    assert_ne!(replacement[10] & 0x80, 0);
    replacement[13] ^= 1;
    fs::write(&external, &replacement).unwrap();

    let report = lib.import(ImportRequest {
        sources: vec![incoming.clone().into()],
        tags: vec!["new".into()],
        collections: vec!["new".into()],
        ..Default::default()
    });
    let after = serde_json::to_value(lib.item_info("outside").unwrap()).unwrap();
    assert_eq!(fs::read(&incoming).unwrap(), original);
    assert_eq!(fs::read(&external).unwrap(), replacement);
    assert_eq!(after, before);
    assert_eq!(lib.info().unwrap().catalog_revision, revision);
    assert_eq!(report.failed[0].code, "conflict");
    assert!(report.added.is_empty() && report.promoted.is_empty());
    assert_eq!(fs::read_dir(root.join("media")).unwrap().count(), 0);
}

#[test]
fn rename_rejects_replaced_primary_file() {
    let dir = tempfile::tempdir().unwrap();
    let (lib, own_id, own_path) = owned(&dir.path().join("lib"));
    let root = dir.path().join("lib");
    let conn = seed_assignments(&root);
    let fingerprint = lib.item_info(&own_id).unwrap().fingerprint.unwrap();
    let external = dir.path().join("external.gif");
    fs::copy(fixture("orbit.gif"), &external).unwrap();
    conn.execute(
        "INSERT INTO cards(id,name,state,external_path,fingerprint) VALUES('outside','external.gif','available',?1,?2)",
        params![external.to_str().unwrap(), fingerprint],
    ).unwrap();
    for (id, path) in [(own_id.as_str(), &own_path), ("outside", &external)] {
        label_card(&conn, id);
        let before = serde_json::to_value(lib.item_info(id).unwrap()).unwrap();
        let revision = lib.info().unwrap().catalog_revision;
        fs::copy(fixture("pulse.gif"), path).unwrap();
        let replacement = fs::read(path).unwrap();

        let error = lib.rename(id, "changed").unwrap_err();
        assert_eq!(error.code().as_str(), "conflict");
        assert_eq!(fs::read(path).unwrap(), replacement);
        assert!(!path.with_file_name("changed.gif").exists());
        assert_eq!(
            serde_json::to_value(lib.item_info(id).unwrap()).unwrap(),
            before
        );
        assert_eq!(lib.info().unwrap().catalog_revision, revision);
    }
}

#[test]
fn import_json_stays_parseable_with_jpeg_codec_diagnostics() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    Library::init(&root).unwrap();
    let jpeg = dir.path().join("warning.jpg");
    let mut bytes = fs::read(fixture("photo-1509316785289-025f5b846b35.jpg")).unwrap();
    assert!(matches!(&bytes[..4], [0xff, 0xd8, 0xff, 0xe0..=0xef]));
    // Insert stray bytes after the APP segment so the original JPEG signature stays intact.
    let next_marker = 4 + usize::from(u16::from_be_bytes([bytes[4], bytes[5]]));
    assert_eq!(bytes[next_marker], 0xff);
    bytes.splice(next_marker..next_marker, [0x13, 0x37, 0x2a, 0x42]);
    fs::write(&jpeg, &bytes).unwrap();

    let output = cli()
        .arg("import")
        .arg(&root)
        .arg(&jpeg)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(report["failed"].as_array().unwrap().is_empty());
    let path = report["added"][0]["own_path"].as_str().unwrap();
    assert_eq!(fs::read(root.join(path)).unwrap(), bytes);
}

#[test]
fn jpeg_allows_trailing_bytes_but_requires_structural_end_of_image() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lib");
    Library::init(&root).unwrap();

    let original = fs::read(fixture("photo-1509316785289-025f5b846b35.jpg")).unwrap();
    assert!(original.ends_with(&[0xff, 0xd9]));
    let complete = dir.path().join("with-trailer.jpg");
    let mut with_trailer = original.clone();
    with_trailer.extend_from_slice(b"nonzero fixture trailer");
    fs::write(&complete, &with_trailer).unwrap();

    let truncated = dir.path().join("missing-eoi.jpg");
    let mut without_end = original[..original.len() - 2].to_vec();
    // A fake EOI inside a sized APP segment must not finish the image.
    without_end.splice(2..2, [0xff, 0xed, 0, 6, 0x11, 0xff, 0xd9, 0x22]);
    fs::write(&truncated, &without_end).unwrap();

    let output = cli()
        .arg("import")
        .arg(&root)
        .arg(&complete)
        .arg(&truncated)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(10),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["added"].as_array().unwrap().len(), 1, "{report}");
    assert_eq!(report["failed"].as_array().unwrap().len(), 1, "{report}");
    assert_eq!(report["failed"][0]["index"], 1);
    assert_eq!(report["failed"][0]["code"], "invalid_media");
    let own_path = report["added"][0]["own_path"].as_str().unwrap();
    assert_eq!(fs::read(root.join(own_path)).unwrap(), with_trailer);
    assert_eq!(fs::read(&complete).unwrap(), with_trailer);
    assert_eq!(fs::read(&truncated).unwrap(), without_end);
}
