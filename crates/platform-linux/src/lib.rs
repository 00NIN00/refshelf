#![cfg(target_os = "linux")]

mod primitives;
pub use primitives::*;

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
}
