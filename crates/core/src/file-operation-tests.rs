use std::{env, process::Command};

use super::*;

const TEST_ROOT: &str = "REFSHELF_TEST_FILE_OPERATION_ROOT";
const CRASH_PHASE: &str = "REFSHELF_TEST_FILE_OPERATION_PHASE";

#[test]
#[ignore = "spawned by the file operation recovery test"]
fn interrupt_import() {
    let root = PathBuf::from(env::var_os(TEST_ROOT).unwrap());
    let phase = env::var(CRASH_PHASE).unwrap();
    let library = Library::open(&root).unwrap();
    let _locked = lock(&library).unwrap();
    let name = "test.gif";
    let target = format!("media/{name}");
    let stage = "p03-import-test.gif";
    let old = root.join("staging").join(stage);
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
    fs::copy(source, &old).unwrap();
    let (fingerprint, size) =
        identity::stream(&mut identity::open(&old).unwrap(), io::sink(), || Ok(())).unwrap();
    let intent = Intent::Import(ImportIntent {
        id: "test".into(),
        existing: false,
        stage: stage.into(),
        name: name.into(),
        target: target.clone(),
        fingerprint,
        size,
        media_type: "gif".into(),
        width: Some(1),
        height: Some(1),
        tags: vec![],
        collections: vec![],
    });
    record(&library, &intent).unwrap();
    if phase != "before" {
        recovery::publish(&old, &root.join(target)).unwrap();
    }
    if phase == "sqlite" {
        let connection = db::write(&root, &library.id).unwrap();
        connection
            .execute_batch(
                "PRAGMA synchronous=FULL; BEGIN IMMEDIATE; UPDATE library SET revision=41;",
            )
            .unwrap();
        connection.cache_flush().unwrap();
        std::process::exit(42);
    }
    std::process::exit(42);
}

#[test]
fn interrupted_file_publication_reconciles_exactly_once() {
    for phase in ["before", "after", "sqlite"] {
        let box_dir = tempfile::tempdir().unwrap();
        let original = box_dir.path().join("original");
        let lib = Library::init(&original).unwrap();
        let output = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "operations::tests::interrupt_import",
                "--ignored",
            ])
            .env(TEST_ROOT, &original)
            .env(CRASH_PHASE, phase)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(42), "{output:?}");
        let mut path = original.clone();
        if phase == "sqlite" {
            assert_eq!(
                lib.item_info("test").unwrap_err().code(),
                ErrorCode::RecoveryRequired
            );
            path = box_dir.path().join("recovered");
            assert_eq!(
                Library::recover(&original, &path).unwrap().catalog_revision,
                0
            );
        }
        let lib = Library::open_read_only(&path).unwrap();
        assert_eq!(
            lib.item_info("test").unwrap_err().code(),
            ErrorCode::FileOperationPending
        );
        for _ in 0..2 {
            let opened = Library::open(&path).unwrap();
            assert_eq!(
                opened.info().unwrap().catalog_revision,
                i64::from(phase != "before")
            );
            if phase == "before" {
                assert_eq!(
                    opened.item_info("test").unwrap_err().code(),
                    ErrorCode::ItemNotFound
                );
                assert!(!path.join("staging/p03-import-test.gif").exists());
                assert!(!path.join("media/test.gif").exists());
            } else {
                let item = opened.item_info("test").unwrap();
                let fixture =
                    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
                assert_eq!(
                    fs::read(path.join(item.own_path.unwrap())).unwrap(),
                    fs::read(fixture).unwrap()
                );
            }
        }
        if phase == "sqlite" {
            assert!(original.join("catalog.sqlite-journal").is_file());
            assert!(original.join("media/test.gif").is_file());
        }
    }
}

