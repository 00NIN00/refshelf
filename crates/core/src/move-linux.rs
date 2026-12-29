//! Cooperative, owned-file-only staged moves. No inode-conditional rename is
//! available on Linux. A private quarantine is the only destination of the
//! source pathname move; unexpected entries are restored without replacement
//! or retained there with a durable pending journal. No pathname is unlinked.
use crate::library::recovery::valid_destination_name;
use crate::{
    Error, ErrorCode, ItemInfo, Library, db, identity, item,
    operations::{self, Intent},
    trash::{
        TrashFailure, TrashReport, TrashedItem,
        linux::{percent, trash_root},
    },
};
use refshelf_platform_linux as platform;
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const STAGED_FILE: &str = "file";
const STAGED_RECEIPT: &str = "receipt";
type Id = [u64; 2];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum Phase {
    Prepared,
    Staged,
    ReceiptPublished,
    Published,
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum Destination {
    Rename {
        target: String,
        name: String,
    },
    Trash {
        root: PathBuf,
        name: String,
        info: String,
        info_parent_id: Id,
        receipt_id: Id,
    },
}
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct MoveIntent {
    pub id: String,
    pub original: String,
    pub fingerprint: String,
    pub size: u64,
    pub phase: Phase,
    root_id: Id,
    source_parent_id: Id,
    stage_parent_id: Id,
    stage: String,
    stage_id: Id,
    target_parent_id: Id,
    file_id: Id,
    pub destination: Destination,
}

fn pending(msg: impl Into<String>) -> Error {
    Error::new(ErrorCode::FileOperationPending, msg)
}
fn unsupported(msg: impl Into<String>) -> Error {
    Error::new(ErrorCode::UnsupportedPlatform, msg)
}
fn conflict(msg: impl Into<String>) -> Error {
    Error::new(ErrorCode::Conflict, msg)
}
// Only tests can substitute the home-trash root, per thread; production never
// accepts an arbitrary trash destination from a caller or journal.
#[cfg(test)]
thread_local! { static TEST_TRASH: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) }; }
fn trash_home() -> Result<PathBuf, Error> {
    #[cfg(test)]
    if let Some(path) = TEST_TRASH.with(|p| p.borrow().clone()) {
        return Ok(path);
    }
    trash_root()
}
fn cancelled(flag: Option<&AtomicBool>) -> Result<(), Error> {
    if flag.is_some_and(|f| f.load(Ordering::Relaxed)) {
        Err(Error::new(ErrorCode::Cancelled, "File move cancelled"))
    } else {
        Ok(())
    }
}
fn fd_id(file: &File) -> Result<Id, Error> {
    Ok(identity::stamp(file)?.id)
}
fn parent(path: &Path) -> Result<&Path, Error> {
    path.parent().ok_or_else(|| pending("Missing move parent"))
}
fn leaf(path: &Path) -> Result<&OsStr, Error> {
    path.file_name().ok_or_else(|| pending("Missing move leaf"))
}
fn dir(path: &Path) -> Result<File, Error> {
    platform::directories(path)?
        .pop()
        .ok_or_else(|| pending("Missing move directory"))
}
fn check_dir(file: &File, private: bool) -> Result<(), Error> {
    let m = file.metadata()?;
    if m.uid() != platform::effective_uid() || m.mode() & if private { 0o077 } else { 0o022 } != 0 {
        return Err(unsupported(
            "Linux staged moves require private, user-owned, non-shared directories",
        ));
    }
    Ok(())
}
fn check_id(file: &File, expected: Id) -> Result<(), Error> {
    if fd_id(file)? != expected {
        return Err(pending(
            "A recorded directory identity changed; preserve all files and journal",
        ));
    }
    Ok(())
}
fn check_regular(
    parent: &File,
    name: &OsStr,
    id: Id,
    fingerprint: &str,
    size: u64,
) -> Result<File, Error> {
    let mut file = platform::open_regular_at(parent, name)?;
    let before = identity::stamp(&file)?;
    if before.id != id
        || before.size != size
        || identity::stream(&mut file, io::sink(), || Ok(()))? != (fingerprint.to_owned(), size)
    {
        return Err(conflict("Move identity or content differs"));
    }
    if identity::stamp(&file)? != before
        || identity::stamp(&platform::open_regular_at(parent, name)?)? != before
    {
        return Err(conflict("Move file changed while verifying"));
    }
    Ok(file)
}
fn exists(parent: &File, name: &OsStr) -> Result<bool, Error> {
    Ok(platform::entry_exists_at(parent, name)?)
}
fn receipt_leaf(name: &str) -> String {
    format!("{name}.trashinfo")
}
fn check_receipt(parent: &File, name: &OsStr, expected: &str, receipt_id: Id) -> Result<(), Error> {
    if expected.len() > 64 * 1024 {
        return Err(pending("Trash receipt is too large"));
    }
    let mut file = platform::open_regular_at(parent, name)?;
    let before = identity::stamp(&file)?;
    let mut bytes = Vec::new();
    (&mut file).take(64 * 1024 + 1).read_to_end(&mut bytes)?;
    if before.id != receipt_id
        || bytes != expected.as_bytes()
        || identity::stamp(&file)? != before
        || identity::stamp(&platform::open_regular_at(parent, name)?)? != before
    {
        return Err(pending("Trash receipt differs from the reserved receipt"));
    }
    Ok(())
}
fn validate_receipt(original: &Path, info: &str) -> Result<(), Error> {
    let lines: Vec<_> = info.lines().collect();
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
        || lines[1] != format!("Path={}", percent(original)?)
        || !valid_date(lines[2])
    {
        return Err(pending("Invalid staged trash receipt"));
    }
    Ok(())
}

