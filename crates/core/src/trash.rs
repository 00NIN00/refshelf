#[cfg(not(any(windows, target_os = "linux")))]
use crate::Library;
use serde::Serialize;
#[cfg(not(any(windows, target_os = "linux")))]
use std::sync::atomic::AtomicBool;

#[derive(Debug, Serialize)]
pub struct TrashedItem {
    pub id: String,
    pub path: String,
}
#[derive(Debug, Serialize)]
pub struct TrashFailure {
    pub id: String,
    pub path: Option<String>,
    pub code: &'static str,
    pub message: String,
}
#[derive(Debug, Default, Serialize)]
pub struct TrashReport {
    pub trashed: Vec<TrashedItem>,
    pub failed: Vec<TrashFailure>,
}

#[cfg(not(any(windows, target_os = "linux")))]
impl Library {
    pub fn trash(&self, ids: &[String], _: Option<&AtomicBool>) -> TrashReport {
        TrashReport {
            trashed: Vec::new(),
            failed: ids
                .iter()
                .map(|id| TrashFailure {
                    id: id.clone(),
                    path: None,
                    code: "unsupported_platform",
                    message: "Recycle Bin requires Windows".into(),
                })
                .collect(),
        }
    }
}

#[cfg(windows)]
#[path = "trash-windows.rs"]
mod windows;

#[cfg(target_os = "linux")]
#[path = "trash-linux.rs"]
pub(crate) mod linux;
