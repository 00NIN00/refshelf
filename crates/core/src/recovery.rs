use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufReader, Read, Seek, SeekFrom},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
};

use windows_sys::Win32::{
    Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION},
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
        GetFileInformationByHandle, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    },
};

use super::{Library, LibraryInfo, MANIFEST, root};
use crate::{Error, ErrorCode, db};

const JOURNAL: &str = "catalog.sqlite-journal";
const JOURNAL_MAGIC: [u8; 8] = [0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7];

pub(super) fn recover(source: &Path, destination: &Path) -> Result<LibraryInfo, Error> {
    let source = root(source)?;
    let source_folder = guard(&source, true)?;
    let source_id = file_id(&source_folder)?;
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| valid_destination_name(name))
        .ok_or_else(|| {
            Error::new(
                ErrorCode::InvalidDestination,
                "Recovery requires a valid Windows folder name",
            )
        })?;
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty());
    let parent = root(parent.unwrap_or_else(|| Path::new(".")))?;
    let _parent_guard = guard(&parent, true)?;
    for folder in parent.ancestors() {
        if folder.has_root() && file_id(&guard(folder, true)?)? == source_id {
            return Err(Error::new(
                ErrorCode::InvalidDestination,
                "Recovery destination must be outside the source library",
            ));
        }
    }
    let destination = parent.join(name);
    require_absent(
        &destination,
        ErrorCode::AlreadyExists,
        "Recovery destination already exists",
    )?;

    // Windows sharing rules exclude existing and new SQLite writers for the entire copy.
    let mut catalog = guard(&source.join(db::CATALOG), false)?;
    let mut manifest = guard(&source.join(MANIFEST), false)?;
    let original = Library::from_manifest(&source)?;
    for sidecar in ["catalog.sqlite-wal", "catalog.sqlite-shm"] {
        require_absent(
            &source.join(sidecar),
            ErrorCode::UnsupportedSchema,
            "Recovery only supports SQLite DELETE journals",
        )?;
    }
    let mut journal = match guard(&source.join(JOURNAL), false) {
        Ok(file) => Some(file),
        Err(error) if error.code() == ErrorCode::NotFound => None,
        Err(error) => return Err(error),
    };

    let stage = tempfile::Builder::new()
        .prefix(".refshelf-recovery-")
        .tempdir_in(&parent)?;
    let copy = Library {
        root: stage.path().to_path_buf(),
        id: original.id,
        writable: false,
    };
    copy_file(&mut catalog, &copy.root.join(db::CATALOG))?;
    if let Some(journal) = &mut journal {
        copy_file(journal, &copy.root.join(JOURNAL))?;
    }
    match copy.check() {
        Err(error) if error.code() == ErrorCode::RecoveryRequired => {}
        Err(error) => return Err(error),
        Ok(_) => {
            return Err(Error::new(
                ErrorCode::NoRecoveryNeeded,
                "Catalog has no hot SQLite journal",
            ));
        }
    }

    validate_journal(&copy.root.join(JOURNAL), catalog.metadata()?.len())?;
    db::rollback_copy(&copy.root, &copy.id)?;
    copy_tree(&source, &copy.root, 0)?;
    copy_file(&mut manifest, &copy.root.join(MANIFEST))?;
    require_absent(
        &copy.root.join(JOURNAL),
        ErrorCode::InvalidCatalog,
        "Recovery copy still contains a rollback journal",
    )?;
    let info = Library::open_read_only(stage.path())?.check()?;
    publish(stage.path(), &destination)?;
    let _ = stage.keep();
    Ok(info)
}

pub(crate) fn valid_destination_name(name: &str) -> bool {
    if name.is_empty()
        || name.eq_ignore_ascii_case("CONIN$")
        || name.eq_ignore_ascii_case("CONOUT$")
        || name.ends_with([' ', '.'])
        || name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        || name.bytes().any(|byte| byte < b' ')
    {
        return false;
    }

    // Extended Win32 paths can create names that ordinary CLI paths resolve as devices.
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !port.is_some_and(|number| {
            matches!(
                number,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

fn guard(path: &Path, directory: bool) -> Result<File, Error> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | if directory { FILE_SHARE_WRITE } else { 0 })
        .custom_flags(
            FILE_FLAG_OPEN_REPARSE_POINT
                | if directory {
                    FILE_FLAG_BACKUP_SEMANTICS
                } else {
                    0
                },
        )
        .open(path)
        .map_err(|error| match error.raw_os_error().map(|code| code as u32) {
            Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION) => Error::new(
                ErrorCode::Busy,
                format!("Close files in the recovery folders: {}", path.display()),
            ),
            _ if error.kind() == io::ErrorKind::NotFound => Error::new(
                ErrorCode::NotFound,
                format!("Recovery path is missing: {}", path.display()),
            ),
            _ => error.into(),
        })?;
    let metadata = file.metadata()?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || if directory {
            !metadata.is_dir()
        } else {
            !metadata.is_file()
        }
    {
        return Err(Error::new(
            ErrorCode::Storage,
            format!(
                "Recovery requires regular directories and files: {}",
                path.display()
            ),
        ));
    }
    Ok(file)
}

fn file_id(file: &File) -> io::Result<(u32, u32, u32)> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The file handle stays open and info is writable.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}

