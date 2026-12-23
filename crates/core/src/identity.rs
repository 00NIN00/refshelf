use std::{
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
    ptr,
};

use windows_sys::Win32::{
    Foundation::GENERIC_READ,
    Security::Cryptography::{
        BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCryptCreateHash, BCryptDestroyHash,
        BCryptFinishHash, BCryptHashData,
    },
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAG_WRITE_THROUGH,
        FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileRenameInfo,
        GetDriveTypeW, GetFileInformationByHandle, GetFinalPathNameByHandleW,
        GetVolumeInformationByHandleW, SetFileInformationByHandle, VOLUME_NAME_GUID,
    },
};

use crate::{Error, ErrorCode};

pub(crate) fn open(path: &Path) -> Result<File, Error> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                Error::new(
                    ErrorCode::SourceUnavailable,
                    format!("File is missing: {}", path.display()),
                )
            } else if matches!(error.raw_os_error(), Some(32 | 33)) {
                Error::new(
                    ErrorCode::AccessDenied,
                    format!("File is in use: {}", path.display()),
                )
            } else {
                error.into()
            }
        })?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(Error::new(
            ErrorCode::SourceUnavailable,
            "A regular file is required",
        ));
    }
    Ok(file)
}

pub(crate) fn open_for_recycle(path: &Path) -> Result<File, Error> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(Error::new(
            ErrorCode::SourceUnavailable,
            "A regular file is required",
        ));
    }
    Ok(file)
}

/// Open a verified regular file with DELETE access for an explicit rename only.
/// Denying delete/write sharing prevents another normal opener from replacing
/// this file between hashing and the handle-based rename.
pub(crate) fn open_for_rename(path: &Path) -> Result<File, Error> {
    let file = OpenOptions::new()
        .access_mode(GENERIC_READ | DELETE)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_WRITE_THROUGH)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(Error::new(
            ErrorCode::SourceUnavailable,
            "A regular file is required",
        ));
    }
    Ok(file)
}

/// A read-only second handle must share delete because the first handle has
/// DELETE access; it does not itself request delete or write access.
pub(crate) fn rename_path_matches(path: &Path, file: &File, expected: &Stamp) -> bool {
    stamp(file).is_ok_and(|actual| actual == *expected)
        && open_for_recycle(path)
            .and_then(|current| Ok(stamp(&current)?))
            .is_ok_and(|actual| actual == *expected)
}

fn stable_rename_file_id(filesystem: &str) -> bool {
    // BY_HANDLE_FILE_INFORMATION documents stable 64-bit NTFS IDs; FAT's
    // directory-entry-derived ID can change on rename. ReFS needs 128-bit IDs.
    // Unknown filesystems, including exFAT, are not verified for this protocol.
    filesystem.eq_ignore_ascii_case("NTFS")
}

fn require_ntfs_identity_volume(file: &File, action: &str) -> Result<(), Error> {
    // Query the exact pinned file's volume, never a path that can be redirected.
    let mut name = [0u16; 261];
    // Other outputs are optional. The buffer remains valid for the call.
    if unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(),
            ptr::null_mut(),
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            name.as_mut_ptr(),
            name.len() as u32,
        )
    } == 0
    {
        return Err(Error::new(
            ErrorCode::UnsupportedPlatform,
            format!(
                "Safe Windows {action} requires a verified NTFS volume; volume could not be identified ({}). No file mutation attempted.",
                io::Error::last_os_error()
            ),
        ));
    }
    let filesystem = name
        .iter()
        .position(|&n| n == 0)
        .and_then(|end| String::from_utf16(&name[..end]).ok())
        .filter(|name| !name.is_empty());
    if filesystem.as_deref().is_some_and(stable_rename_file_id) {
        Ok(())
    } else {
        Err(Error::new(
            ErrorCode::UnsupportedPlatform,
            format!(
                "Safe Windows {action} requires NTFS. Detected filesystem: {}. No file mutation attempted.",
                filesystem.as_deref().unwrap_or("unknown")
            ),
        ))
    }
}

pub(crate) fn require_rename_volume(file: &File) -> Result<(), Error> {
    require_ntfs_identity_volume(file, "rename")
}

fn supported_recycle_drive_type(drive_type: u32) -> bool {
    const DRIVE_FIXED: u32 = 3; // documented GetDriveTypeW result
    drive_type == DRIVE_FIXED
}