struct Held {
    root_path: PathBuf,
    root: File,
    original: PathBuf,
    source: File,
    staging_path: PathBuf,
    staging: File,
    stage_path: PathBuf,
    stage: File,
    target: PathBuf,
    target_parent: File,
    info: Option<(PathBuf, File)>,
}
impl Held {
    fn open(library: &Library, plan: &MoveIntent) -> Result<Self, Error> {
        let original = operations::own_file(library, &plan.original)?;
        let root = dir(&library.root)?;
        check_dir(&root, false)?;
        check_id(&root, plan.root_id)?;
        let source = dir(parent(&original)?)?;
        check_dir(&source, false)?;
        check_id(&source, plan.source_parent_id)?;
        let staging_path = operations::staged(library)?;
        let staging = dir(&staging_path)?;
        check_dir(&staging, false)?;
        check_id(&staging, plan.stage_parent_id)?;
        if !plan.stage.starts_with("linux-move-") || !valid_destination_name(&plan.stage) {
            return Err(pending("Invalid quarantine name"));
        }
        let stage_path = staging_path.join(&plan.stage);
        let stage = platform::open_directory_at(&staging, OsStr::new(&plan.stage))?;
        check_dir(&stage, true)?;
        check_id(&stage, plan.stage_id)?;
        let (target, info) = match &plan.destination {
            Destination::Rename { target, name } => {
                let target = operations::own_file(library, target)?;
                if parent(&original)? != parent(&target)?
                    || leaf(&original)? == leaf(&target)?
                    || leaf(&target)? != OsStr::new(name)
                {
                    return Err(pending("Invalid owned rename journal"));
                }
                (target, None)
            }
            Destination::Trash {
                root,
                name,
                info,
                info_parent_id,
                ..
            } => {
                if *root != trash_home()?
                    || !name.starts_with("refshelf-")
                    || !valid_destination_name(name)
                {
                    return Err(pending("Linux trash location changed"));
                }
                validate_receipt(&original, info)?;
                let trash = dir(root)?;
                check_dir(&trash, true)?;
                let info_parent = root.join("info");
                let fd = dir(&info_parent)?;
                check_dir(&fd, true)?;
                check_id(&fd, *info_parent_id)?;
                (root.join("files").join(name), Some((info_parent, fd)))
            }
        };
        let target_parent = dir(parent(&target)?)?;
        check_dir(&target_parent, info.is_some())?;
        check_id(&target_parent, plan.target_parent_id)?;
        if [fd_id(&source)?, fd_id(&stage)?, fd_id(&target_parent)?]
            .iter()
            .any(|id| id[0] != plan.file_id[0])
            || info
                .as_ref()
                .map(|(_, fd)| fd_id(fd))
                .transpose()?
                .is_some_and(|id| id[0] != plan.file_id[0])
        {
            return Err(unsupported("Cross-device physical moves are not supported"));
        }
        Ok(Self {
            root_path: library.root.clone(),
            root,
            original,
            source,
            staging_path,
            staging,
            stage_path,
            stage,
            target,
            target_parent,
            info,
        })
    }
    fn check(&self) -> Result<(), Error> {
        for (path, fd) in [
            (&self.root_path as &Path, &self.root),
            (parent(&self.original)?, &self.source),
            (&self.staging_path, &self.staging),
            (&self.stage_path, &self.stage),
            (parent(&self.target)?, &self.target_parent),
        ] {
            operations::check_linux_directory(path, fd)?;
        }
        if let Some((path, fd)) = &self.info {
            operations::check_linux_directory(path, fd)?;
        }
        Ok(())
    }
    fn original_exists(&self) -> Result<bool, Error> {
        exists(&self.source, leaf(&self.original)?)
    }
    fn stage_exists(&self) -> Result<bool, Error> {
        exists(&self.stage, OsStr::new(STAGED_FILE))
    }
    fn target_exists(&self) -> Result<bool, Error> {
        exists(&self.target_parent, leaf(&self.target)?)
    }
    fn verify_original(&self, p: &MoveIntent) -> Result<File, Error> {
        check_regular(
            &self.source,
            leaf(&self.original)?,
            p.file_id,
            &p.fingerprint,
            p.size,
        )
    }
    fn verify_stage(&self, p: &MoveIntent) -> Result<File, Error> {
        check_regular(
            &self.stage,
            OsStr::new(STAGED_FILE),
            p.file_id,
            &p.fingerprint,
            p.size,
        )
    }
    fn verify_target(&self, p: &MoveIntent) -> Result<File, Error> {
        check_regular(
            &self.target_parent,
            leaf(&self.target)?,
            p.file_id,
            &p.fingerprint,
            p.size,
        )
    }
    fn receipt_exists(&self, p: &MoveIntent) -> Result<bool, Error> {
        match (&p.destination, &self.info) {
            (Destination::Trash { name, .. }, Some((_, fd))) => {
                exists(fd, OsStr::new(&receipt_leaf(name)))
            }
            _ => Ok(false),
        }
    }
    fn verify_receipt(&self, p: &MoveIntent) -> Result<(), Error> {
        match (&p.destination, &self.info) {
            (
                Destination::Trash {
                    name,
                    info,
                    receipt_id,
                    ..
                },
                Some((_, fd)),
            ) => check_receipt(fd, OsStr::new(&receipt_leaf(name)), info, *receipt_id),
            _ => Ok(()),
        }
    }
    fn sync_move(&self) -> Result<(), Error> {
        self.source.sync_all()?;
        self.stage.sync_all()?;
        self.target_parent.sync_all()?;
        if let Some((_, fd)) = &self.info {
            fd.sync_all()?;
        }
        Ok(())
    }
    fn preserve(&self, why: &str) -> Error {
        pending(format!(
            "{why}; preserve original {}, quarantine {}, destination {} and pending journal",
            self.original.display(),
            self.stage_path.display(),
            self.target.display()
        ))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Point {
    BeforeStage,
    AfterStageMove,
    AfterStage,
    AfterReceipt,
    AfterPublish,
}
fn phase(library: &Library, p: &mut MoveIntent, next: Phase) -> Result<(), Error> {
    let mut replacement = p.clone();
    replacement.phase = next;
    operations::advance_linux_move(library, p, &replacement)?;
    *p = replacement;
    Ok(())
}

/// Move whatever was staged back, without replacing an occupied source. If
/// it was an unexpected entry, preserve the journal instead of claiming the
/// original card is restored. Never unlink the unexpected object.
fn rollback(library: &Library, p: &MoveIntent, held: &Held) -> Result<(), Error> {
    if held.receipt_exists(p)? || !held.stage_exists()? {
        return Err(held.preserve("Cannot safely roll back a published/ambiguous move"));
    }
    held.check()?;
    platform::publish_noreplace_at(
        &held.stage,
        OsStr::new(STAGED_FILE),
        &held.source,
        leaf(&held.original)?,
    )
    .map_err(|_| held.preserve("Rollback could not reserve original name"))?;
    held.sync_move()?;
    held.check()?;
    held.verify_original(p).map_err(|_| {
        held.preserve("Unexpected entry restored to original name; verified original unavailable")
    })?;
    operations::finalize(library, None)
}
fn publish_target(
    library: &Library,
    p: &mut MoveIntent,
    held: &Held,
    hook: &mut impl FnMut(Point) -> Result<(), Error>,
) -> Result<(), Error> {
    let _verified = held
        .verify_stage(p)
        .map_err(|_| held.preserve("Quarantine does not contain approved bytes"))?;
    held.check()?;
    if held.original_exists()? {
        return Err(held.preserve("Original path became occupied before publication"));
    }
    // A public trash file must never be published without the exact durable
    // trashinfo reservation. An unexpected receipt retains staged bytes.
    held.verify_receipt(p)
        .map_err(|_| held.preserve("Trash receipt is absent or differs"))?;
    if platform::publish_noreplace_at(
        &held.stage,
        OsStr::new(STAGED_FILE),
        &held.target_parent,
        leaf(&held.target)?,
    )
    .is_err()
    {
        if !held.receipt_exists(p)? && held.stage_exists()? && !held.original_exists()? {
            rollback(library, p, held)?;
            return Err(conflict("Destination became occupied; original restored"));
        }
        return Err(held.preserve("Destination could not be reserved"));
    }
    held.sync_move()?;
    hook(Point::AfterPublish)?;
    // The destination is publicly accessible now. A file manager or another
    // process may have moved the approved file and substituted an unrelated
    // entry. Never move that pathname again: preserve the observed locations
    // and journal instead of trying to quarantine someone else's replacement.
    let _target = held.verify_target(p).map_err(|_| {
        held.preserve("Published destination differs; no further filesystem move attempted")
    })?;
    held.check()?;
    if held.original_exists()? || held.stage_exists()? {
        return Err(held.preserve("Another entry appeared at original or quarantine"));
    }
    held.verify_receipt(p)?;
    phase(library, p, Phase::Published)?;
    operations::finalize(library, Some(&Intent::LinuxMove(p.clone())))
}

fn run(
    library: &Library,
    p: &mut MoveIntent,
    held: &Held,
    flag: Option<&AtomicBool>,
    hook: impl FnMut(Point) -> Result<(), Error>,
) -> Result<(), Error> {
    run_inner(library, p, held, flag, hook).map_err(|error| {
        // If a move journal remains or the catalog cannot be inspected,
        // always report that recovery is pending; do not imply a failed move
        // left no changes. Successful rollback clears the journal and retains
        // the original conflict/cancellation status.
        let pending_journal = db::read(&library.root)
            .and_then(|conn| {
                Ok(conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM pending_file_operation)",
                    [],
                    |row| row.get::<_, bool>(0),
                )?)
            })
            .unwrap_or(true);
        if pending_journal && error.code() != ErrorCode::FileOperationPending {
            held.preserve(&error.to_string())
        } else {
            error
        }
    })
}