fn require_absent(path: &Path, code: ErrorCode, message: &str) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(Error::new(code, message)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn copy_file(file: &mut File, destination: &Path) -> io::Result<()> {
    let mut destination = File::create_new(destination)?;
    io::copy(file, &mut destination)?;
    destination.sync_all()
}

fn copy_tree(source: &Path, destination: &Path, depth: usize) -> Result<(), Error> {
    // shortcut: bound traversal depth to keep recovery's stack and open directory handles finite.
    if depth > 128 {
        return Err(Error::new(
            ErrorCode::Storage,
            "Recovery folder nesting exceeds 128 levels",
        ));
    }
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        if depth == 0
            && [db::CATALOG, JOURNAL, MANIFEST]
                .into_iter()
                .any(|managed| name.eq_ignore_ascii_case(managed))
        {
            continue;
        }
        let source = entry.path();
        let destination = destination.join(name);
        if entry.file_type()?.is_dir() {
            let _folder = guard(&source, true)?;
            fs::create_dir(&destination)?;
            copy_tree(&source, &destination, depth + 1)?;
        } else {
            copy_file(&mut guard(&source, false)?, &destination)?;
        }
    }
    Ok(())
}

pub(crate) fn publish(stage: &Path, destination: &Path) -> Result<(), Error> {
    let wide = |path: &Path| {
        path.as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    let stage = wide(stage);
    let name = wide(destination);
    // Both paths are NUL-terminated. Omit MOVEFILE_REPLACE_EXISTING to reject a racing destination.
    if unsafe { MoveFileExW(stage.as_ptr(), name.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
        let error = io::Error::last_os_error();
        require_absent(
            destination,
            ErrorCode::AlreadyExists,
            "Recovery destination already exists",
        )?;
        return Err(error.into());
    }
    Ok(())
}

fn validate_journal(path: &Path, catalog_size: u64) -> Result<(), Error> {
    let invalid = || {
        Error::new(
            ErrorCode::InvalidCatalog,
            "Invalid or unsupported SQLite rollback journal",
        )
    };
    let file = File::open(path)?;
    let length = file.metadata()?.len();
    if length <= 512 {
        return Err(invalid());
    }
    let mut input = BufReader::new(file);
    input.seek(SeekFrom::End(-8))?;
    let mut magic = [0; 8];
    input.read_exact(&mut magic)?;
    // The same magic in a footer can point SQLite to a super-journal outside the copy.
    if magic == JOURNAL_MAGIC {
        return Err(invalid());
    }

    let field = |data: &[u8]| u32::from_be_bytes(data.try_into().unwrap());
    let mut header = [0; 28];
    input.rewind()?;
    input.read_exact(&mut header)?;
    let pages = field(&header[16..20]);
    let sector = u64::from(field(&header[20..24]));
    let page_size = field(&header[24..28]) as usize;
    if !(32..=65536).contains(&sector)
        || !sector.is_power_of_two()
        || !(512..=65536).contains(&page_size)
        || !page_size.is_power_of_two()
        || u64::from(pages) * page_size as u64 > catalog_size.saturating_add(length)
    {
        return Err(invalid());
    }

    // SQLite can silently stop at a bad synced record. Validate synced records before playback.
    let mut page = vec![0; page_size + 8];
    let mut offset = 0;
    let mut restored = false;
    while offset + sector <= length {
        input.seek(SeekFrom::Start(offset))?;
        input.read_exact(&mut header)?;
        if header[..8] == [0; 8] && restored {
            break; // An unsynced tail is ignored by SQLite after a crash.
        }
        let count = u64::from(field(&header[8..12]));
        let end = offset + sector + count * page.len() as u64;
        if header[..8] != JOURNAL_MAGIC || field(&header[16..20]) != pages || end > length {
            return Err(invalid());
        }
        input.seek(SeekFrom::Start(offset + sector))?;
        for _ in 0..count {
            input.read_exact(&mut page)?;
            let number = field(&page[..4]);
            let mut checksum = field(&header[12..16]);
            for index in (1..=page_size - 200).rev().step_by(200) {
                checksum = checksum.wrapping_add(u32::from(page[index + 4]));
            }
            if number == 0
                || number > pages
                || number == 1 + 0x4000_0000 / page_size as u32
                || checksum != field(&page[page.len() - 4..])
            {
                return Err(invalid());
            }
            restored = true;
        }
        offset = end.div_ceil(sector) * sector;
    }
    if !restored {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_refuses_a_directory_created_after_preflight() {
        let area = tempfile::tempdir().unwrap();
        let stage = area.path().join("stage");
        let destination = area.path().join("destination");
        fs::create_dir(&stage).unwrap();
        require_absent(&destination, ErrorCode::AlreadyExists, "exists").unwrap();
        fs::create_dir(&destination).unwrap();

        let error = publish(&stage, &destination).unwrap_err();
        assert_eq!(error.code(), ErrorCode::AlreadyExists);
        assert!(stage.is_dir());
        assert!(destination.is_dir());
    }
}
