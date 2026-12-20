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
