use crate::Library;
#[cfg(not(any(windows, target_os = "linux")))]
use crate::{Error, ErrorCode};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

#[derive(Default)]
pub struct UpdateRequest<'a> {
    pub source_id: Option<String>,
    /// Defaults to full validation for existing CLI/core callers.
    pub video_validation: Option<crate::VideoValidation>,
    pub ffmpeg: Option<PathBuf>,
    pub heif_directory: Option<PathBuf>,
    pub cancel: Option<&'a AtomicBool>,
    pub progress: Option<&'a dyn Fn(&Path)>,
    pub source_progress: Option<&'a dyn Fn(SourceProgress)>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourcePhase {
    Discovering,
    Indexing,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct SourceProgress {
    pub phase: SourcePhase,
    pub attempted: usize,
    pub source_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_attempted: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_total: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct UpdateFailure {
    pub source_id: String,
    pub path: String,
    pub code: &'static str,
    pub message: String,
}
#[derive(Debug, Default, Serialize)]
pub struct UpdateReport {
    pub scanned: usize,
    pub added: usize,
    pub updated: usize,
    pub failures: Vec<UpdateFailure>,
    pub warnings: Vec<UpdateFailure>,
}

impl Library {
    #[cfg(not(any(windows, target_os = "linux")))]
    pub fn update(&self, _: UpdateRequest<'_>) -> Result<UpdateReport, Error> {
        Err(Error::new(
            ErrorCode::UnsupportedPlatform,
            "Source indexing requires Windows",
        ))
    }
}

#[cfg(any(windows, target_os = "linux"))]
#[path = "sync-windows.rs"]
pub(crate) mod windows;
