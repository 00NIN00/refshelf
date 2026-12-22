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
    Security::Cryptography::{
        BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCryptCreateHash, BCryptDestroyHash,
        BCryptFinishHash, BCryptHashData,
    },
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        GetFileInformationByHandle,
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
