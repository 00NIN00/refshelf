use crate::{Error, ErrorCode};
use refshelf_platform_linux as platform;
use std::{
    fs::{self, File},
    io::{self, Seek, Write},
    os::unix::fs::MetadataExt,
    path::Path,
};

pub(crate) fn open(path: &Path) -> Result<File, Error> {
    platform::open_regular(path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            Error::new(
                ErrorCode::SourceUnavailable,
                format!("File is missing: {}", path.display()),
            )
        } else {
            error.into()
        }
    })
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) struct Stamp {
    pub id: [u64; 2],
    pub size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

pub(crate) fn stamp(file: &File) -> io::Result<Stamp> {
    let m = file.metadata()?;
    Ok(Stamp {
        id: [m.dev(), m.ino()],
        size: m.len(),
        modified: (m.mtime(), m.mtime_nsec()),
        changed: (m.ctime(), m.ctime_nsec()),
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
pub(crate) fn stream(
    file: &mut File,
    output: impl Write,
    check_cancel: impl Fn() -> Result<(), Error>,
) -> Result<(String, u64), Error> {
    stream_with_progress(file, output, check_cancel, |_| {})
}
pub(crate) fn stream_with_progress(
    file: &mut File,
    output: impl Write,
    check_cancel: impl Fn() -> Result<(), Error>,
    progress: impl FnMut(u64),
) -> Result<(String, u64), Error> {
    file.rewind()?;
    platform::stream(file, output, check_cancel, progress)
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
    let initial = stamp(&file)?;
    if initial.size == size
        && stream_with_progress(&mut file, io::sink(), || Ok(()), progress)?
            == (fingerprint.to_owned(), size)
    {
        unchanged(path, &file, &initial)?;
        Ok(file)
    } else {
        Err(Error::new(
            ErrorCode::Conflict,
            format!("File bytes differ: {}", path.display()),
        ))
    }
}
pub(crate) fn folder(path: &Path) -> Result<(), Error> {
    platform::directories(path)?;
    Ok(())
}
pub(crate) fn directories(path: &Path) -> Result<Vec<File>, Error> {
    Ok(platform::directories(path)?)
}
pub(crate) fn is_alias(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_symlink()
}
