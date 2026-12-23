//! Freedesktop home trash: same-filesystem owned files only.
//! https://specifications.freedesktop.org/trash/latest/
//! Persist a recoverable receipt before archiving the catalog card. Never
//! fall back to permanent deletion or to unverified cross-device copying.
use super::{TrashFailure, TrashReport, TrashedItem};
use crate::{
    Error, ErrorCode, Library, db, identity, item,
    operations::{self, Intent},
};
use refshelf_platform_linux as platform;
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct LinuxTrashIntent {
    pub id: String,
    pub original: String,
    pub fingerprint: String,
    pub size: u64,
    pub file_id: [u64; 2],
    pub name: String,
    pub info: String,
}

fn pending(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::FileOperationPending, message)
}
fn unsupported(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::UnsupportedPlatform, message)
}
fn trash_root() -> Result<PathBuf, Error> {
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/share"))
        })
        .ok_or_else(|| unsupported("Linux home data directory is unavailable"))?;
    Ok(data.join("Trash"))
}
fn private_dir(path: &Path, create: bool) -> Result<std::fs::File, Error> {
    let mut guards = if create {
        platform::ensure_dirs(path)?
    } else {
        platform::directories(path)?
    };
    let file = guards
        .pop()
        .ok_or_else(|| unsupported("Missing Linux trash directory"))?;
    let m = file.metadata()?;
    if m.uid() != platform::effective_uid() || m.mode() & 0o077 != 0 {
        return Err(unsupported(
            "Linux trash directory is not private and owned by the current user",
        ));
    }
    Ok(file)
}
fn receipt_paths(change: &LinuxTrashIntent, create: bool) -> Result<(PathBuf, PathBuf), Error> {
    if !change.name.starts_with("refshelf-")
        || !crate::library::recovery::valid_destination_name(&change.name)
    {
        return Err(pending("Invalid Linux trash receipt name"));
    }
    let root = trash_root()?;
    private_dir(&root, create)?;
    let files = root.join("files");
    let info = root.join("info");
    private_dir(&files, create)?;
    private_dir(&info, create)?;
    Ok((
        files.join(&change.name),
        info.join(format!("{}.trashinfo", change.name)),
    ))
}
fn exists(path: &Path) -> Result<bool, Error> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && !m.file_type().is_symlink() => Ok(true),
        Ok(_) => Err(pending("Unexpected file type at trash receipt")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn check_receipt(path: &Path, change: &LinuxTrashIntent) -> Result<(), Error> {
    let file = identity::open(path)?;
    let mut data = String::new();
    file.take(64 * 1024).read_to_string(&mut data)?;
    if data != change.info {
        return Err(pending(
            "Linux trash info does not match the recorded receipt",
        ));
    }
    Ok(())
}
fn check_file(path: &Path, change: &LinuxTrashIntent) -> Result<(), Error> {
    let file = identity::verify(path, &change.fingerprint, change.size)?;
    if identity::stamp(&file)?.id != change.file_id {
        return Err(pending("Linux recycle file identity is different"));
    }
    Ok(())
}
fn percent(path: &Path) -> Result<String, Error> {
    use std::fmt::Write as _;
    let raw = path
        .to_str()
        .ok_or_else(|| unsupported("Trash requires a Unicode path"))?;
    let mut out = String::new();
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            write!(out, "%{b:02X}").unwrap();
        }
    }
    Ok(out)
}