#[test]
fn trash_without_receipt_stays_pending_without_touching_replacement() {
    let area = tempfile::tempdir().unwrap();
    let library = Library::init(&area.path().join("library")).unwrap();
    let file = library.root.join("media/original.gif");
    fs::write(&file, b"original").unwrap();
    let db = db::write(&library.root, &library.id).unwrap();
    db.execute("INSERT INTO cards(id,name,state,own_path,fingerprint,note,favorite) VALUES('c','original.gif','available','media/original.gif','fingerprint','keep',1)",[]).unwrap();
    drop(db);
    let intent = Intent::Trash(TrashIntent {
        id: "c".into(),
        owned: true,
        original: "media/original.gif".into(),
        fingerprint: "fingerprint".into(),
        size: 8,
        file_id: [0; 3],
        observed_receipt: None,
        receipt: None,
    });
    record(&library, &intent).unwrap();
    fs::write(&file, b"replacement").unwrap();
    assert_eq!(
        Library::open(&library.root).unwrap_err().code(),
        ErrorCode::FileOperationPending
    );
    assert_eq!(fs::read(&file).unwrap(), b"replacement");
    let db = db::read(&library.root).unwrap();
    let state: String = db
        .query_row("SELECT state FROM cards WHERE id='c'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(state, "available");
}

#[test]
fn durable_trash_receipt_recovers_without_touching_new_file() {
    let area = tempfile::tempdir().unwrap();
    let library = Library::init(&area.path().join("library")).unwrap();
    let file = library.root.join("media/original.gif");
    fs::write(&file, b"replacement").unwrap();
    let db = db::write(&library.root, &library.id).unwrap();
    db.execute("INSERT INTO cards(id,name,state,own_path,fingerprint,note,favorite) VALUES('c','original.gif','available','media/original.gif','fingerprint','keep',1)",[]).unwrap();
    drop(db);
    let intent = Intent::Trash(TrashIntent {
        id: "c".into(),
        owned: true,
        original: "media/original.gif".into(),
        fingerprint: "fingerprint".into(),
        size: 8,
        file_id: [0; 3],
        observed_receipt: None,
        receipt: Some("mock-receipt".into()),
    });
    record(&library, &intent).unwrap();
    let recovered = Library::open(&library.root).unwrap();
    let card = recovered.item_info("c").unwrap();
    assert_eq!(card.state, "archived");
    assert_eq!(card.note, "keep");
    assert!(card.favorite);
    assert!(card.own_path.is_none());
    assert_eq!(fs::read(&file).unwrap(), b"replacement");
    let db = db::read(&library.root).unwrap();
    let prior: String = db
        .query_row("SELECT last_own_path FROM cards WHERE id='c'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(prior, "media/original.gif");
    drop(db);
    assert_eq!(
        Library::open(&library.root)
            .unwrap()
            .item_info("c")
            .unwrap()
            .state,
        "archived"
    );
}

#[test]
fn known_owned_return_requires_same_content_and_restores_metadata() {
    let area = tempfile::tempdir().unwrap();
    let library = Library::init(&area.path().join("library")).unwrap();
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets");
    let report = library.import(crate::ImportRequest {
        sources: vec![assets.join("orbit.gif").into()],
        ..Default::default()
    });
    let item = &report.added[0];
    let id = item.id.clone();
    let relative = item.own_path.clone();
    library.edit_item(&id, Some("keep"), Some(true)).unwrap();
    let card = library.item_info(&id).unwrap();
    let intent = Intent::Trash(TrashIntent {
        id: id.clone(),
        owned: true,
        original: relative.clone(),
        fingerprint: card.fingerprint.unwrap(),
        size: card.byte_size.unwrap() as u64,
        file_id: [0; 3],
        observed_receipt: None,
        receipt: Some("mock-receipt".into()),
    });
    record(&library, &intent).unwrap();
    let reopened = Library::open(&library.root).unwrap();
    let owned = library.root.join(&relative);
    fs::copy(assets.join("pulse.gif"), &owned).unwrap();
    let update = reopened.update(crate::UpdateRequest::default()).unwrap();
    assert!(
        update
            .warnings
            .iter()
            .any(|entry| entry.code == "owned_restore_conflict")
    );
    assert_eq!(reopened.item_info(&id).unwrap().state, "archived");
    fs::copy(assets.join("orbit.gif"), &owned).unwrap();
    reopened.update(crate::UpdateRequest::default()).unwrap();
    let restored = reopened.item_info(&id).unwrap();
    assert_eq!(restored.own_path.as_deref(), Some(relative.as_str()));
    assert_eq!(restored.state, "available");
    assert_eq!(restored.note, "keep");
    assert!(restored.favorite);
    assert!(
        Library::open(&library.root)
            .unwrap()
            .notifications()
            .unwrap()
            .iter()
            .any(|n| n.kind == "own_restored" && n.unread)
    );
}

#[test]
fn explicit_import_of_archived_card_creates_unread_notification() {
    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(&area.path().join("library")).unwrap();
    let root = area.path().join("source");
    fs::create_dir(&root).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
    let path = root.join("a.gif");
    fs::copy(&fixture, &path).unwrap();
    lib.add_source(&root).unwrap();
    lib.update(crate::UpdateRequest::default()).unwrap();
    let id = lib
        .search(&Default::default(), &Default::default())
        .unwrap()
        .items
        .remove(0)
        .id;
    lib.edit_item(&id, Some("keep"), Some(true)).unwrap();
    fs::remove_file(&path).unwrap();
    lib.update(crate::UpdateRequest::default()).unwrap();
    assert!(lib.cleanup_missing(std::slice::from_ref(&id)).unwrap()[0].archived);
    let result = lib.import(crate::ImportRequest {
        sources: vec![fixture.into()],
        ..Default::default()
    });
    assert_eq!(result.promoted.len(), 1, "{:?}", result.failed);
    assert_eq!(result.promoted[0].id, id);
    assert!(result.promoted[0].restored);
    let reopened = Library::open(&lib.root).unwrap();
    let item = reopened.item_info(&id).unwrap();
    assert_eq!(item.note, "keep");
    assert!(item.favorite);
    assert!(item.own_path.is_some());
    assert!(
        reopened
            .notifications()
            .unwrap()
            .iter()
            .any(|n| n.kind == "import_restored" && n.unread && n.card_id.as_deref() == Some(&id))
    );
}

#[test]
fn owned_return_takes_priority_after_external_rediscovery() {
    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(&area.path().join("library")).unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
    let imported = lib.import(crate::ImportRequest {
        sources: vec![fixture.clone().into()],
        ..Default::default()
    });
    let id = imported.added[0].id.clone();
    let relative = imported.added[0].own_path.clone();
    let tag = lib.create_tag("keep").unwrap();
    lib.update_assignments(
        std::slice::from_ref(&id),
        &crate::AssignmentPatch {
            add_tags: vec![tag.id.clone()],
            ..Default::default()
        },
    )
    .unwrap();
    lib.edit_item(&id, Some("keep note"), Some(true)).unwrap();
    let card = lib.item_info(&id).unwrap();
    let intent = Intent::Trash(TrashIntent {
        id: id.clone(),
        owned: true,
        original: relative.clone(),
        fingerprint: card.fingerprint.unwrap(),
        size: card.byte_size.unwrap() as u64,
        file_id: [0; 3],
        observed_receipt: None,
        receipt: Some("mock-receipt".into()),
    });
    record(&lib, &intent).unwrap();
    let reopened = Library::open(&lib.root).unwrap();
    let owned = lib.root.join(&relative);
    fs::remove_file(&owned).unwrap();
    let source = area.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::copy(&fixture, source.join("external.gif")).unwrap();
    reopened.add_source(&source).unwrap();
    let scan = reopened.update(crate::UpdateRequest::default()).unwrap();
    assert!(scan.failures.is_empty(), "{:?}", scan.failures);
    let external = reopened.item_info(&id).unwrap();
    assert!(external.own_path.is_none());
    assert_eq!(external.state, "available");
    fs::copy(&fixture, &owned).unwrap();
    reopened.update(crate::UpdateRequest::default()).unwrap();
    let restored = reopened.item_info(&id).unwrap();
    assert_eq!(restored.own_path.as_deref(), Some(relative.as_str()));
    assert!(restored.external_path.is_none());
    assert!(restored.alternate_paths.is_empty());
    assert_eq!(restored.note, "keep note");
    assert!(restored.favorite);
    assert_eq!(restored.tags, vec![tag.id]);
    assert_eq!(
        reopened
            .search(&Default::default(), &Default::default())
            .unwrap()
            .items
            .len(),
        1
    );
    assert!(
        reopened
            .notifications()
            .unwrap()
            .iter()
            .any(|n| n.kind == "own_restored" && n.unread)
    );
}

#[test]
#[ignore = "spawned by trash journal crash regression"]
fn interrupt_trash_journal_fixture() {
    let root = PathBuf::from(env::var_os(TEST_ROOT).unwrap());
    let phase = env::var(CRASH_PHASE).unwrap();
    let id = env::var("REFSHELF_TEST_TRASH_ID").unwrap();
    let lib = Library::open(&root).unwrap();
    let _lock = lock(&lib).unwrap();
    let card = lib.item_info(&id).unwrap();
    let relative = card.own_path.unwrap();
    let path = own_file(&lib, &relative).unwrap();
    let file = identity::open(&path).unwrap();
    let stamp = identity::stamp(&file).unwrap();
    drop(file);
    let intent = TrashIntent {
        id,
        owned: true,
        original: relative,
        fingerprint: card.fingerprint.unwrap(),
        size: card.byte_size.unwrap() as u64,
        file_id: stamp.id,
        observed_receipt: None,
        receipt: None,
    };
    let json = serde_json::to_string(&Intent::Trash(intent)).unwrap();
    let restored: Intent = serde_json::from_str(&json).unwrap();
    record(&lib, &restored).unwrap();
    let receipt_path = root.join("staging/mock-recycled.gif");
    fs::rename(&path, &receipt_path).unwrap();
    if phase == "receipt" {
        let Intent::Trash(ref expected) = restored else {
            unreachable!()
        };
        confirm_trash(&lib, expected, receipt_path.to_string_lossy().into_owned()).unwrap();
    }
    std::process::exit(42);
}

#[test]
fn trash_crash_before_and_after_receipt_is_fail_closed() {
    for phase in ["no-receipt", "receipt"] {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().join("library");
        let lib = Library::init(&root).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif");
        let imported = lib.import(crate::ImportRequest {
            sources: vec![fixture.into()],
            ..Default::default()
        });
        let id = imported.added[0].id.clone();
        let original = root.join(&imported.added[0].own_path);
        lib.edit_item(&id, Some("keep"), Some(true)).unwrap();
        let output = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "operations::tests::interrupt_trash_journal_fixture",
                "--ignored",
            ])
            .env(TEST_ROOT, &root)
            .env(CRASH_PHASE, phase)
            .env("REFSHELF_TEST_TRASH_ID", &id)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(42), "{output:?}");
        assert!(!original.exists());
        fs::write(&original, b"replacement fixture").unwrap();
        if phase == "no-receipt" {
            assert_eq!(
                Library::open(&root).unwrap_err().code(),
                ErrorCode::FileOperationPending
            );
        } else {
            let restored = Library::open(&root).unwrap();
            let item = restored.item_info(&id).unwrap();
            assert_eq!(item.state, "archived");
            assert_eq!(item.note, "keep");
            assert!(item.favorite);
        }
        assert_eq!(fs::read(&original).unwrap(), b"replacement fixture");
        assert!(root.join("staging/mock-recycled.gif").exists());
    }
}

