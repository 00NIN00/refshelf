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
        let mut report = ImportReport::default();
        for (index, input) in request.sources.iter().enumerate() {
            let source = input.path.to_string_lossy().into_owned();
            let result = request
                .check_cancel()
                .and_then(|()| import_one(self, &request, input, mode));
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
        }
        report
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
enum Outcome {
    Added,
    Promoted,
    Restored,
    Duplicate,
}

type ImportedItem = (Outcome, String, String);

#[cfg(not(windows))]
fn import_one(
    _: &Library,
    _: &ImportRequest<'_>,
    _: &ImportInput,
    _: VideoValidation,
) -> Result<ImportedItem, Error> {
    Err(Error::new(
        ErrorCode::UnsupportedPlatform,
        "Media import requires Windows",
    ))
}

#[cfg(windows)]
#[path = "import-windows.rs"]
mod windows;

#[cfg(windows)]
use windows::import_one;
