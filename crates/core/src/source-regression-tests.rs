use crate::{Library, UpdateRequest};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../work/assets")
        .join(name)
}
fn scan(lib: &Library) {
    let r = lib.update(UpdateRequest::default()).unwrap();
    assert!(r.failures.is_empty(), "{:?}", r.failures);
}
fn cards(lib: &Library) -> Vec<crate::ItemInfo> {
    lib.search(&Default::default(), &Default::default())
        .unwrap()
        .items
}

#[test]
fn changed_content_at_archived_path_never_revives_old_markup() {
    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(&area.path().join("library")).unwrap();
    let root = area.path().join("source");
    fs::create_dir(&root).unwrap();
    let file = root.join("a.gif");
    fs::copy(fixture("orbit.gif"), &file).unwrap();
    lib.add_source(&root).unwrap();
    scan(&lib);
    let id = cards(&lib).remove(0).id;
    lib.edit_item(&id, Some("old note"), Some(true)).unwrap();
    fs::remove_file(&file).unwrap();
    scan(&lib);
    assert!(lib.cleanup_missing(std::slice::from_ref(&id)).unwrap()[0].archived);
    fs::copy(fixture("pulse.gif"), &file).unwrap();
    scan(&lib);
    let active = cards(&lib);
    assert_eq!(active.len(), 1);
    assert_ne!(active[0].id, id);
    assert_ne!(active[0].note, "old note");
    let archived = lib.item_info(&id).unwrap();
    assert_eq!(archived.state, "archived");
    assert_eq!(archived.note, "old note");
    assert!(archived.favorite);
    assert!(
        !lib.notifications()
            .unwrap()
            .iter()
            .any(|n| n.card_id.as_deref() == Some(&id) && n.kind == "rediscovered")
    );
}

#[test]
fn rename_then_remove_source_switches_without_ghost_alternate() {
    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(&area.path().join("library")).unwrap();
    let a = area.path().join("a");
    let b = area.path().join("b");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    fs::copy(fixture("orbit.gif"), a.join("a.gif")).unwrap();
    fs::copy(fixture("orbit.gif"), b.join("b.gif")).unwrap();
    let sa = lib.add_source(&a).unwrap();
    let sb = lib.add_source(&b).unwrap();
    scan(&lib);
    let item = cards(&lib).remove(0);
    let old = item.external_path.as_deref().unwrap();
    let source = if old.ends_with("a.gif") { sa } else { sb };
    let renamed = lib.rename(&item.id, "new-name").unwrap();
    assert!(!renamed.alternate_paths.iter().any(|p| p == old));
    lib.remove_source(&source.id).unwrap();
    let result = lib.item_info(&item.id).unwrap();
    assert_eq!(result.state, "available");
    assert_ne!(result.external_path, renamed.external_path);
    assert!(result.alternate_paths.is_empty());
}

#[test]
fn cleanup_reason_survives_source_removal_and_readd() {
    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(&area.path().join("library")).unwrap();
    let root = area.path().join("source");
    fs::create_dir(&root).unwrap();
    let file = root.join("a.gif");
    fs::copy(fixture("orbit.gif"), &file).unwrap();
    let source = lib.add_source(&root).unwrap();
    scan(&lib);
    let id = cards(&lib).remove(0).id;
    fs::remove_file(&file).unwrap();
    scan(&lib);
    assert!(lib.cleanup_missing(std::slice::from_ref(&id)).unwrap()[0].archived);
    lib.remove_source(&source.id).unwrap();
    lib.add_source(&root).unwrap();
    fs::copy(fixture("orbit.gif"), &file).unwrap();
    scan(&lib);
    assert_eq!(cards(&lib)[0].id, id);
    let notifications = lib.notifications().unwrap();
    assert!(
        notifications
            .iter()
            .any(|n| n.card_id.as_deref() == Some(&id) && n.kind == "rediscovered")
    );
    assert!(
        !notifications
            .iter()
            .any(|n| n.card_id.as_deref() == Some(&id) && n.kind == "source_readded")
    );
}

