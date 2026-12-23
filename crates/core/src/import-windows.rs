use std::{
    fs::{self, File},
    io,
    path::Path,
};

use rusqlite::{Connection, OptionalExtension};

use super::{
    ImportInput, ImportPhase, ImportRequest, ImportedItem, Outcome, Reporter, VideoValidation,
};
use crate::{
    Error, ErrorCode, Library, db, identity,
    library::recovery::valid_destination_name,
    media,
    operations::{self, ImportIntent, Intent},
};

fn owned_duplicate(
    library: &Library,
    connection: &Connection,
    fingerprint: &str,
    size: u64,
    request: &ImportRequest<'_>,
    progress: &mut Reporter<'_>,
) -> Result<Option<ImportedItem>, Error> {
    let candidate: Option<(String, String, String)> = connection
        .query_row(
            "SELECT id, own_path, state FROM cards WHERE fingerprint=?1 AND own_path IS NOT NULL",
            [fingerprint],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((id, owned, state)) = candidate else {
        return Ok(None);
    };
    let stale = |message| {
        Error::new(
            ErrorCode::Conflict,
            format!("Own card {id} needs repair: {message}"),
        )
    };
    if state != "available" {
        return Err(stale("not available".to_owned()));
    }
    let path = operations::own_file(library, &owned).map_err(|error| stale(error.to_string()))?;
    let mut existing = identity::open(&path).map_err(|error| stale(error.to_string()))?;
    let initial = identity::stamp(&existing)?;
    if initial.size != size
        || identity::stream_with_progress(
            &mut existing,
            io::sink(),
            || request.check_cancel(),
            progress.bytes(ImportPhase::Verifying, size),
        )? != (fingerprint.to_owned(), size)
    {
        return Err(stale("its file bytes differ".to_owned()));
    }
    identity::unchanged(&path, &existing, &initial)?;
    Ok(Some((Outcome::Duplicate, id, owned)))
}

struct Candidate {
    id: String,
    state: String,
    external_path: Option<String>,
}

fn select_card(
    connection: &Connection,
    source: &Path,
    fingerprint: &str,
) -> Result<Option<Candidate>, Error> {
    let mut statement = connection.prepare(
        "SELECT id, state, external_path FROM cards WHERE own_path IS NULL AND
            ((state='archived' AND archived_fingerprint=?1) OR
             (state!='archived' AND external_path IS NOT NULL AND fingerprint=?1))
         ORDER BY id",
    )?;
    let matches: Vec<Candidate> = statement
        .query_map([fingerprint], |row| {
            Ok(Candidate {
                id: row.get(0)?,
                state: row.get(1)?,
                external_path: row.get(2)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    if matches.len() <= 1 {
        return Ok(matches.into_iter().next());
    }
    let mut exact = matches.into_iter().filter(|item| {
        item.state != "archived"
            && item.external_path.as_deref().is_some_and(|path| {
                let path = Path::new(path);
                operations::require_windows_disk(path).is_ok()
                    && fs::canonicalize(path).is_ok_and(|path| path == source)
            })
    });
    if let Some(item) = exact.next()
        && exact.next().is_none()
    {
        return Ok(Some(item));
    }
    Err(Error::new(
        ErrorCode::Conflict,
        "Several existing cards match the content; import cannot select one",
    ))
}

fn guard_external(
    candidate: &Candidate,
    expected: &(String, u64),
    request: &ImportRequest<'_>,
    progress: &mut Reporter<'_>,
) -> Result<Option<File>, Error> {
    let Some(path) = candidate
        .external_path
        .as_deref()
        .filter(|_| candidate.state != "archived")
    else {
        return Ok(None);
    };
    let path = Path::new(path);
    if !path.is_absolute() {
        return Err(Error::new(
            ErrorCode::InvalidCatalog,
            "External card path is not absolute",
        ));
    }
    let mut file = match identity::open(path) {
        Ok(file) => file,
        Err(error) => {
            if fs::symlink_metadata(path).is_err_and(|metadata_error| {
                metadata_error.kind() == io::ErrorKind::NotFound
                    || candidate.state == "source_unavailable"
            }) {
                return Ok(None);
            }
            return Err(error);
        }
    };
    let initial = identity::stamp(&file)?;
    if initial.size != expected.1
        || identity::stream_with_progress(
            &mut file,
            io::sink(),
            || request.check_cancel(),
            progress.bytes(ImportPhase::Verifying, expected.1),
        )? != *expected
    {
        return Err(Error::new(
            ErrorCode::Conflict,
            format!(
                "External card {} no longer matches its file: {}",
                candidate.id,
                path.display()
            ),
        ));
    }
    identity::unchanged(path, &file, &initial)?;
    Ok(Some(file))
}

// Import is sequential. Reuse up to 2 MiB of the first, already hashed read
// for the staged copy; a duplicate still returns before any staging writes.
const SMALL_IMPORT_BUFFER: u64 = 2 * 1024 * 1024;

enum FirstPass {
    Buffered {
        bytes: Vec<u8>,
        limit: usize,
        overflowed: bool,
    },
    Streaming,
}

impl FirstPass {
    fn for_size(size: u64) -> Self {
        if size <= SMALL_IMPORT_BUFFER {
            let limit = size as usize;
            Self::Buffered {
                bytes: Vec::with_capacity(limit),
                limit,
                overflowed: false,
            }
        } else {
            Self::Streaming
        }
    }

    #[cfg(all(test, windows))]
    fn is_buffered(&self) -> bool {
        matches!(self, Self::Buffered { .. })
    }
}

impl io::Write for FirstPass {
    fn write(&mut self, input: &[u8]) -> io::Result<usize> {
        if let Self::Buffered {
            bytes,
            limit,
            overflowed,
        } = self
        {
            if input.len() > *limit - bytes.len() {
                // In the normal path the source is pinned without write share.
                // Keep the memory bound even if the device reports more data.
                *overflowed = true;
                return Err(io::ErrorKind::InvalidData.into());
            }
            bytes.extend_from_slice(input);
        }
        Ok(input.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn copy_to_stage(
    source: &mut File,
    output: &mut impl io::Write,
    request: &ImportRequest<'_>,
    expected: &(String, u64),
    progress: impl FnMut(u64),
) -> Result<(), Error> {
    if identity::stream_with_progress(source, output, || request.check_cancel(), progress)?
        == *expected
    {
        Ok(())
    } else {
        Err(Error::new(
            ErrorCode::SourceChanged,
            "Source bytes changed during copy",
        ))
    }
}

pub(super) fn import_one(
    library: &Library,
    request: &ImportRequest<'_>,
    input: &ImportInput,
    mode: VideoValidation,
    progress: &mut Reporter<'_>,
) -> Result<ImportedItem, Error> {
    if !library.writable {
        return Err(Error::new(
            ErrorCode::AccessDenied,
            "The library was opened read-only",
        ));
    }
    #[cfg(target_os = "linux")]
    let _source_guard = identity::open(&input.path)?;
    #[cfg(target_os = "linux")]
    let root_guards = identity::directories(&library.root)?;
    #[cfg(target_os = "linux")]
    let root_guard = root_guards
        .last()
        .ok_or_else(|| Error::new(ErrorCode::Storage, "Missing library root handle"))?;
    #[cfg(target_os = "linux")]
    let staging_guard = refshelf_platform_linux::open_directory_at(root_guard, "staging".as_ref())?;
    #[cfg(target_os = "linux")]
    let media_guard = refshelf_platform_linux::open_directory_at(root_guard, "media".as_ref())?;
    let source = fs::canonicalize(&input.path).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            Error::new(
                ErrorCode::SourceUnavailable,
                format!("Source is missing: {}", input.path.display()),
            )
        } else {
            error.into()
        }
    })?;
    let name = input
        .name
        .as_deref()
        .or_else(|| input.path.file_name().and_then(|name| name.to_str()))
        .filter(|name| valid_destination_name(name) && name.encode_utf16().count() <= 255)
        .ok_or_else(|| {
            Error::new(
                ErrorCode::InvalidName,
                "Source does not have a portable file name",
            )
        })?;
    let mut file = identity::open(&source)?;
    let initial = identity::stamp(&file)?;
    media::reject_obvious_quicktime(&mut file, initial.size)?;
    let mut first_pass = FirstPass::for_size(initial.size);
    let expected = identity::stream_with_progress(
        &mut file,
        &mut first_pass,
        || request.check_cancel(),
        progress.bytes(ImportPhase::Hashing, initial.size),
    )
    .map_err(|error| {
        if matches!(
            &first_pass,
            FirstPass::Buffered {
                overflowed: true,
                ..
            }
        ) {
            Error::new(
                ErrorCode::SourceChanged,
                "Source size changed during reading",
            )
        } else {
            error
        }
    })?;
    if expected.1 != initial.size {
        return Err(Error::new(
            ErrorCode::SourceChanged,
            "Source size changed during reading",
        ));
    }
    identity::unchanged(&input.path, &file, &initial)?;
    #[cfg(target_os = "linux")]
    let stage_name: String;
    {
        let _guard = operations::lock(library)?;
        operations::reconcile(library)?;
        let connection = db::read(&library.root)?;
        if let Some(result) = owned_duplicate(
            library,
            &connection,
            &expected.0,
            expected.1,
            request,
            progress,
        )? {
            identity::unchanged(&input.path, &file, &initial)?;
            return Ok(result);
        }
        operations::require_assignments(&connection, &request.tags, &request.collections)?;
        #[cfg(target_os = "linux")]
        {
            stage_name = connection.query_row(
                "SELECT 'p03-import-' || lower(hex(randomblob(16)))",
                [],
                |row| row.get(0),
            )?;
        }
    }

    #[cfg(windows)]
    let mut stage = tempfile::Builder::new()
        .prefix("p03-import-")
        .tempfile_in(operations::staged(library)?)?;
    #[cfg(windows)]
    let stage_writer = stage.as_file_mut();
    #[cfg(target_os = "linux")]
    let mut stage_writer_file =
        refshelf_platform_linux::create_new_at(&staging_guard, stage_name.as_ref())?;
    #[cfg(target_os = "linux")]
    let stage_writer = &mut stage_writer_file;
    let copying = progress.bytes(ImportPhase::Copying, expected.1);
    match first_pass {
        FirstPass::Buffered { bytes, .. } => {
            use io::Write;
            let mut copying = copying;
            let mut written = 0;
            for chunk in bytes.chunks(64 * 1024) {
                request.check_cancel()?;
                stage_writer.write_all(chunk)?;
                written += chunk.len() as u64;
                copying(written);
            }
        }
        FirstPass::Streaming => {
            copy_to_stage(&mut file, stage_writer, request, &expected, copying)?;
        }
    }
    stage_writer.sync_all()?;
    #[cfg(windows)]
    let stage = stage.into_temp_path();
    // Never use a path-based TempPath destructor on Linux: an external swap
    // could otherwise cause it to remove the replacement. Uncertain stage data
    // remains for manual inspection; successful publication consumes it.
    #[cfg(target_os = "linux")]
    let stage = library.root.join("staging").join(&stage_name);
    #[cfg(target_os = "linux")]
    {
        operations::check_linux_directory(&library.root, root_guard)?;
        operations::check_linux_directory(&library.root.join("staging"), &staging_guard)?;
    }
    let staged_file = identity::verify_with_progress(
        &stage,
        &expected.0,
        expected.1,
        progress.bytes(ImportPhase::Verifying, expected.1),
    )?;
    let staged_stamp = identity::stamp(&staged_file)?;
    #[cfg(target_os = "linux")]
    if identity::stamp(&stage_writer_file)?.id != staged_stamp.id {
        return Err(Error::new(
            ErrorCode::SourceChanged,
            "Staged import identity changed",
        ));
    }
    progress.phase(ImportPhase::Validating);
    let validated = media::validate_with_mode(&stage, request, mode)?;

    let _guard = operations::lock(library)?;
    operations::reconcile(library)?;
    let connection = db::read(&library.root)?;
    if let Some(result) = owned_duplicate(
        library,
        &connection,
        &expected.0,
        expected.1,
        request,
        progress,
    )? {
        identity::unchanged(&input.path, &file, &initial)?;
        return Ok(result);
    }
    operations::require_assignments(&connection, &request.tags, &request.collections)?;
    let selected = select_card(&connection, &source, &expected.0)?;
    let _external_guard = match &selected {
        Some(candidate) => guard_external(candidate, &expected, request, progress)?,
        None => None,
    };
    progress.phase(ImportPhase::Saving);
    let directory: String =
        connection.query_row("SELECT lower(hex(randomblob(16)))", [], |row| row.get(0))?;
    let existing = selected.is_some();
    let (id, status) = match selected {
        Some(candidate) if candidate.state == "archived" => (candidate.id, Outcome::Restored),
        Some(candidate) => (candidate.id, Outcome::Promoted),
        None => (directory.clone(), Outcome::Added),
    };
    let media_root = library.root.join("media");
    identity::folder(&media_root)?;
    let target = format!("media/{directory}/{name}");
    #[cfg(windows)]
    let stage_name = stage
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            Error::new(
                ErrorCode::Storage,
                "Could not read the generated staging name",
            )
        })?
        .to_owned();
    identity::unchanged(&stage, &staged_file, &staged_stamp)?;
    identity::unchanged(&input.path, &file, &initial)?;
    request.check_cancel()?;
    #[cfg(windows)]
    {
        fs::create_dir(media_root.join(&directory))?;
        drop(staged_file);
        stage.keep().map_err(|error| error.error)?;
    }
    #[cfg(target_os = "linux")]
    let target_guard = {
        operations::check_linux_directory(&library.root, root_guard)?;
        operations::check_linux_directory(&media_root, &media_guard)?;
        operations::check_linux_directory(&library.root.join("staging"), &staging_guard)?;
        refshelf_platform_linux::create_directory_at(&media_guard, directory.as_ref())?
    };
    let intent = Intent::Import(ImportIntent {
        id: id.clone(),
        existing,
        stage: stage_name,
        name: name.into(),
        target: target.clone(),
        fingerprint: expected.0,
        size: expected.1,
        media_type: validated.kind.into(),
        width: validated.width,
        height: validated.height,
        tags: request.tags.clone(),
        collections: request.collections.clone(),
    });
    #[cfg(windows)]
    operations::run(library, &intent, &staged_stamp)?;
    #[cfg(target_os = "linux")]
    operations::run_import_anchored(
        library,
        &intent,
        &staged_stamp,
        root_guard,
        &staging_guard,
        &target_guard,
    )?;
    Ok((status, id, target))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::{
        io::Write, os::windows::fs::OpenOptionsExt, path::PathBuf, sync::atomic::AtomicBool,
    };

    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../work/assets/orbit.gif")
    }

    #[test]
    fn changing_source_is_not_false_success() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("source.gif");
        fs::copy(fixture(), &path).unwrap();
        let lib = Library::init(&dir.path().join("library")).unwrap();
        let base =
            identity::stream(&mut identity::open(&path).unwrap(), io::sink(), || Ok(())).unwrap();
        let mut writer = fs::OpenOptions::new()
            .append(true)
            .share_mode(1 | 2)
            .open(&path)
            .unwrap();
        writer.write_all(b"changed").unwrap();
        let result = lib.import(ImportRequest {
            sources: vec![path.clone().into()],
            ..Default::default()
        });
        assert!(result.added.is_empty());
        assert_eq!(result.failed[0].code, "access_denied");
        drop(writer);
        let mut file = identity::open(&path).unwrap();
        let error = copy_to_stage(
            &mut file,
            &mut io::sink(),
            &ImportRequest::default(),
            &base,
            |_| {},
        )
        .unwrap_err();
        assert_eq!(error.code(), ErrorCode::SourceChanged);
        assert_eq!(lib.info().unwrap().catalog_revision, 0);
        assert_eq!(fs::read_dir(lib.root.join("media")).unwrap().count(), 0);
    }

    #[test]
    fn qt_only_is_rejected_before_catalog_work_and_mixed_brand_still_deduplicates() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::init(&dir.path().join("library")).unwrap();
        let src = dir.path().join("synthetic.mp4");
        let mut f = File::create(&src).unwrap();
        f.write_all(b"\0\0\0\x14ftypqt  \0\0\0\0qt  ").unwrap();
        f.set_len(if std::env::var_os("REFSHELF_TEST_LARGE_QT").is_some() {
            128 * 1024 * 1024
        } else {
            4096
        })
        .unwrap();
        drop(f);
        let run = |tags: Vec<String>| {
            lib.import_with_video_validation(
                ImportRequest {
                    sources: vec![src.clone().into()],
                    tags,
                    ..Default::default()
                },
                VideoValidation::Quick,
            )
        };
        let start = std::time::Instant::now();
        assert_eq!(run(vec![]).failed[0].code, "unsupported_media");
        eprintln!("synthetic QT-only rejection: {:?}", start.elapsed());
        // A definitely unsupported source must not enter the catalog/staging path.
        assert_eq!(
            run(vec!["no-such-tag".into()]).failed[0].code,
            "unsupported_media"
        );
        assert_eq!(lib.info().unwrap().catalog_revision, 0);
        fs::write(&src, b"\0\0\0\x14ftypqt  \0\0\0\0mp42\0\0\0\x08free").unwrap();
        assert_eq!(run(vec![]).added.len(), 1);
        assert_eq!(run(vec!["no-such-tag".into()]).duplicate.len(), 1);
    }
    #[test]
    fn usb_import_bounds_first_pass_and_preserves_owned_bytes() {
        assert!(FirstPass::for_size(SMALL_IMPORT_BUFFER).is_buffered());
        assert!(!FirstPass::for_size(SMALL_IMPORT_BUFFER + 1).is_buffered());
        let mut bounded = FirstPass::for_size(1);
        bounded.write_all(b"a").unwrap();
        assert!(bounded.write_all(b"b").is_err());

        let dir = tempfile::tempdir().unwrap();
        let library = Library::init(&dir.path().join("library")).unwrap();
        let small = dir.path().join("small.mp4");
        let large = dir.path().join("large.mp4");
        let header = b"\0\0\0\x14ftypisom\0\0\0\0mp42\0\0\0\x09mdat\0";
        fs::write(&small, header).unwrap();
        let mut f = File::create(&large).unwrap();
        f.write_all(header).unwrap();
        f.set_len(SMALL_IMPORT_BUFFER + 1).unwrap();
        drop(f);
        let run = |sources, tags| {
            library.import_with_video_validation(
                ImportRequest {
                    sources,
                    tags,
                    ..Default::default()
                },
                VideoValidation::Quick,
            )
        };
        let mut tested_source_lock = false;
        let report = library.import_with_progress(
            ImportRequest {
                sources: vec![small.clone().into(), large.clone().into()],
                ..Default::default()
            },
            VideoValidation::Quick,
            |progress| {
                if progress.file_index == 0
                    && matches!(progress.phase, ImportPhase::Copying)
                    && progress.bytes_done == Some(0)
                {
                    assert!(
                        fs::OpenOptions::new()
                            .append(true)
                            .share_mode(1 | 2)
                            .open(&small)
                            .is_err()
                    );
                    tested_source_lock = true;
                }
            },
        );
        assert!(tested_source_lock);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(report.added.len(), 2);
        for (result, path) in report.added.iter().zip([&small, &large]) {
            assert_eq!(
                fs::read(library.root.join(&result.own_path)).unwrap(),
                fs::read(path).unwrap()
            );
        }
        let staging = operations::staged(&library).unwrap();
        let stage_names = || {
            fs::read_dir(&staging)
                .unwrap()
                .map(|entry| entry.unwrap().file_name())
                .collect::<Vec<_>>()
        };
        assert_eq!(stage_names(), ["p03.lock"]);
        let duplicate = run(vec![small.into(), large.into()], vec!["unknown-tag".into()]);
        assert!(duplicate.failed.is_empty());
        assert_eq!(duplicate.duplicate.len(), 2);
        assert_eq!(stage_names(), ["p03.lock"]);
    }

    #[test]
    fn disk_full_keeps_source() {
        struct FullDisk;
        impl Write for FullDisk {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::StorageFull.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source.gif");
        let bytes = fs::read(fixture()).unwrap();
        fs::write(&source, &bytes).unwrap();
        let mut file = identity::open(&source).unwrap();
        let expected = identity::stream(&mut file, io::sink(), || Ok(())).unwrap();
        let error = copy_to_stage(
            &mut file,
            &mut FullDisk,
            &ImportRequest::default(),
            &expected,
            |_| {},
        )
        .unwrap_err();
        assert_eq!(error.code(), ErrorCode::NoSpace);
        assert_eq!(fs::read(source).unwrap(), bytes);
    }

    #[test]
    fn cancelled_batch_does_not_create_owned_files() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::init(dir.path()).unwrap();
        let cancelled = AtomicBool::new(true);
        let report = library.import(ImportRequest {
            sources: vec![fixture().into()],
            cancel: Some(&cancelled),
            ..Default::default()
        });
        assert_eq!(report.failed[0].code, "cancelled");
        assert_eq!(library.info().unwrap().catalog_revision, 0);
        assert_eq!(fs::read_dir(dir.path().join("media")).unwrap().count(), 0);
    }
}