#[test]
fn historical_own_fingerprint_stays_bound_when_external_content_changes() {
    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(&area.path().join("library")).unwrap();
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets");
    let original = assets.join("orbit.gif");
    let changed = assets.join("pulse.gif");
    let imported = lib.import(crate::ImportRequest {
        sources: vec![original.clone().into()],
        ..Default::default()
    });
    let id = imported.added[0].id.clone();
    let relative = imported.added[0].own_path.clone();
    let tag = lib.create_tag("keep").unwrap();
    lib.update_assignments(
        std::slice::from_ref(&id),
        &crate::AssignmentPatch {
            add_tags: vec![tag.id.clone()],
            ..Default::default()
        },
    )
    .unwrap();
    lib.edit_item(&id, Some("keep"), Some(true)).unwrap();
    let card = lib.item_info(&id).unwrap();
    let original_hash = card.fingerprint.clone().unwrap();
    let intent = Intent::Trash(TrashIntent {
        id: id.clone(),
        owned: true,
        original: relative.clone(),
        fingerprint: original_hash.clone(),
        size: card.byte_size.unwrap() as u64,
        file_id: [0; 3],
        observed_receipt: None,
        receipt: Some("mock-receipt".into()),
    });
    record(&lib, &intent).unwrap();
    let lib = Library::open(&lib.root).unwrap();
    let owned = lib.root.join(&relative);
    fs::remove_file(&owned).unwrap();
    let external = area.path().join("external");
    fs::create_dir(&external).unwrap();
    let external_file = external.join("a.gif");
    fs::copy(&original, &external_file).unwrap();
    lib.add_source(&external).unwrap();
    lib.update(crate::UpdateRequest::default()).unwrap();
    fs::copy(&changed, &external_file).unwrap();
    let report = lib.update(crate::UpdateRequest::default()).unwrap();
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    let active = lib.item_info(&id).unwrap();
    assert_ne!(active.fingerprint.as_deref(), Some(original_hash.as_str()));
    assert_eq!(active.note, "keep");
    fs::copy(&changed, &owned).unwrap();
    let report = lib.update(crate::UpdateRequest::default()).unwrap();
    assert!(
        report
            .warnings
            .iter()
            .any(|e| e.code == "owned_restore_conflict")
    );
    assert!(lib.item_info(&id).unwrap().own_path.is_none());
    fs::copy(&original, &owned).unwrap();
    let report = lib.update(crate::UpdateRequest::default()).unwrap();
    assert!(
        report
            .warnings
            .iter()
            .any(|e| e.code == "owned_restore_diverged" && e.message.contains("a.gif"))
    );
    let retained = lib.item_info(&id).unwrap();
    assert!(retained.own_path.is_none());
    assert_eq!(retained.external_path, active.external_path);
    assert_eq!(retained.note, "keep");
    assert!(retained.favorite);
    assert_eq!(retained.tags, vec![tag.id]);
    assert_eq!(
        lib.search(&Default::default(), &Default::default())
            .unwrap()
            .items
            .len(),
        1
    );
    let db = db::read(&lib.root).unwrap();
    let stored: (String, String) = db
        .query_row(
            "SELECT last_own_path,last_own_fingerprint FROM cards WHERE id=?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(stored, (relative, original_hash));
    drop(db);
    let imported = lib.import(crate::ImportRequest {
        sources: vec![external_file.into()],
        ..Default::default()
    });
    assert_eq!(imported.promoted.len(), 1, "{:?}", imported.failed);
    assert_eq!(imported.promoted[0].id, id);
    let db = db::read(&lib.root).unwrap();
    let previous: (Option<String>, Option<String>) = db
        .query_row(
            "SELECT last_own_path,last_own_fingerprint FROM cards WHERE id=?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(previous, (None, None));
    assert!(owned.exists());
    assert!(
        !lib.notifications()
            .unwrap()
            .iter()
            .any(|n| n.kind == "own_restored")
    );
}

#[test]
fn v5_unknown_historical_own_fingerprint_is_not_inferred() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init_with_migrations(&root, &db::MIGRATIONS[..4]).unwrap();
    let file = root.join("media/old.gif");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif"),
        &file,
    )
    .unwrap();
    let (fingerprint, _) =
        identity::stream(&mut identity::open(&file).unwrap(), io::sink(), || Ok(())).unwrap();
    let db = rusqlite::Connection::open(root.join("catalog.sqlite")).unwrap();
    db.execute("INSERT INTO cards(id,name,state,fingerprint,archived_fingerprint,last_own_path,note) VALUES('legacy','old.gif','archived',?1,?1,'media/old.gif','keep')",[fingerprint]).unwrap();
    drop(db);
    drop(lib);
    let migrated = Library::open(&root).unwrap();
    let report = migrated.update(crate::UpdateRequest::default()).unwrap();
    assert!(
        report
            .warnings
            .iter()
            .any(|e| e.code == "owned_restore_unverified")
    );
    let item = migrated.item_info("legacy").unwrap();
    assert_eq!(item.state, "archived");
    assert!(item.own_path.is_none());
    assert_eq!(item.note, "keep");
    let db = db::read(&root).unwrap();
    let stored: Option<String> = db
        .query_row(
            "SELECT last_own_fingerprint FROM cards WHERE id='legacy'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(stored.is_none());
}

#[test]
fn owned_return_preserves_changed_external_card_in_same_scan() {
    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(&area.path().join("library")).unwrap();
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets");
    let original = assets.join("orbit.gif");
    let changed = assets.join("pulse.gif");
    let imported = lib.import(crate::ImportRequest {
        sources: vec![original.clone().into()],
        ..Default::default()
    });
    let id = imported.added[0].id.clone();
    let relative = imported.added[0].own_path.clone();
    let tag = lib.create_tag("keep").unwrap();
    let collection = lib.create_collection("preserve").unwrap();
    lib.update_assignments(
        std::slice::from_ref(&id),
        &crate::AssignmentPatch {
            add_tags: vec![tag.id.clone()],
            add_collections: vec![collection.id.clone()],
            ..Default::default()
        },
    )
    .unwrap();
    lib.edit_item(&id, Some("keep note"), Some(true)).unwrap();

    let original_card = lib.item_info(&id).unwrap();
    let original_hash = original_card.fingerprint.unwrap();
    let owned = lib.root.join(&relative);
    let intent = Intent::Trash(TrashIntent {
        id: id.clone(),
        owned: true,
        original: relative.clone(),
        fingerprint: original_hash.clone(),
        size: original_card.byte_size.unwrap() as u64,
        file_id: [0; 3],
        observed_receipt: None,
        receipt: Some("mock-receipt".into()),
    });
    record(&lib, &intent).unwrap();
    let lib = Library::open(&lib.root).unwrap();
    fs::remove_file(&owned).unwrap();

    let external = area.path().join("external");
    fs::create_dir(&external).unwrap();
    let external_file = external.join("a.gif");
    fs::copy(&original, &external_file).unwrap();
    lib.add_source(&external).unwrap();
    lib.update(crate::UpdateRequest::default()).unwrap();
    let rediscovered = lib.item_info(&id).unwrap();
    assert!(rediscovered.own_path.is_none());
    assert!(rediscovered.external_path.is_some());
    assert_eq!(
        rediscovered.fingerprint.as_deref(),
        Some(original_hash.as_str())
    );

    // Both changes are visible to one update; the catalog still has the old
    // external fingerprint when it first sees the returned owned file.
    fs::copy(&changed, &external_file).unwrap();
    fs::copy(&original, &owned).unwrap();
    let report = lib.update(crate::UpdateRequest::default()).unwrap();
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert!(
        report
            .warnings
            .iter()
            .any(|warning| warning.code == "owned_restore_diverged"),
        "{:?}",
        report.warnings
    );

    let retained = lib.item_info(&id).unwrap();
    let (changed_hash, _) = identity::stream(
        &mut identity::open(&changed).unwrap(),
        io::sink(),
        || Ok(()),
    )
    .unwrap();
    assert_eq!(retained.fingerprint.as_deref(), Some(changed_hash.as_str()));
    assert_eq!(retained.external_path, rediscovered.external_path);
    assert!(retained.own_path.is_none());
    assert_eq!(retained.note, "keep note");
    assert!(retained.favorite);
    assert_eq!(retained.tags, vec![tag.id]);
    assert_eq!(retained.collections, vec![collection.id]);
    assert_eq!(fs::read(&owned).unwrap(), fs::read(&original).unwrap());
    assert_eq!(
        lib.search(&Default::default(), &Default::default())
            .unwrap()
            .items
            .len(),
        1
    );
    let db = db::read(&lib.root).unwrap();
    let history: (String, String) = db
        .query_row(
            "SELECT last_own_path,last_own_fingerprint FROM cards WHERE id=?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(history, (relative, original_hash));
    assert!(
        !lib.notifications()
            .unwrap()
            .iter()
            .any(|notice| notice.kind == "own_restored")
    );
}