#[test]
fn cleanup_then_global_deletions_do_not_resurrect_links_on_return() {
    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(&area.path().join("library")).unwrap();
    let root = area.path().join("source");
    fs::create_dir(&root).unwrap();
    let file = root.join("a.gif");
    fs::copy(fixture("orbit.gif"), &file).unwrap();
    lib.add_source(&root).unwrap();
    scan(&lib);
    let id = cards(&lib).remove(0).id;
    let deleted = lib.create_tag("delete").unwrap();
    let keep = lib.create_tag("keep").unwrap();
    let group = lib.create_collection("group").unwrap();
    lib.update_assignments(
        std::slice::from_ref(&id),
        &crate::AssignmentPatch {
            add_tags: vec![deleted.id.clone(), keep.id.clone()],
            add_collections: vec![group.id.clone()],
            ..Default::default()
        },
    )
    .unwrap();
    lib.edit_item(&id, Some("keep note"), Some(true)).unwrap();
    fs::remove_file(&file).unwrap();
    scan(&lib);
    assert!(lib.cleanup_missing(std::slice::from_ref(&id)).unwrap()[0].archived);
    lib.delete_tag(&deleted.id).unwrap();
    lib.delete_collection(&group.id).unwrap();
    fs::copy(fixture("orbit.gif"), &file).unwrap();
    scan(&lib);
    let restored = lib.item_info(&id).unwrap();
    assert_eq!(restored.state, "available");
    assert_eq!(restored.tags, vec![keep.id]);
    assert!(restored.collections.is_empty());
    assert_eq!(restored.note, "keep note");
    assert!(restored.favorite);
}

#[test]
fn explicit_rename_refuses_replaced_source_ancestor_junction() {
    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(&area.path().join("library")).unwrap();
    let root = area.path().join("source");
    let sub = root.join("sub");
    let saved = root.join("sub-original");
    let outside = area.path().join("outside");
    fs::create_dir_all(&sub).unwrap();
    fs::create_dir(&outside).unwrap();
    let original = fs::read(fixture("orbit.gif")).unwrap();
    fs::write(sub.join("photo.gif"), &original).unwrap();
    fs::write(outside.join("photo.gif"), &original).unwrap();
    lib.add_source(&root).unwrap();
    scan(&lib);
    let id = cards(&lib).remove(0).id;
    fs::rename(&sub, &saved).unwrap();
    let result = std::process::Command::new("cmd.exe")
        .args(["/D", "/C", "mklink", "/J"])
        .arg(&sub)
        .arg(&outside)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );

    let result = lib.rename(&id, "wrong-file");
    // Remove only the test junction before assertions; never recurse through it.
    fs::remove_dir(&sub).unwrap();
    assert!(
        result.is_err(),
        "rename must reject substituted source ancestors"
    );
    assert_eq!(fs::read(saved.join("photo.gif")).unwrap(), original);
    assert_eq!(fs::read(outside.join("photo.gif")).unwrap(), original);
    assert!(!saved.join("wrong-file.gif").exists());
    assert!(!outside.join("wrong-file.gif").exists());
    assert_eq!(lib.item_info(&id).unwrap().name, "photo.gif");
}

#[test]
fn explicit_rename_refuses_replaced_source_file_even_if_bytes_match() {
    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(&area.path().join("library")).unwrap();
    let root = area.path().join("source");
    fs::create_dir(&root).unwrap();
    let photo = root.join("photo.gif");
    let original = fs::read(fixture("orbit.gif")).unwrap();
    fs::write(&photo, &original).unwrap();
    lib.add_source(&root).unwrap();
    scan(&lib);
    let id = cards(&lib).remove(0).id;
    let saved = root.join("old-photo.gif");
    fs::rename(&photo, &saved).unwrap();
    fs::write(&photo, &original).unwrap();
    assert!(lib.rename(&id, "wrong-file").is_err());
    assert_eq!(fs::read(&saved).unwrap(), original);
    assert_eq!(fs::read(&photo).unwrap(), original);
    assert!(!root.join("wrong-file.gif").exists());
}

