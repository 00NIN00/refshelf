use std::path::{Path, PathBuf};

pub const SANDBOX_MARKER: &str = ".refshelf-p01-sandbox";

pub fn shell_parsing_name(path: &Path) -> Result<String, String> {
    let name = path.to_str().ok_or("Probe shell name is not Unicode")?;
    if name.contains('\0') {
        return Err("NUL in shell path".into());
    }
    if let Some(unc) = name.strip_prefix(r"\\?\UNC\") {
        Ok(format!(r"\\{unc}"))
    } else {
        Ok(name.strip_prefix(r"\\?\").unwrap_or(name).into())
    }
}

pub fn require_sandbox(root: &Path) -> Result<PathBuf, String> {
    use std::os::windows::fs::MetadataExt;
    let metadata = std::fs::symlink_metadata(root).map_err(|e| e.to_string())?;
    if !metadata.is_dir() || metadata.file_attributes() & 0x400 != 0 {
        return Err("Sandbox must be a real directory, not a reparse point".into());
    }
    if std::fs::read(root.join(SANDBOX_MARKER)).map_err(|e| e.to_string())?
        != b"RefShelf P01 disposable fixtures\n"
    {
        return Err("Explicit disposable sandbox marker required".into());
    }
    root.canonicalize().map_err(|e| e.to_string())
}

pub fn drop_files_bytes(paths: &[PathBuf]) -> Result<Vec<u8>, String> {
    use std::os::windows::ffi::OsStrExt;
    if paths.is_empty() {
        return Err("No files".into());
    }
    let mut bytes = vec![0u8; 20];
    bytes[..4].copy_from_slice(&20u32.to_le_bytes());
    bytes[16..20].copy_from_slice(&1u32.to_le_bytes());
    for path in paths {
        let words: Vec<u16> = path.as_os_str().encode_wide().collect();
        if !path.is_absolute() || words.contains(&0) {
            return Err("Expected absolute file path without NUL".into());
        }
        for word in words.into_iter().chain([0]) {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
    }
    bytes.extend_from_slice(&[0, 0]);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_names_do_not_leak_verbatim_prefix_into_shell_parser() {
        assert_eq!(
            shell_parsing_name(Path::new(r"\\?\C:\probe\file.gif")).unwrap(),
            r"C:\probe\file.gif"
        );
        assert_eq!(
            shell_parsing_name(Path::new(r"\\?\UNC\server\share\file.gif")).unwrap(),
            r"\\server\share\file.gif"
        );
        assert!(shell_parsing_name(Path::new("C:\\bad\0.gif")).is_err());
    }

    #[test]
    fn mutation_requires_explicit_disposable_sandbox() {
        let root = std::env::temp_dir().join(format!("refshelf-p01-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        assert!(require_sandbox(&root).is_err());
        std::fs::write(
            root.join(SANDBOX_MARKER),
            b"RefShelf P01 disposable fixtures\n",
        )
        .unwrap();
        let result = require_sandbox(&root);
        std::fs::remove_file(root.join(SANDBOX_MARKER)).unwrap();
        std::fs::remove_dir(&root).unwrap();
        assert_eq!(
            result.unwrap(),
            std::fs::canonicalize(std::env::temp_dir())
                .unwrap()
                .join(root.file_name().unwrap())
        );
    }

    #[test]
    fn dropfiles_has_wide_header_unicode_and_double_terminator() {
        let paths = [
            PathBuf::from("C:\\probe\\референс 🦉.gif"),
            PathBuf::from("C:\\probe\\video.mp4"),
        ];
        let bytes = drop_files_bytes(&paths).unwrap();
        assert_eq!(u32::from_le_bytes(bytes[..4].try_into().unwrap()), 20);
        assert_eq!(u32::from_le_bytes(bytes[16..20].try_into().unwrap()), 1);
        let words: Vec<u16> = bytes[20..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect();
        assert!(words.ends_with(&[0, 0]));
        let names: Vec<_> = words
            .split(|x| *x == 0)
            .filter(|x| !x.is_empty())
            .map(|x| String::from_utf16(x).unwrap())
            .collect();
        assert_eq!(
            names,
            paths
                .iter()
                .map(|p| p.to_str().unwrap())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn dropfiles_rejects_empty_relative_and_nul_paths() {
        assert!(drop_files_bytes(&[]).is_err());
        assert!(drop_files_bytes(&[PathBuf::from("relative.gif")]).is_err());
        assert!(drop_files_bytes(&[PathBuf::from("C:\\bad\0.gif")]).is_err());
    }
}