fn run_inner(
    library: &Library,
    p: &mut MoveIntent,
    held: &Held,
    flag: Option<&AtomicBool>,
    mut hook: impl FnMut(Point) -> Result<(), Error>,
) -> Result<(), Error> {
    held.check()?;
    let _source = held.verify_original(p)?;
    cancelled(flag)?;
    // Reject existing destinations before a physical move, but no-replace is
    // still enforced by the kernel on every stage/publish/rollback.
    if held.target_exists()? || held.receipt_exists(p)? || held.stage_exists()? {
        return Err(Error::new(
            ErrorCode::AlreadyExists,
            "Linux move destination already exists",
        ));
    }
    operations::record(library, &Intent::LinuxMove(p.clone()))?;
    hook(Point::BeforeStage)?;
    if let Err(e) = cancelled(flag) {
        held.verify_original(p)?;
        operations::finalize(library, None)?;
        return Err(e);
    }
    held.check()?;
    // A replacement may occur after verification; only quarantine receives it.
    platform::publish_noreplace_at(
        &held.source,
        leaf(&held.original)?,
        &held.stage,
        OsStr::new(STAGED_FILE),
    )
    .map_err(|_| held.preserve("Unable to stage source"))?;
    held.sync_move()?;
    hook(Point::AfterStageMove)?;
    if held.verify_stage(p).is_err() {
        return match rollback(library, p, held) {
            Ok(()) => Err(conflict("Unexpected staged file was rolled back")),
            Err(e) => Err(e),
        };
    }
    held.check()?;
    phase(library, p, Phase::Staged)?;
    hook(Point::AfterStage)?;
    if let Err(e) = cancelled(flag) {
        rollback(library, p, held)?;
        return Err(e);
    }
    if held.original_exists()? || held.receipt_exists(p)? {
        return Err(held.preserve("Move pathname became occupied"));
    }
    if held.target_exists()? {
        rollback(library, p, held)?;
        return Err(conflict("Destination became occupied; original restored"));
    }
    // Once a receipt is visible, the user's operation is committed to
    // completion (or pending recovery). Never cancel by unlinking a receipt.
    if let Destination::Trash {
        name,
        info,
        receipt_id,
        ..
    } = &p.destination
    {
        held.verify_stage(p)?;
        check_receipt(&held.stage, OsStr::new(STAGED_RECEIPT), info, *receipt_id)?;
        let (_, fd) = held
            .info
            .as_ref()
            .ok_or_else(|| pending("Missing trash info directory"))?;
        held.check()?;
        platform::publish_noreplace_at(
            &held.stage,
            OsStr::new(STAGED_RECEIPT),
            fd,
            OsStr::new(&receipt_leaf(name)),
        )
        .map_err(|_| held.preserve("Unable to publish trash receipt"))?;
        held.sync_move()?;
        held.verify_receipt(p)?;
        phase(library, p, Phase::ReceiptPublished)?;
        hook(Point::AfterReceipt)?;
    }
    publish_target(library, p, held, &mut hook)
}