#[test]
fn explicit_rename_keeps_collision_and_supports_case_only_change() {
    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(&area.path().join("library")).unwrap();
    let root = area.path().join("source");
    fs::create_dir(&root).unwrap();
    let original = fs::read(fixture("orbit.gif")).unwrap();
    let neighbor = fs::read(fixture("pulse.gif")).unwrap();
    fs::write(root.join("photo.gif"), &original).unwrap();
    fs::write(root.join("other.gif"), &neighbor).unwrap();
    lib.add_source(&root).unwrap();
    scan(&lib);
    let id = cards(&lib)
        .into_iter()
        .find(|c| c.name == "photo.gif")
        .unwrap()
        .id;
    assert!(lib.rename(&id, "other").is_err());
    assert_eq!(fs::read(root.join("photo.gif")).unwrap(), original);
    assert_eq!(fs::read(root.join("other.gif")).unwrap(), neighbor);
    assert_eq!(lib.rename(&id, "PHOTO").unwrap().name, "PHOTO.gif");
    assert!(
        fs::read_dir(&root)
            .unwrap()
            .any(|e| e.unwrap().file_name() == "PHOTO.gif")
    );
    assert_eq!(fs::read(root.join("PHOTO.gif")).unwrap(), original);
    assert_eq!(fs::read(root.join("other.gif")).unwrap(), neighbor);
}

#[test]
fn import_index_and_read_only_media_operations_preserve_all_source_paths_and_bytes() {
    use std::{collections::BTreeMap, io, sync::atomic::AtomicBool};
    fn snapshot(root: &Path) -> BTreeMap<PathBuf, Option<(String, u64)>> {
        fn walk(root: &Path, path: &Path, seen: &mut BTreeMap<PathBuf, Option<(String, u64)>>) {
            let metadata = fs::symlink_metadata(path).unwrap();
            assert!(!metadata.file_type().is_symlink());
            let rel = path.strip_prefix(root).unwrap().to_owned();
            if metadata.is_dir() {
                seen.insert(rel, None);
                for entry in fs::read_dir(path).unwrap() {
                    walk(root, &entry.unwrap().path(), seen);
                }
            } else {
                let mut file = crate::identity::open(path).unwrap();
                let hash = crate::identity::stream(&mut file, io::sink(), || Ok(())).unwrap();
                seen.insert(rel, Some(hash));
            }
        }
        let mut result = BTreeMap::new();
        walk(root, root, &mut result);
        result
    }

    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(&area.path().join("library")).unwrap();
    let inputs = area.path().join("inputs");
    let source = inputs.join("source");
    let neighbor = inputs.join("other-files");
    fs::create_dir_all(source.join("sub")).unwrap();
    fs::create_dir(&neighbor).unwrap();
    let copy = source.join("copy.gif");
    let external = source.join("sub").join("linked.gif");
    let invalid = source.join("broken.gif");
    fs::copy(fixture("orbit.gif"), &copy).unwrap();
    fs::copy(fixture("pulse.gif"), &external).unwrap();
    fs::write(&invalid, b"not an image").unwrap();
    fs::write(source.join("document.txt"), b"unrelated file").unwrap();
    fs::write(neighbor.join("other.gif"), b"outside sentinel").unwrap();
    fs::write(neighbor.join("private.txt"), b"outside unrelated").unwrap();
    let initial = snapshot(&inputs);
    let unchanged = || assert_eq!(snapshot(&inputs), initial);
    let import = |path: &Path| {
        lib.import(crate::ImportRequest {
            sources: vec![path.to_owned().into()],
            ..Default::default()
        })
    };

    let added = import(&copy);
    assert_eq!(added.added.len(), 1);
    assert_eq!(
        fs::read(lib.root.join(&added.added[0].own_path)).unwrap(),
        fs::read(&copy).unwrap()
    );
    unchanged();
    assert_eq!(import(&copy).duplicate.len(), 1);
    assert_eq!(import(&invalid).failed.len(), 1);
    unchanged();
    let flag = AtomicBool::new(true);
    assert_eq!(
        lib.import(crate::ImportRequest {
            sources: vec![external.clone().into()],
            cancel: Some(&flag),
            ..Default::default()
        })
        .failed
        .len(),
        1
    );
    unchanged();

    let connected = lib.add_source(&source).unwrap();
    let result = lib.update(UpdateRequest::default()).unwrap();
    assert_eq!(result.failures.len(), 1, "{:?}", result.failures);
    unchanged();
    let item = cards(&lib)
        .into_iter()
        .find(|c| c.name == "linked.gif")
        .unwrap();
    let preview = lib.item_preview_info(&item.id).unwrap();
    let path = PathBuf::from(preview.external_path.unwrap());
    assert_eq!(fs::read(&path).unwrap(), fs::read(&external).unwrap());
    // Shell thumbnail providers can be absent on Windows CI. Exercise the
    // request even when the OS provider declines; byte preservation is required either way.
    let _ = crate::exchange_native::thumbnail_png(&serde_json::json!({
        "path": path, "size": 128
    }));
    let exported = lib
        .resolve_export(std::slice::from_ref(&item.id), None)
        .unwrap();
    assert_eq!(exported.files.len(), 1);
    assert_eq!(
        fs::read(&exported.files[0].path).unwrap(),
        fs::read(&external).unwrap()
    );
    drop(exported);
    unchanged();

    assert_eq!(
        lib.update(UpdateRequest::default()).unwrap().failures.len(),
        1
    );
    unchanged();
    lib.remove_source(&connected.id).unwrap();
    unchanged();
    lib.add_source(&source).unwrap();
    assert_eq!(
        lib.update(UpdateRequest::default()).unwrap().failures.len(),
        1
    );
    unchanged();
    let promoted = import(&external);
    assert_eq!(promoted.promoted.len(), 1);
    assert_eq!(
        fs::read(lib.root.join(&promoted.promoted[0].own_path)).unwrap(),
        fs::read(&external).unwrap()
    );
    unchanged();
    assert_eq!(import(&external).duplicate.len(), 1);
    unchanged();
}

