mod availability;
mod backup;
mod catalog;
mod collections;
mod db;
mod error;
#[cfg(windows)]
pub mod exchange_native;
#[cfg(target_os = "linux")]
#[path = "exchange-linux.rs"]
pub mod exchange_native;
#[cfg(target_os = "linux")]
#[path = "thumbnail-linux.rs"]
mod thumbnail_linux;
#[cfg(windows)]
pub use exchange_native::thumbnail_png;
#[cfg(target_os = "linux")]
pub use thumbnail_linux::thumbnail_png;
mod export;
#[cfg(windows)]
mod identity;
#[cfg(target_os = "linux")]
#[path = "identity-linux.rs"]
mod identity;
mod import;
mod item;
mod library;
#[cfg(target_os = "linux")]
#[path = "move-linux.rs"]
mod linux_move;
#[cfg(any(windows, target_os = "linux"))]
mod media;
mod notifications;
#[cfg(any(windows, target_os = "linux"))]
mod operations;
mod query;
#[cfg(target_os = "linux")]
mod snapshot_linux;
mod snapshot_restore;
mod sources;
mod sync;
mod tags;
mod trash;

pub const CATALOG_SCHEMA_VERSION: i64 = db::SCHEMA_VERSION;

pub use availability::CleanupResult;
#[cfg(target_os = "linux")]
pub use backup::BackupDailyRetention;
pub use backup::{BackupInfo, BackupKind};
pub use catalog::{
    AssignmentPatch, ItemMetadataEdit, ItemMetadataSummary, ItemNoteSummary, NamedEntity,
};
pub use collections::SmartCollection;
pub use error::{Error, ErrorCode};
pub use export::{ExportFailure, ExportFile, ExportReport};
pub use import::{
    ImportFailure, ImportInput, ImportPhase, ImportProgress, ImportReport, ImportRequest, Imported,
    VideoValidation,
};
pub use item::{ItemInfo, ItemPreviewInfo};
pub use library::{API_VERSION, FORMAT_VERSION, Library, LibraryInfo};
pub use notifications::Notification;
pub use query::{
    CatalogSelection, CatalogSort, MatchMode, Page, PageCursor, PageDirection, QuerySpec,
    SearchResult, SelectionItem, TagLogic,
};
pub use snapshot_restore::{RestoreIssue, RestoreReport};
pub use sources::Source;
pub use sync::{SourcePhase, SourceProgress, UpdateFailure, UpdateReport, UpdateRequest};
pub use trash::{TrashFailure, TrashReport, TrashedItem};

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "catalog-tests.rs"]
mod catalog_tests;

#[cfg(all(test, windows))]
#[path = "source-regression-tests.rs"]
mod source_regression_tests;

#[cfg(test)]
#[path = "performance-tests.rs"]
mod performance_tests;