pub(crate) fn reconcile(library: &Library, p: &MoveIntent) -> Result<(), Error> {
    let held = Held::open(library, p)?;
    held.check()?;
    let (a, b, c, receipt) = (
        held.original_exists()?,
        held.stage_exists()?,
        held.target_exists()?,
        held.receipt_exists(p)?,
    );
    match (a, b, c, receipt) {
        (true, false, false, false) if matches!(p.phase, Phase::Prepared | Phase::Staged) => {
            held.verify_original(p)?;
            held.sync_move()?;
            held.check()?;
            operations::finalize(library, None)
        }
        (false, true, _, false) if matches!(p.phase, Phase::Prepared | Phase::Staged) => {
            rollback(library, p, &held)
        }
        (false, true, false, true)
            if matches!(p.destination, Destination::Trash { .. })
                && matches!(p.phase, Phase::Staged | Phase::ReceiptPublished) =>
        {
            held.verify_receipt(p)?;
            let mut plan = p.clone();
            if plan.phase == Phase::Staged {
                phase(library, &mut plan, Phase::ReceiptPublished)?;
            }
            publish_target(library, &mut plan, &held, &mut |_| Ok(()))
        }
        (false, false, true, _) if p.phase != Phase::Prepared => {
            held.verify_target(p)?;
            if matches!(p.destination, Destination::Trash { .. }) && !receipt {
                return Err(held.preserve("Published trash file has no reserved receipt"));
            }
            held.verify_receipt(p)?;
            held.sync_move()?;
            held.check()?;
            let mut plan = p.clone();
            if plan.phase != Phase::Published {
                phase(library, &mut plan, Phase::Published)?;
            }
            operations::finalize(library, Some(&Intent::LinuxMove(plan)))
        }
        _ => Err(held.preserve("Ambiguous Linux move")),
    }
}

