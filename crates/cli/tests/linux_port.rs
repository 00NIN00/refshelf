#![cfg(target_os = "linux")]
use refshelf_core::{ImportRequest, Library, UpdateRequest};
use serde_json::Value;
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif")
}
fn cli(args: &[&std::ffi::OsStr], exit: i32) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_refshelf"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}
#[test]
fn cli_import_preserves_original_and_deduplicates() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    let source = area.path().join("Сова 🦉.gif");
    fs::copy(fixture(), &source).unwrap();
    let original = fs::read(&source).unwrap();
    let args = [
        "import".as_ref(),
        root.as_os_str(),
        source.as_os_str(),
        "--json".as_ref(),
    ];
    let report = cli(&args, 0);
    let id = report["added"][0]["id"].as_str().unwrap();
    let item = lib.item_info(id).unwrap();
    assert_eq!(item.media_type.as_deref(), Some("gif"));
    assert_eq!(
        fs::read(root.join(item.own_path.unwrap())).unwrap(),
        original
    );
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(cli(&args, 0)["duplicate"][0]["id"], id);
    let exported = lib.resolve_export(&[id.to_owned()], None).unwrap();
    assert_eq!(exported.files.len(), 1);
    assert!(exported.failed.is_empty());
    assert_eq!(fs::read(&exported.files[0].path).unwrap(), original);
}
#[test]
fn source_index_does_not_copy_or_mutate_and_is_case_sensitive() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    let source = area.path().join("Media");
    let other = area.path().join("media");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&other).unwrap();
    let original = source.join("file.gif");
    fs::copy(fixture(), &original).unwrap();
    let before = fs::read(&original).unwrap();
    let first = lib.add_source(&source).unwrap();
    let second = lib.add_source(&other).unwrap();
    assert_ne!(first.id, second.id);
    let report = lib.update(UpdateRequest::default()).unwrap();
    assert_eq!(report.added, 1, "{:?}", report.failures);
    assert!(report.failures.is_empty());
    let card = lib
        .search(&Default::default(), &Default::default())
        .unwrap()
        .items
        .remove(0);
    assert_eq!(fs::read(&original).unwrap(), before);
    assert_eq!(fs::read_dir(root.join("media")).unwrap().count(), 0);
    assert!(lib.item_info(&card.id).unwrap().own_path.is_none());
}
#[test]
fn truncated_and_symlink_files_are_rejected_without_catalog_changes() {
    let area = tempfile::tempdir().unwrap();
    let root = area.path().join("library");
    let lib = Library::init(&root).unwrap();
    let real = area.path().join("real.gif");
    fs::copy(fixture(), &real).unwrap();
    let alias = area.path().join("alias.gif");
    symlink(&real, &alias).unwrap();
    let bad = area.path().join("bad.gif");
    let mut bytes = fs::read(&real).unwrap();
    bytes.truncate(bytes.len() / 2);
    fs::write(&bad, &bytes).unwrap();
    let r = lib.import(ImportRequest {
        sources: vec![alias.into(), bad.into()],
        ..Default::default()
    });
    assert_eq!(r.added.len(), 0);
    assert_eq!(r.failed.len(), 2);
    assert_eq!(fs::read_dir(root.join("media")).unwrap().count(), 0);
    assert_eq!(lib.info().unwrap().catalog_revision, 0);
}
