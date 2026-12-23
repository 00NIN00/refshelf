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
fn leaf_name(name: &OsStr) -> io::Result<CString> {
    let mut parts = Path::new(name).components();
    if matches!(parts.next(), Some(Component::Normal(n)) if n == name) && parts.next().is_none() {
        c_name(name)
    } else {
        Err(invalid())
    }
}
fn at(parent: &File, name: &OsStr, flags: i32) -> io::Result<File> {
    let name = leaf_name(name)?;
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
    open_regular_at(
        parent.last().unwrap(),
        absolute.file_name().ok_or_else(invalid)?,
    )
}

pub fn open_directory_at(parent: &File, name: &OsStr) -> io::Result<File> {
    at(
        parent,
        name,
        libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
    )
}

/// Create one new private child directory; do not follow a replaced component.
pub fn create_directory_at(parent: &File, name: &OsStr) -> io::Result<File> {
    let name_c = leaf_name(name)?;
    let result = unsafe { libc::mkdirat(parent.as_raw_fd(), name_c.as_ptr(), 0o700) };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    parent.sync_all()?;
    open_directory_at(parent, name)
}

/// Check a leaf using its held parent, including symlinks and special files.
pub fn entry_exists_at(parent: &File, name: &OsStr) -> io::Result<bool> {
    match at(
        parent,
        name,
        libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC,
    ) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

pub fn open_regular_at(parent: &File, name: &OsStr) -> io::Result<File> {
    // O_NONBLOCK prevents opening a replaced FIFO from stalling the caller.
    let file = at(
        parent,
        name,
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
    publish_noreplace_at(
        from.last().unwrap(),
        source.file_name().ok_or_else(invalid)?,
        to.last().unwrap(),
        destination.file_name().ok_or_else(invalid)?,
    )
}

/// Publish using only the already-held parent descriptors, with kernel no-replace semantics.
pub fn publish_noreplace_at(
    from: &File,
    source: &OsStr,
    to: &File,
    destination: &OsStr,
) -> io::Result<()> {
    let src = leaf_name(source)?;
    let dst = leaf_name(destination)?;
    // Both directory fds and C strings are valid through the call.
    let result = unsafe {
        libc::renameat2(
            from.as_raw_fd(),
            src.as_ptr(),
            to.as_raw_fd(),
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
    create_new_at(
        parent.last().unwrap(),
        absolute.file_name().ok_or_else(invalid)?,
    )
}

/// Exclusively create a readable/writable regular child of a held directory.
pub fn create_new_at(parent: &File, name: &OsStr) -> io::Result<File> {
    let name = leaf_name(name)?;
    let fd = unsafe {
        libc::openat(
            parent.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDWR | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            0o600,
        )
    };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { File::from_raw_fd(fd) })
    }
}

/// Open and, when needed, create directory components without symlink traversal.
pub fn ensure_dirs(path: &Path) -> io::Result<Vec<File>> {
    let path = std::path::absolute(path)?;
    let mut parts = path.components();
    if parts.next() != Some(Component::RootDir) {
        return Err(invalid());
    }
    let mut dirs = directories(Path::new("/"))?;
    for part in parts {
        let Component::Normal(name) = part else {
            return Err(invalid());
        };
        let parent = dirs.last().unwrap();
        let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC;
        let child = match at(parent, name, flags) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let name_c = c_name(name)?;
                let result = unsafe { libc::mkdirat(parent.as_raw_fd(), name_c.as_ptr(), 0o700) };
                if result < 0 {
                    let why = io::Error::last_os_error();
                    if why.kind() != io::ErrorKind::AlreadyExists {
                        return Err(why);
                    }
                }
                parent.sync_all()?;
                at(parent, name, flags)?
            }
            Err(error) => return Err(error),
        };
        dirs.push(child);
    }
    Ok(dirs)
}
pub fn effective_uid() -> u32 {
    unsafe { libc::geteuid() }
}
pub fn local_timestamp() -> io::Result<String> {
    use std::mem::MaybeUninit;
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm = MaybeUninit::<libc::tm>::uninit();
    let result = unsafe { libc::localtime_r(&now, tm.as_mut_ptr()) };
    if result.is_null() {
        return Err(io::Error::last_os_error());
    }
    let tm = unsafe { tm.assume_init() };
    Ok(format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    ))
}
