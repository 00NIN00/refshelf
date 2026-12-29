//! Snapshot content publication, independent of mutable source pathnames.
use std::{
    ffi::{CString, OsStr},
    fs::File,
    io,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::ffi::OsStrExt,
    },
    path::{Component, Path},
};

/// The kernel holds an unnamed inode until it is linked or the handle is closed.
/// No pathname cleanup runs on failure. Unsupported filesystems fail closed.
pub fn anonymous_snapshot_at(folder: &File) -> io::Result<File> {
    let fd = unsafe {
        libc::openat(
            folder.as_raw_fd(),
            c".".as_ptr(),
            libc::O_TMPFILE | libc::O_RDWR | libc::O_CLOEXEC,
            0o600,
        )
    };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { File::from_raw_fd(fd) })
    }
}

/// Publish the exact open inode without replacing an existing entry. The proc
/// descriptor symlink is used only for Linux linkat, never for a SQLite open.
pub fn link_snapshot_at(file: &File, folder: &File, name: &OsStr) -> io::Result<()> {
    let mut parts = Path::new(name).components();
    if !matches!(parts.next(), Some(Component::Normal(n)) if n == name) || parts.next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a single filename",
        ));
    }
    let dst = CString::new(name.as_bytes()).map_err(|_| io::ErrorKind::InvalidInput)?;
    let result = unsafe {
        libc::linkat(
            file.as_raw_fd(),
            c"".as_ptr(),
            folder.as_raw_fd(),
            dst.as_ptr(),
            libc::AT_EMPTY_PATH,
        )
    };
    if result == 0 {
        return Ok(());
    }
    let first = io::Error::last_os_error();
    if !matches!(
        first.raw_os_error(),
        Some(libc::ENOENT) | Some(libc::EPERM) | Some(libc::EINVAL)
    ) {
        return Err(first);
    }
    // AT_EMPTY_PATH may require CAP_DAC_READ_SEARCH; this documented same-fd
    // fallback is available to non-root processes with /proc mounted.
    let src = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd())).expect("descriptor path");
    let result = unsafe {
        libc::linkat(
            libc::AT_FDCWD,
            src.as_ptr(),
            folder.as_raw_fd(),
            dst.as_ptr(),
            libc::AT_SYMLINK_FOLLOW,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