pub(crate) fn require_recycle_volume(file: &File) -> Result<(), Error> {
    require_ntfs_identity_volume(file, "recycle")?;
    // Resolve the pinned file to its volume GUID rather than trusting a
    // potentially reassigned drive letter. Refuse non-local/unidentified volumes.
    let mut name = vec![0u16; 32768];
    let length = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            name.as_mut_ptr(),
            name.len() as u32,
            VOLUME_NAME_GUID,
        )
    } as usize;
    let reject = || {
        Error::new(
            ErrorCode::UnsupportedPlatform,
            "Windows recycle requires a local NTFS volume reported as fixed by Windows. File was not moved.",
        )
    };
    if length == 0 || length >= name.len() {
        return Err(reject());
    }
    let final_path = String::from_utf16(&name[..length]).map_err(|_| reject())?;
    let rest = final_path.strip_prefix(r"\\?\Volume{").ok_or_else(reject)?;
    let (guid, _) = rest.split_once("}\\").ok_or_else(reject)?;
    let volume: Vec<u16> = format!(r"\\?\Volume{{{guid}}}\")
        .encode_utf16()
        .chain([0])
        .collect();
    // Windows's DRIVE_FIXED classification does not prove a disk is physically
    // non-removable (some USB drives report it). It is only an eligibility gate.
    if !supported_recycle_drive_type(unsafe { GetDriveTypeW(volume.as_ptr()) }) {
        return Err(reject());
    }
    Ok(())
}

/// Publish the already checked object, not whatever might now occupy its path.
/// ReplaceIfExists remains false; parent components are guarded by the caller.
pub(crate) fn rename_noreplace(file: &File, target: &Path) -> Result<(), Error> {
    use std::{
        mem::{offset_of, size_of},
        os::windows::ffi::OsStrExt,
    };
    let filename: Vec<u16> = target.as_os_str().encode_wide().collect();
    let name_bytes = filename.len() * size_of::<u16>();
    let offset = offset_of!(FILE_RENAME_INFO, FileName);
    let bytes = (offset + name_bytes + size_of::<u16>()).max(size_of::<FILE_RENAME_INFO>());
    let length = u32::try_from(bytes)
        .map_err(|_| Error::new(ErrorCode::InvalidName, "Rename path too long"))?;
    let mut buffer = vec![0usize; bytes.div_ceil(size_of::<usize>())];
    // Aligned zeroed storage covers the fixed header and NUL-terminated
    // UTF-16 variable-length name, including any ABI padding.
    let raw = buffer.as_mut_ptr().cast::<u8>();
    unsafe {
        let header = raw.cast::<FILE_RENAME_INFO>();
        (*header).FileNameLength = u32::try_from(name_bytes)
            .map_err(|_| Error::new(ErrorCode::InvalidName, "Rename path too long"))?;
        ptr::copy_nonoverlapping(
            filename.as_ptr(),
            raw.add(offset).cast::<u16>(),
            filename.len(),
        );
        // RootDirectory NULL, absolute path; ReplaceIfExists=false.
        if SetFileInformationByHandle(file.as_raw_handle(), FileRenameInfo, raw.cast(), length) == 0
        {
            return Err(io::Error::last_os_error().into());
        }
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) struct Stamp {
    pub id: [u32; 3],
    pub size: u64,
    modified: u64,
}

pub(crate) fn stamp(file: &File) -> io::Result<Stamp> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // The open handle and writable result remain valid for the call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let join = |high, low| (u64::from(high) << 32) | u64::from(low);
    Ok(Stamp {
        id: [
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ],
        size: join(info.nFileSizeHigh, info.nFileSizeLow),
        modified: join(
            info.ftLastWriteTime.dwHighDateTime,
            info.ftLastWriteTime.dwLowDateTime,
        ),
    })
}

pub(crate) fn unchanged(path: &Path, file: &File, expected: &Stamp) -> Result<(), Error> {
    if stamp(file)? == *expected
        && open(path)
            .and_then(|current| Ok(stamp(&current)?))
            .is_ok_and(|current| current == *expected)
    {
        Ok(())
    } else {
        Err(Error::new(
            ErrorCode::SourceChanged,
            format!("Source changed: {}", path.display()),
        ))
    }
}

struct Hash(BCRYPT_HASH_HANDLE);

impl Drop for Hash {
    fn drop(&mut self) {
        // This struct owns the BCrypt hash handle.
        unsafe { BCryptDestroyHash(self.0) };
    }
}

fn status(result: i32) -> Result<(), Error> {
    if result < 0 {
        Err(Error::new(
            ErrorCode::Storage,
            format!("SHA-256 provider failed ({result:#x})"),
        ))
    } else {
        Ok(())
    }
}

pub(crate) fn stream(
    file: &mut File,
    output: impl Write,
    check_cancel: impl Fn() -> Result<(), Error>,
) -> Result<(String, u64), Error> {
    stream_with_progress(file, output, check_cancel, |_| {})
}

