//! Linux-only, descriptor-relative operations. Never follow a symlink component.
use sha2::{Digest, Sha256};
use std::{
    ffi::{CString, OsStr},
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    },
    path::{Component, Path},
};

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "Expected an absolute regular path",
    )
}
fn c_name(name: &OsStr) -> io::Result<CString> {
    CString::new(name.as_bytes()).map_err(|_| invalid())
}
fn at(parent: &File, name: &OsStr, flags: i32) -> io::Result<File> {
    let name = c_name(name)?;
    // The parent descriptor is live, name NUL-terminated, and we take ownership of the new fd.
    let fd = unsafe { libc::openat(parent.as_raw_fd(), name.as_ptr(), flags) };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { File::from_raw_fd(fd) })
    }
}

/// Open each component relative to the preceding live directory descriptor.
/// Linux directory handles don't prohibit other processes from renaming directories.
pub fn directories(path: &Path) -> io::Result<Vec<File>> {
    let absolute = std::path::absolute(path)?;
    let mut parts = absolute.components();
    if parts.next() != Some(Component::RootDir) {
        return Err(invalid());
    }
    let mut dirs = vec![
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open("/")?,
    ];
    for part in parts {
        let Component::Normal(name) = part else {
            return Err(invalid());
        };
        dirs.push(at(
            dirs.last().unwrap(),
            name,
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )?);
    }
    Ok(dirs)
}

pub fn open_regular(path: &Path) -> io::Result<File> {
    let absolute = std::path::absolute(path)?;
    let parent = directories(absolute.parent().ok_or_else(invalid)?)?;
    // O_NONBLOCK prevents opening a replaced FIFO from stalling the caller.
    let file = at(
        parent.last().unwrap(),
        absolute.file_name().ok_or_else(invalid)?,
        libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
    )?;
    if !file.metadata()?.is_file() {
        return Err(invalid());
    }
    Ok(file)
}

pub fn open_lock(path: &Path) -> io::Result<File> {
    let absolute = std::path::absolute(path)?;
    let parent = directories(absolute.parent().ok_or_else(invalid)?)?;
    let name = c_name(absolute.file_name().ok_or_else(invalid)?)?;
    // Never truncate an existing lock, and never follow a replaced path component.
    let fd = unsafe {
        libc::openat(
            parent.last().unwrap().as_raw_fd(),
            name.as_ptr(),
            libc::O_RDWR | libc::O_CREAT | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
            0o600,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let file = unsafe { File::from_raw_fd(fd) };
    if !file.metadata()?.is_file() {
        return Err(invalid());
    }
    Ok(file)
}

/// Kernel no-replace semantics. There is deliberately no exists-check + rename fallback.
pub fn publish_noreplace(source: &Path, destination: &Path) -> io::Result<()> {
    let source = std::path::absolute(source)?;
    let destination = std::path::absolute(destination)?;
    let from = directories(source.parent().ok_or_else(invalid)?)?;
    let to = directories(destination.parent().ok_or_else(invalid)?)?;
    let src = c_name(source.file_name().ok_or_else(invalid)?)?;
    let dst = c_name(destination.file_name().ok_or_else(invalid)?)?;
    // Both directory fds and C strings are valid through the call.
    let result = unsafe {
        libc::renameat2(
            from.last().unwrap().as_raw_fd(),
            src.as_ptr(),
            to.last().unwrap().as_raw_fd(),
            dst.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub fn stream<E: From<io::Error>>(
    input: &mut impl Read,
    mut output: impl Write,
    mut cancelled: impl FnMut() -> Result<(), E>,
    mut progress: impl FnMut(u64),
) -> Result<(String, u64), E> {
    let mut sha = Sha256::new();
    let mut size = 0u64;
    let mut buffer = vec![0; 64 * 1024];
    loop {
        cancelled()?;
        let read = input.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        let bytes = &buffer[..read];
        output.write_all(bytes)?;
        sha.update(bytes);
        size += read as u64;
        progress(size);
    }
    Ok((format!("{:x}", sha.finalize()), size))
}

/// Atomically create a new regular file in a descriptor-opened directory.
pub fn create_new(path: &Path) -> io::Result<File> {
    let absolute = std::path::absolute(path)?;
    let parent = directories(absolute.parent().ok_or_else(invalid)?)?;
    let name = c_name(absolute.file_name().ok_or_else(invalid)?)?;
    let fd = unsafe {
        libc::openat(
            parent.last().unwrap().as_raw_fd(),
            name.as_ptr(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600,
        )
    };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { File::from_raw_fd(fd) })
    }
}
