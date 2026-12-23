#![cfg(target_os = "linux")]

mod primitives;
pub use primitives::*;
mod snapshot;
pub use snapshot::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Cursor, os::unix::fs::symlink};
    #[test]
    fn rejects_symlink_components_and_special_files() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().canonicalize().unwrap();
        fs::create_dir(root.join("real")).unwrap();
        fs::write(root.join("real/file"), b"abc").unwrap();
        symlink(root.join("real"), root.join("alias")).unwrap();
        symlink(root.join("real/file"), root.join("file-alias")).unwrap();
        assert!(open_regular(&root.join("alias/file")).is_err());
        assert!(open_regular(&root.join("file-alias")).is_err());
        assert!(open_regular(&root.join("real")).is_err());
        assert!(open_regular(&root.join("real/file")).is_ok());
    }
    #[test]
    fn digest_is_the_same_sha256_as_windows_and_leaves_original() {
        let mut output = Vec::new();
        let mut progress = Vec::new();
        let (digest, size) = stream(
            &mut Cursor::new(b"abc"),
            &mut output,
            || Ok::<(), std::io::Error>(()),
            |n| progress.push(n),
        )
        .unwrap();
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(size, 3);
        assert_eq!(output, b"abc");
        assert_eq!(progress, vec![3]);
    }
    #[test]
    fn publication_never_overwrites_existing_destination() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().canonicalize().unwrap();
        let first = root.join("source");
        let target = root.join("target");
        fs::write(&first, b"new").unwrap();
        fs::write(&target, b"old").unwrap();
        assert!(publish_noreplace(&first, &target).is_err());
        assert_eq!(fs::read(&first).unwrap(), b"new");
        assert_eq!(fs::read(&target).unwrap(), b"old");
    }

    #[test]
    fn held_directory_writes_never_follow_parent_replacement() {
        let area = tempfile::tempdir().unwrap();
        let root = area.path().canonicalize().unwrap();
        let original = root.join("original");
        let held = root.join("held");
        let outside = root.join("outside");
        fs::create_dir(&original).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("existing"), b"keep").unwrap();
        let parent = directories(&original).unwrap().pop().unwrap();
        fs::rename(&original, &held).unwrap();
        symlink(&outside, &original).unwrap();
        use std::io::Write;
        create_new_at(&parent, "stage".as_ref())
            .unwrap()
            .write_all(b"stage")
            .unwrap();
        let target = create_directory_at(&parent, "target".as_ref()).unwrap();
        publish_noreplace_at(&parent, "stage".as_ref(), &target, "published".as_ref()).unwrap();
        assert_eq!(fs::read(held.join("target/published")).unwrap(), b"stage");
        assert_eq!(fs::read(outside.join("existing")).unwrap(), b"keep");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        assert!(create_new_at(&parent, "../escape".as_ref()).is_err());
    }
}
