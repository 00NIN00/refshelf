use serde::Serialize;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

use crate::{Error, ErrorCode, Library};

#[derive(Debug)]
pub struct ImportInput {
    pub path: PathBuf,
    /// Optional original name when an adapter received the source into a temporary file.
    pub name: Option<String>,
}

impl From<PathBuf> for ImportInput {
    fn from(path: PathBuf) -> Self {
        Self { path, name: None }
    }
}

/// Checks only the video container signature (Quick) or decodes its streams (Full).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VideoValidation {
    Quick,
    Full,
}

/// Milestones of one import input. Byte counts are specific to a single pass.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportPhase {
    Starting,
    Hashing,
    Copying,
    Verifying,
    Validating,
    Saving,
    Finished,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct ImportProgress {
    pub file_index: usize,
    pub total_files: usize,
    pub completed_files: usize,
    pub phase: ImportPhase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes_done: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes_total: Option<u64>,
}

struct Reporter<'a> {
    index: usize,
    total: usize,
    emit: Option<&'a mut dyn FnMut(ImportProgress)>,
}
impl Reporter<'_> {
    fn send(&mut self, phase: ImportPhase, bytes: Option<(u64, u64)>) {
        if let Some(emit) = &mut self.emit {
            emit(ImportProgress {
                file_index: self.index,
                total_files: self.total,
                completed_files: self.index + usize::from(matches!(phase, ImportPhase::Finished)),
                phase,
                bytes_done: bytes.map(|(done, _)| done),
                bytes_total: bytes.map(|(_, total)| total),
            });
        }
    }
    fn phase(&mut self, phase: ImportPhase) {
        self.send(phase, None);
    }
    #[cfg(any(windows, target_os = "linux"))]
    fn bytes(&mut self, phase: ImportPhase, total: u64) -> impl FnMut(u64) + '_ {
        use std::time::{Duration, Instant};
        let enabled = self.emit.is_some();
        let mut last = None;
        self.send(phase, Some((0, total)));
        move |done| {
            if !enabled || done > total {
                return;
            }
            let now = Instant::now();
            if done == total
                || last.is_none_or(|last| now.duration_since(last) >= Duration::from_millis(125))
            {
                self.send(phase, Some((done, total)));
                last = Some(now);
            }
        }
    }
}

#[derive(Debug, Default)]
pub struct ImportRequest<'a> {
    pub sources: Vec<ImportInput>,
    pub tags: Vec<String>,
    pub collections: Vec<String>,
    pub ffmpeg: Option<PathBuf>,
    pub heif_directory: Option<PathBuf>,
    pub cancel: Option<&'a AtomicBool>,
}

impl ImportRequest<'_> {
    pub(crate) fn check_cancel(&self) -> Result<(), Error> {
        if self
            .cancel
            .is_some_and(|cancel| cancel.load(Ordering::Relaxed))
        {
            Err(Error::new(ErrorCode::Cancelled, "Import was cancelled"))
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Imported {
    pub index: usize,
    pub source: String,
    pub id: String,
    pub own_path: String,
    pub restored: bool,
}

#[derive(Debug, Serialize)]
pub struct ImportFailure {
    pub index: usize,
    pub source: String,
    pub original_name: Option<String>,
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Default, Serialize)]
pub struct ImportReport {
    pub added: Vec<Imported>,
    pub promoted: Vec<Imported>,
    pub duplicate: Vec<Imported>,
    pub failed: Vec<ImportFailure>,
}

impl Library {
    pub fn import(&self, request: ImportRequest<'_>) -> ImportReport {
        self.import_with_video_validation(request, VideoValidation::Full)
    }

    pub fn import_with_video_validation(
        &self,
        request: ImportRequest<'_>,
        mode: VideoValidation,
    ) -> ImportReport {
        self.import_batch(request, mode, None)
    }

    /// The observer receives progress only; it cannot change the import result.
    pub fn import_with_progress(
        &self,
        request: ImportRequest<'_>,
        mode: VideoValidation,
        mut on_progress: impl FnMut(ImportProgress),
    ) -> ImportReport {
        self.import_batch(request, mode, Some(&mut on_progress))
    }

    fn import_batch(
        &self,
        request: ImportRequest<'_>,
        mode: VideoValidation,
        emit: Option<&mut dyn FnMut(ImportProgress)>,
    ) -> ImportReport {
        let mut report = ImportReport::default();
        let mut progress = Reporter {
            index: 0,
            total: request.sources.len(),
            emit,
        };
        for (index, input) in request.sources.iter().enumerate() {
            progress.index = index;
            progress.phase(ImportPhase::Starting);
            let source = input.path.to_string_lossy().into_owned();
            let result = request
                .check_cancel()
                .and_then(|()| import_one(self, &request, input, mode, &mut progress));
            match result {
                Ok((status, id, own_path)) => {
                    let restored = matches!(status, Outcome::Restored);
                    let results = match status {
                        Outcome::Added => &mut report.added,
                        Outcome::Promoted | Outcome::Restored => &mut report.promoted,
                        Outcome::Duplicate => &mut report.duplicate,
                    };
                    results.push(Imported {
                        index,
                        source,
                        id,
                        own_path,
                        restored,
                    });
                }
                Err(error) => report.failed.push(ImportFailure {
                    index,
                    source,
                    original_name: input.name.clone(),
                    code: error.code().as_str(),
                    message: error.to_string(),
                }),
            }
            progress.phase(ImportPhase::Finished);
        }
        report
    }
}

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
enum Outcome {
    Added,
    Promoted,
    Restored,
    Duplicate,
}

type ImportedItem = (Outcome, String, String);

#[cfg(not(any(windows, target_os = "linux")))]
fn import_one(
    _: &Library,
    _: &ImportRequest<'_>,
    _: &ImportInput,
    _: VideoValidation,
    _: &mut Reporter<'_>,
) -> Result<ImportedItem, Error> {
    Err(Error::new(
        ErrorCode::UnsupportedPlatform,
        "Media import requires Windows",
    ))
}

#[cfg(any(windows, target_os = "linux"))]
#[path = "import-windows.rs"]
mod windows;

#[cfg(any(windows, target_os = "linux"))]
use windows::import_one;