pub(crate) fn reconcile(library: &Library, change: &LinuxTrashIntent) -> Result<(), Error> {
    let original = operations::own_file(library, &change.original)?;
    let (target, info) = receipt_paths(change, false)?;
    // Refuse to use a journal that doesn't describe this exact original path.
    let path_line = format!("Path={}", percent(&original)?);
    let lines: Vec<_> = change.info.lines().collect();
    let valid_date = |s: &str| {
        let Some(s) = s.strip_prefix("DeletionDate=") else {
            return false;
        };
        let b = s.as_bytes();
        b.len() == 19
            && b.iter().enumerate().all(|(i, x)| match i {
                4 | 7 => *x == b'-',
                10 => *x == b'T',
                13 | 16 => *x == b':',
                _ => x.is_ascii_digit(),
            })
    };
    if lines.len() != 3
        || lines[0] != "[Trash Info]"
        || lines[1] != path_line
        || !valid_date(lines[2])
    {
        return Err(pending("Invalid Linux trash path receipt"));
    }
    match (exists(&original)?, exists(&target)?) {
        (true, false) => {
            check_file(&original, change)?;
            operations::finalize(library, None)?;
        }
        (false, true) => {
            check_file(&target, change)?;
            check_receipt(&info, change)?;
            for parent in [original.parent(), target.parent(), info.parent()] {
                let dirs =
                    identity::directories(parent.ok_or_else(|| pending("Missing trash parent"))?)?;
                dirs.last().unwrap().sync_all()?;
            }
            operations::finalize(
                library,
                Some(&Intent::LinuxTrash(LinuxTrashIntent {
                    id: change.id.clone(),
                    original: change.original.clone(),
                    fingerprint: change.fingerprint.clone(),
                    size: change.size,
                    file_id: change.file_id,
                    name: change.name.clone(),
                    info: change.info.clone(),
                })),
            )?;
        }
        _ => {
            return Err(pending(
                "Ambiguous Linux trash operation; retain both copies and the catalog",
            ));
        }
    }
    Ok(())
}
fn recycle(library: &Library, id: &str, cancel: Option<&AtomicBool>) -> Result<TrashedItem, Error> {
    let check = || {
        if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            Err(Error::new(ErrorCode::Cancelled, "Trash cancelled"))
        } else {
            Ok(())
        }
    };
    check()?;
    let _guard = operations::lock(library)?;
    operations::reconcile(library)?;
    let connection = db::read(&library.root)?;
    let item = item::read(&connection, id)?;
    if item.state != "available" {
        return Err(Error::new(
            ErrorCode::SourceUnavailable,
            "Primary file is unavailable",
        ));
    }
    let original = item.own_path.as_deref().ok_or_else(|| {
        unsupported("Linux preview only recycles owned files, not connected originals")
    })?;
    let path = operations::own_file(library, original)?;
    let expected_hash = item
        .fingerprint
        .as_deref()
        .ok_or_else(|| pending("No verified file fingerprint"))?;
    let size = item
        .byte_size
        .and_then(|n| u64::try_from(n).ok())
        .ok_or_else(|| pending("No verified file size"))?;
    let mut file = identity::open(&path)?;
    let stamp = identity::stamp(&file)?;
    if stamp.size != size
        || identity::stream(&mut file, std::io::sink(), check)? != (expected_hash.to_owned(), size)
    {
        return Err(Error::new(
            ErrorCode::Conflict,
            "Primary file bytes changed",
        ));
    }
    identity::unchanged(&path, &file, &stamp)?;
    let nonce: String =
        connection.query_row("SELECT lower(hex(randomblob(16)))", [], |row| row.get(0))?;
    let name = format!(
        "refshelf-{nonce}.{}",
        path.extension().and_then(|e| e.to_str()).unwrap_or("media")
    );
    let change = LinuxTrashIntent {
        id: id.into(),
        original: original.into(),
        fingerprint: expected_hash.into(),
        size,
        file_id: stamp.id,
        name,
        info: format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            percent(&path)?,
            platform::local_timestamp()?
        ),
    };
    let (target, info) = receipt_paths(&change, true)?;
    let dirs = identity::directories(
        target
            .parent()
            .ok_or_else(|| pending("Missing trash parent"))?,
    )?;
    if dirs.last().unwrap().metadata()?.dev() != stamp.id[0] {
        return Err(unsupported(
            "Home trash is on another filesystem; no file was deleted",
        ));
    }
    check()?;
    let intent = Intent::LinuxTrash(change);
    operations::record(library, &intent)?;
    let Intent::LinuxTrash(change) = &intent else {
        unreachable!()
    };
    // First reserve the unique .trashinfo, then publish the file without overwrite.
    let mut receipt = platform::create_new(&info)?;
    receipt.write_all(change.info.as_bytes())?;
    receipt.sync_all()?;
    identity::directories(
        info.parent()
            .ok_or_else(|| pending("Missing info parent"))?,
    )?
    .last()
    .unwrap()
    .sync_all()?;
    check()?;
    identity::unchanged(&path, &file, &stamp)?;
    platform::publish_noreplace(&path, &target)?;
    reconcile(library, change)?;
    Ok(TrashedItem {
        id: id.into(),
        path: path.display().to_string(),
    })
}
impl Library {
    pub fn trash(&self, ids: &[String], cancel: Option<&AtomicBool>) -> TrashReport {
        let mut result = TrashReport::default();
        let mut seen = std::collections::HashSet::new();
        for id in ids {
            if !seen.insert(id) {
                continue;
            }
            match recycle(self, id, cancel) {
                Ok(item) => result.trashed.push(item),
                Err(error) => result.failed.push(TrashFailure {
                    id: id.clone(),
                    path: None,
                    code: error.code().as_str(),
                    message: error.to_string(),
                }),
            }
        }
        result
    }
}
