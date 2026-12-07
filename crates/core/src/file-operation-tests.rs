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