pub(crate) fn stream_with_progress(
    file: &mut File,
    mut output: impl Write,
    check_cancel: impl Fn() -> Result<(), Error>,
    mut progress: impl FnMut(u64),
) -> Result<(String, u64), Error> {
    file.rewind()?;
    let mut handle = ptr::null_mut();
    // CNG allocates the hash object when no object buffer is supplied.
    status(unsafe {
        BCryptCreateHash(
            BCRYPT_SHA256_ALG_HANDLE,
            &mut handle,
            ptr::null_mut(),
            0,
            ptr::null(),
            0,
            0,
        )
    })?;
    let hash = Hash(handle);
    let mut buffer = vec![0; 64 * 1024];
    let mut size = 0;
    loop {
        check_cancel()?;
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        let bytes = &buffer[..read];
        output.write_all(bytes)?;
        // The entire buffer fits into CNG's length parameter.
        status(unsafe { BCryptHashData(hash.0, bytes.as_ptr(), read as u32, 0) })?;
        size += read as u64;
        progress(size);
    }
    let mut digest = [0; 32];
    // SHA-256 writes exactly 32 bytes into the result.
    status(unsafe { BCryptFinishHash(hash.0, digest.as_mut_ptr(), digest.len() as u32, 0) })?;
    let mut fingerprint = String::with_capacity(64);
    for byte in digest {
        write!(fingerprint, "{byte:02x}").expect("String writes cannot fail");
    }
    Ok((fingerprint, size))
}

pub(crate) fn verify(path: &Path, fingerprint: &str, size: u64) -> Result<File, Error> {
    verify_with_progress(path, fingerprint, size, |_| {})
}

pub(crate) fn verify_with_progress(
    path: &Path,
    fingerprint: &str,
    size: u64,
    progress: impl FnMut(u64),
) -> Result<File, Error> {
    let mut file = open(path)?;
    if file.metadata()?.len() == size
        && stream_with_progress(&mut file, io::sink(), || Ok(()), progress)?
            == (fingerprint.to_owned(), size)
    {
        Ok(file)
    } else {
        Err(Error::new(
            ErrorCode::Conflict,
            format!("File bytes differ: {}", path.display()),
        ))
    }
}

pub(crate) fn folder(path: &Path) -> Result<(), Error> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_dir() && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
        Ok(())
    } else {
        Err(Error::new(
            ErrorCode::Storage,
            format!("Expected a regular directory: {}", path.display()),
        ))
    }
}

/// Pin every directory component without sharing delete, so it cannot be
/// replaced with a junction while a caller checks or opens a descendant.
pub(crate) fn directories(path: &Path) -> Result<Vec<File>, Error> {
    use std::path::{Component, PathBuf};
    let mut current = PathBuf::new();
    let mut guards = Vec::new();
    for component in path.components() {
        current.push(component.as_os_str());
        match component {
            Component::Prefix(_) | Component::RootDir => continue,
            Component::Normal(_) => {}
            _ => {
                return Err(Error::new(
                    ErrorCode::InvalidDestination,
                    "Invalid directory component",
                ));
            }
        }
        let handle = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&current)?;
        let metadata = handle.metadata()?;
        if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(Error::new(
                ErrorCode::InvalidDestination,
                format!("Not a regular directory: {}", current.display()),
            ));
        }
        guards.push(handle);
    }
    Ok(guards)
}

#[cfg(test)]
mod directory_guard_tests {
    use super::*;
    #[test]
    fn guarded_directory_cannot_be_renamed_during_use() {
        let area = tempfile::tempdir().unwrap();
        let source = area.path().join("source");
        fs::create_dir(&source).unwrap();
        let guard = directories(&source).unwrap();
        assert!(fs::rename(&source, area.path().join("replacement")).is_err());
        drop(guard);
        fs::rename(&source, area.path().join("replacement")).unwrap();
    }
}

#[cfg(test)]
mod rename_filesystem_tests {
    use super::*;
    #[test]
    fn stable_rename_identity_policy_accepts_only_ntfs() {
        for name in ["NTFS", "ntfs", "NtFs"] {
            assert!(stable_rename_file_id(name), "{name}");
        }
        for name in [
            "FAT", "FAT32", "exFAT", "ReFS", "UDF", "CDFS", "", "NTFS ", "UNKNOWN",
        ] {
            assert!(!stable_rename_file_id(name), "{name}");
        }
    }
}

#[cfg(test)]
mod recycle_volume_policy_tests {
    use super::*;
    #[test]
    fn only_windows_classified_fixed_drive_is_eligible_for_recycle() {
        assert!(supported_recycle_drive_type(3));
        for other in [0, 1, 2, 4, 5, 6, 7, u32::MAX] {
            assert!(!supported_recycle_drive_type(other), "{other}");
        }
    }
}