#[derive(Clone, Copy)]
enum Request<'a> {
    Rename(&'a str),
    Trash,
}
fn prepare(
    library: &Library,
    id: &str,
    request: Request<'_>,
    flag: Option<&AtomicBool>,
) -> Result<Option<(MoveIntent, Held)>, Error> {
    cancelled(flag)?;
    let connection = db::read(&library.root)?;
    let card = item::read(&connection, id)?;
    if card.state != "available" {
        return Err(Error::new(
            ErrorCode::SourceUnavailable,
            "Primary file unavailable",
        ));
    }
    let original_rel = card.own_path.as_deref().ok_or_else(|| {
        unsupported("Linux physical moves only support owned files, not connected originals")
    })?;
    let original = operations::own_file(library, original_rel)?;
    let fingerprint = card
        .fingerprint
        .ok_or_else(|| conflict("Card lacks verified fingerprint"))?;
    let size = card
        .byte_size
        .and_then(|n| u64::try_from(n).ok())
        .ok_or_else(|| conflict("Card lacks verified length"))?;
    let root = dir(&library.root)?;
    check_dir(&root, false)?;
    let source = dir(parent(&original)?)?;
    check_dir(&source, false)?;
    let mut file = platform::open_regular_at(&source, leaf(&original)?)?;
    let stamp = identity::stamp(&file)?;
    if stamp.size != size
        || identity::stream(&mut file, io::sink(), || cancelled(flag))?
            != (fingerprint.clone(), size)
        || identity::stamp(&file)? != stamp
        || identity::stamp(&platform::open_regular_at(&source, leaf(&original)?)?)? != stamp
    {
        return Err(conflict("Original does not match the catalog"));
    }
    let staging = dir(&operations::staged(library)?)?;
    check_dir(&staging, false)?;
    if fd_id(&staging)?[0] != stamp.id[0] {
        return Err(unsupported("Quarantine is on another filesystem"));
    }
    let nonce: String =
        connection.query_row("SELECT lower(hex(randomblob(16)))", [], |row| row.get(0))?;
    let stage_name = format!("linux-move-{nonce}");
    let mut target_fd = source.try_clone()?;
    let mut trash_info = None;
    let requested_name = match request {
        Request::Rename(stem) => {
            if !valid_destination_name(stem) {
                return Err(Error::new(
                    ErrorCode::InvalidName,
                    "Expected a valid portable file name stem",
                ));
            }
            let name = match original.extension().and_then(OsStr::to_str) {
                Some(ext) => format!("{stem}.{ext}"),
                None => stem.to_owned(),
            };
            if !valid_destination_name(&name) {
                return Err(Error::new(ErrorCode::InvalidName, "Invalid new file name"));
            }
            if leaf(&original)? == OsStr::new(&name) {
                return Ok(None);
            }
            if exists(&source, OsStr::new(&name))? {
                return Err(Error::new(
                    ErrorCode::AlreadyExists,
                    "Rename would overwrite another entry",
                ));
            }
            name
        }
        Request::Trash => {
            let name = format!(
                "refshelf-{nonce}.{}",
                original
                    .extension()
                    .and_then(OsStr::to_str)
                    .unwrap_or("media")
            );
            if !valid_destination_name(&name) {
                return Err(Error::new(ErrorCode::InvalidName, "Invalid trash name"));
            }
            let path = trash_home()?;
            let trash = platform::ensure_dirs(&path)?
                .pop()
                .ok_or_else(|| unsupported("Missing home trash directory"))?;
            check_dir(&trash, true)?;
            let open_or_create = |name: &str| -> Result<File, Error> {
                let n = OsStr::new(name);
                let fd = match platform::open_directory_at(&trash, n) {
                    Ok(fd) => fd,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {
                        platform::create_directory_at(&trash, n)?
                    }
                    Err(e) => return Err(e.into()),
                };
                check_dir(&fd, true)?;
                Ok(fd)
            };
            target_fd = open_or_create("files")?;
            let info_fd = open_or_create("info")?;
            if fd_id(&target_fd)?[0] != stamp.id[0] || fd_id(&info_fd)?[0] != stamp.id[0] {
                return Err(unsupported(
                    "Home trash is on another filesystem; no file was moved",
                ));
            }
            if exists(&target_fd, OsStr::new(&name))?
                || exists(&info_fd, OsStr::new(&receipt_leaf(&name)))?
            {
                return Err(Error::new(
                    ErrorCode::AlreadyExists,
                    "Trash destination occupied",
                ));
            }
            let info = format!(
                "[Trash Info]\nPath={}\nDeletionDate={}\n",
                percent(&original)?,
                platform::local_timestamp()?
            );
            trash_info = Some((path, info_fd, info));
            name
        }
    };
    cancelled(flag)?;
    let stage = platform::create_directory_at(&staging, OsStr::new(&stage_name))?;
    check_dir(&stage, true)?;
    let destination = if let Some((path, info_fd, info)) = trash_info {
        let mut receipt = platform::create_new_at(&stage, OsStr::new(STAGED_RECEIPT))?;
        receipt.write_all(info.as_bytes())?;
        receipt.sync_all()?;
        stage.sync_all()?;
        Destination::Trash {
            root: path,
            name: requested_name,
            info,
            info_parent_id: fd_id(&info_fd)?,
            receipt_id: fd_id(&receipt)?,
        }
    } else {
        let (folder, _) = original_rel
            .rsplit_once('/')
            .ok_or_else(|| pending("Invalid owned path"))?;
        Destination::Rename {
            target: format!("{folder}/{requested_name}"),
            name: requested_name,
        }
    };
    let plan = MoveIntent {
        id: id.to_owned(),
        original: original_rel.to_owned(),
        fingerprint,
        size,
        phase: Phase::Prepared,
        root_id: fd_id(&root)?,
        source_parent_id: fd_id(&source)?,
        stage_parent_id: fd_id(&staging)?,
        stage: stage_name,
        stage_id: fd_id(&stage)?,
        target_parent_id: fd_id(&target_fd)?,
        file_id: stamp.id,
        destination,
    };
    let held = Held::open(library, &plan)?;
    held.check()?;
    held.verify_original(&plan)?;
    Ok(Some((plan, held)))
}