#[test]
fn rename_recovery_refuses_same_bytes_at_replaced_destination() {
    let area = tempfile::tempdir().unwrap();
    let lib = Library::init(&area.path().join("library")).unwrap();
    let root = area.path().join("source");
    fs::create_dir(&root).unwrap();
    let photo = root.join("photo.gif");
    let new = root.join("renamed.gif");
    let saved = root.join("preserved.gif");
    let bytes = fs::read(fixture("orbit.gif")).unwrap();
    fs::write(&photo, &bytes).unwrap();
    lib.add_source(&root).unwrap();
    scan(&lib);
    let card = cards(&lib).remove(0);
    let old = PathBuf::from(card.external_path.unwrap());
    let file = crate::identity::open(&old).unwrap();
    let stamp = crate::identity::stamp(&file).unwrap();
    drop(file);
    let target = old.with_file_name("renamed.gif");
    let intent = serde_json::json!({"Rename": {
        "id": card.id, "owned": false, "original": old, "target": target,
        "name": "renamed.gif", "fingerprint": card.fingerprint.unwrap(),
        "size": stamp.size, "file_id": stamp.id
    }});
    let connection = crate::db::write(&lib.root, &lib.id).unwrap();
    connection
        .execute(
            "INSERT INTO pending_file_operation VALUES(1, ?1)",
            [intent.to_string()],
        )
        .unwrap();
    drop(connection);
    fs::rename(&photo, &saved).unwrap();
    fs::write(&new, &bytes).unwrap();
    assert!(
        Library::open(&lib.root).is_err(),
        "pending rename cannot be finalized using replacement bytes"
    );
    assert_eq!(fs::read(&new).unwrap(), bytes);
    assert_eq!(fs::read(&saved).unwrap(), bytes);
}