impl Library {
    pub fn rename(&self, id: &str, new_name: &str) -> Result<ItemInfo, Error> {
        let _lock = operations::lock(self)?;
        operations::reconcile(self)?;
        if let Some((mut plan, held)) = prepare(self, id, Request::Rename(new_name), None)? {
            run(self, &mut plan, &held, None, |_| Ok(()))?;
        }
        self.item_info(id)
    }
    pub fn trash(&self, ids: &[String], flag: Option<&AtomicBool>) -> TrashReport {
        let mut seen = std::collections::HashSet::new();
        let mut report = TrashReport::default();
        for id in ids.iter().filter(|id| seen.insert(*id)) {
            let result = (|| -> Result<TrashedItem, Error> {
                let _lock = operations::lock(self)?;
                operations::reconcile(self)?;
                let (mut plan, held) = prepare(self, id, Request::Trash, flag)?
                    .ok_or_else(|| pending("Missing trash plan"))?;
                run(self, &mut plan, &held, flag, |_| Ok(()))?;
                Ok(TrashedItem {
                    id: id.clone(),
                    path: held.original.display().to_string(),
                })
            })();
            match result {
                Ok(item) => report.trashed.push(item),
                Err(e) => report.failed.push(TrashFailure {
                    id: id.clone(),
                    path: None,
                    code: e.code().as_str(),
                    message: e.to_string(),
                }),
            }
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ImportRequest;
    use std::{fs, os::unix::fs::symlink};

    struct Fixture {
        area: tempfile::TempDir,
        lib: Library,
        id: String,
        source: PathBuf,
        bytes: Vec<u8>,
    }
    impl Fixture {
        fn new() -> Self {
            let area = tempfile::tempdir().unwrap();
            let lib = Library::init(&area.path().join("library")).unwrap();
            let source = area.path().join("outside-source.gif");
            fs::copy(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif"),
                &source,
            )
            .unwrap();
            let bytes = fs::read(&source).unwrap();
            let r = lib.import(ImportRequest {
                sources: vec![source.clone().into()],
                ..Default::default()
            });
            Self {
                area,
                lib,
                id: r.added[0].id.clone(),
                source,
                bytes,
            }
        }
        fn plan(&self, request: Request<'_>) -> (MoveIntent, Held) {
            prepare(&self.lib, &self.id, request, None)
                .unwrap()
                .unwrap()
        }
        fn check_original_source(&self) {
            assert_eq!(fs::read(&self.source).unwrap(), self.bytes);
        }
        fn pending_count(&self) -> i64 {
            db::read(&self.lib.root)
                .unwrap()
                .query_row("SELECT count(*) FROM pending_file_operation", [], |r| {
                    r.get(0)
                })
                .unwrap()
        }
        fn current_path(&self) -> PathBuf {
            self.lib
                .root
                .join(self.lib.item_info(&self.id).unwrap().own_path.unwrap())
        }
        fn with_trash<T>(&self, f: impl FnOnce() -> T) -> T {
            struct Clear;
            impl Drop for Clear {
                fn drop(&mut self) {
                    TEST_TRASH.with(|p| p.replace(None));
                }
            }
            TEST_TRASH.with(|p| p.replace(Some(self.area.path().join("xdg/Trash"))));
            let _clear = Clear;
            f()
        }
    }
    #[test]
    fn replacement_between_precheck_and_stage_is_rolled_back_without_catalog_change() {
        let f = Fixture::new();
        let _lock = operations::lock(&f.lib).unwrap();
        let (mut p, h) = f.plan(Request::Rename("new"));
        let saved = h.original.with_file_name("held-original.gif");
        let replacement = b"replacement";
        let err = run(&f.lib, &mut p, &h, None, |point| {
            if point == Point::BeforeStage {
                fs::rename(&h.original, &saved)?;
                fs::write(&h.original, replacement)?;
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(err.code(), ErrorCode::FileOperationPending);
        assert_eq!(fs::read(&saved).unwrap(), f.bytes);
        assert_eq!(fs::read(&h.original).unwrap(), replacement);
        assert!(!h.target.exists());
        assert!(!h.stage_path.join(STAGED_FILE).exists());
        assert_eq!(f.pending_count(), 1);
        assert!(operations::reconcile(&f.lib).is_err());
        f.check_original_source();
    }
    #[test]
    fn rollback_collision_retains_unexpected_object_in_private_quarantine() {
        let f = Fixture::new();
        let _lock = operations::lock(&f.lib).unwrap();
        let (mut p, h) = f.plan(Request::Rename("new"));
        let saved = h.original.with_file_name("held-original.gif");
        let err = run(&f.lib, &mut p, &h, None, |point| {
            if point == Point::BeforeStage {
                fs::rename(&h.original, &saved)?;
                fs::write(&h.original, b"replacement")?;
            }
            if point == Point::AfterStageMove {
                fs::write(&h.original, b"occupied")?;
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(err.code(), ErrorCode::FileOperationPending);
        assert_eq!(fs::read(saved).unwrap(), f.bytes);
        assert_eq!(fs::read(&h.original).unwrap(), b"occupied");
        assert_eq!(
            fs::read(h.stage_path.join(STAGED_FILE)).unwrap(),
            b"replacement"
        );
        assert!(!h.target.exists());
        assert_eq!(f.pending_count(), 1);
        assert!(operations::reconcile(&f.lib).is_err());
        f.check_original_source();
    }
    #[test]
    fn parent_swap_cannot_redirect_a_physical_move() {
        let f = Fixture::new();
        let _lock = operations::lock(&f.lib).unwrap();
        let (mut p, h) = f.plan(Request::Rename("new"));
        let outside = f.area.path().join("unrelated");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("keep"), b"safe").unwrap();
        let old_parent = parent(&h.original).unwrap();
        let saved = old_parent.with_file_name("saved-parent");
        assert!(
            run(&f.lib, &mut p, &h, None, |point| {
                if point == Point::BeforeStage {
                    fs::rename(old_parent, &saved)?;
                    symlink(&outside, old_parent)?;
                }
                Ok(())
            })
            .is_err()
        );
        assert_eq!(
            fs::read(saved.join(leaf(&h.original).unwrap())).unwrap(),
            f.bytes
        );
        assert_eq!(fs::read(outside.join("keep")).unwrap(), b"safe");
        assert_eq!(fs::read_dir(outside).unwrap().count(), 1);
        assert_eq!(f.pending_count(), 1);
        assert!(operations::reconcile(&f.lib).is_err());
        f.check_original_source();
    }
    #[test]
    fn destination_collision_rolls_back_without_overwrite() {
        let f = Fixture::new();
        let _lock = operations::lock(&f.lib).unwrap();
        let (mut p, h) = f.plan(Request::Rename("new"));
        let err = run(&f.lib, &mut p, &h, None, |point| {
            if point == Point::AfterStage {
                fs::write(&h.target, b"collision")?;
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(err.code(), ErrorCode::Conflict);
        assert_eq!(fs::read(&h.original).unwrap(), f.bytes);
        assert_eq!(fs::read(&h.target).unwrap(), b"collision");
        assert_eq!(f.pending_count(), 0);
        assert_eq!(f.current_path(), h.original);
        f.check_original_source();
    }
    #[test]
    fn interrupted_stage_rolls_back_on_reopen_and_published_rename_finalizes_once() {
        for point in [
            Point::AfterStageMove,
            Point::AfterStage,
            Point::AfterPublish,
        ] {
            let f = Fixture::new();
            let lock = operations::lock(&f.lib).unwrap();
            let (mut p, h) = f.plan(Request::Rename("new"));
            assert!(
                run(&f.lib, &mut p, &h, None, |arrived| {
                    if arrived == point {
                        Err(pending("synthetic interruption"))
                    } else {
                        Ok(())
                    }
                })
                .is_err()
            );
            assert_eq!(f.pending_count(), 1);
            drop(lock);
            drop(h.root); // new Library instance, no retained lock
            let opened = Library::open(&f.lib.root).unwrap();
            let path = f
                .lib
                .root
                .join(opened.item_info(&f.id).unwrap().own_path.unwrap());
            let expected = if point == Point::AfterPublish {
                &h.target
            } else {
                &h.original
            };
            assert_eq!(&path, expected);
            assert_eq!(fs::read(&path).unwrap(), f.bytes);
            assert_eq!(f.pending_count(), 0);
            let revision = opened.info().unwrap().catalog_revision;
            let next = Library::open(&f.lib.root).unwrap();
            assert_eq!(next.info().unwrap().catalog_revision, revision);
            f.check_original_source();
        }
    }
    #[test]
    fn trash_cancellation_before_receipt_returns_verified_original() {
        let f = Fixture::new();
        f.with_trash(|| {
            let _lock = operations::lock(&f.lib).unwrap();
            let (mut p, h) = f.plan(Request::Trash);
            let flag = AtomicBool::new(false);
            let err = run(&f.lib, &mut p, &h, Some(&flag), |point| {
                if point == Point::AfterStage {
                    flag.store(true, Ordering::Relaxed);
                }
                Ok(())
            })
            .unwrap_err();
            assert_eq!(err.code(), ErrorCode::Cancelled);
            assert_eq!(fs::read(&h.original).unwrap(), f.bytes);
            assert!(!h.target.exists());
            assert!(!h.receipt_exists(&p).unwrap());
            assert_eq!(f.pending_count(), 0);
            f.check_original_source();
        });
    }
    #[test]
    fn interrupted_public_receipt_completes_only_verified_trash_on_reopen() {
        for point in [Point::AfterReceipt, Point::AfterPublish] {
            let f = Fixture::new();
            f.with_trash(|| {
                let lock = operations::lock(&f.lib).unwrap();
                let (mut p, h) = f.plan(Request::Trash);
                assert!(
                    run(&f.lib, &mut p, &h, None, |arrived| {
                        if arrived == point {
                            Err(pending("synthetic interruption"))
                        } else {
                            Ok(())
                        }
                    })
                    .is_err()
                );
                assert_eq!(f.pending_count(), 1);
                assert!(h.receipt_exists(&p).unwrap());
                assert!(!h.original.exists());
                drop(lock);
                let opened = Library::open(&f.lib.root).unwrap();
                assert_eq!(opened.item_info(&f.id).unwrap().state, "archived");
                assert_eq!(fs::read(&h.target).unwrap(), f.bytes);
                assert_eq!(f.pending_count(), 0);
                h.verify_receipt(&p).unwrap();
                f.check_original_source();
            });
        }
    }
    #[test]
    fn wrong_replacement_never_reaches_home_trash_or_receipt() {
        let f = Fixture::new();
        f.with_trash(|| {
            let _lock = operations::lock(&f.lib).unwrap();
            let (mut p, h) = f.plan(Request::Trash);
            let saved = h.original.with_file_name("held-original.gif");
            assert!(
                run(&f.lib, &mut p, &h, None, |point| {
                    if point == Point::BeforeStage {
                        fs::rename(&h.original, &saved)?;
                        symlink(&f.source, &h.original)?;
                    }
                    Ok(())
                })
                .is_err()
            );
            assert!(
                fs::symlink_metadata(&h.original)
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
            assert_eq!(fs::read(saved).unwrap(), f.bytes);
            assert!(!h.target.exists());
            assert!(!h.receipt_exists(&p).unwrap());
            assert_eq!(f.pending_count(), 1);
            f.check_original_source();
        });
    }
    #[test]
    fn changed_public_receipt_keeps_original_bytes_in_quarantine() {
        let f = Fixture::new();
        f.with_trash(|| {
            let lock = operations::lock(&f.lib).unwrap();
            let (mut p, h) = f.plan(Request::Trash);
            let Destination::Trash { name, .. } = &p.destination else {
                unreachable!()
            };
            let info = h.info.as_ref().unwrap().0.join(receipt_leaf(name));
            let err = run(&f.lib, &mut p, &h, None, |point| {
                if point == Point::AfterReceipt {
                    fs::write(&info, b"unrelated receipt")?;
                }
                Ok(())
            })
            .unwrap_err();
            assert_eq!(err.code(), ErrorCode::FileOperationPending);
            assert!(!h.target.exists());
            assert!(!h.original.exists());
            assert_eq!(fs::read(h.stage_path.join(STAGED_FILE)).unwrap(), f.bytes);
            assert_eq!(fs::read(&info).unwrap(), b"unrelated receipt");
            assert_eq!(f.pending_count(), 1);
            drop(lock);
            assert!(Library::open(&f.lib.root).is_err());
            assert_eq!(fs::read(h.stage_path.join(STAGED_FILE)).unwrap(), f.bytes);
            f.check_original_source();
        });
    }

    #[test]
    #[ignore = "requires a distinct, writable Linux /dev/shm tmpfs; no user trash involved"]
    fn cross_device_trash_refuses_before_moving_original() {
        let f = Fixture::new();
        let other = tempfile::tempdir_in("/dev/shm").unwrap();
        assert_ne!(
            fs::metadata(f.area.path()).unwrap().dev(),
            fs::metadata(other.path()).unwrap().dev()
        );
        struct Clear;
        impl Drop for Clear {
            fn drop(&mut self) {
                TEST_TRASH.with(|p| p.replace(None));
            }
        }
        TEST_TRASH.with(|p| p.replace(Some(other.path().join("Trash"))));
        let _clear = Clear;
        let before = f.current_path();
        let report = f.lib.trash(std::slice::from_ref(&f.id), None);
        assert!(report.trashed.is_empty());
        assert_eq!(report.failed[0].code, "unsupported_platform");
        assert_eq!(fs::read(before).unwrap(), f.bytes);
        assert_eq!(f.pending_count(), 0);
        assert_eq!(
            fs::read_dir(other.path().join("Trash/files"))
                .unwrap()
                .count(),
            0
        );
        assert_eq!(
            fs::read_dir(other.path().join("Trash/info"))
                .unwrap()
                .count(),
            0
        );
        f.check_original_source();
    }
    #[test]
    fn post_publication_replacement_is_never_moved_or_removed() {
        for (request, directory) in [
            (Request::Rename("new"), false),
            (Request::Rename("new"), true),
            (Request::Trash, false),
            (Request::Trash, true),
        ] {
            let f = Fixture::new();
            f.with_trash(|| {
                let lock = operations::lock(&f.lib).unwrap();
                let (mut p, h) = f.plan(request);
                let approved = f.area.path().join("approved-target-moved-aside.gif");
                let replacement = b"unrelated replacement";
                let err = run(&f.lib, &mut p, &h, None, |point| {
                    if point == Point::AfterPublish {
                        fs::rename(&h.target, &approved)?;
                        if directory {
                            fs::create_dir(&h.target)?;
                            fs::write(h.target.join("keep"), replacement)?;
                        } else {
                            fs::write(&h.target, replacement)?;
                        }
                    }
                    Ok(())
                })
                .unwrap_err();
                assert_eq!(err.code(), ErrorCode::FileOperationPending);
                let unchanged = || {
                    assert_eq!(fs::read(&approved).unwrap(), f.bytes);
                    if directory {
                        assert!(h.target.is_dir());
                        assert_eq!(fs::read(h.target.join("keep")).unwrap(), replacement);
                    } else {
                        assert_eq!(fs::read(&h.target).unwrap(), replacement);
                    }
                    assert!(!h.stage_path.join(STAGED_FILE).exists());
                    assert_eq!(f.pending_count(), 1);
                    f.check_original_source();
                };
                unchanged();
                drop(lock);
                assert!(Library::open(&f.lib.root).is_err());
                unchanged();
            });
        }
    }
}
