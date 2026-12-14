mod catalog;
mod collections;
mod db;
mod error;
#[cfg(windows)]
mod identity;
mod import;
mod item;
mod library;
#[cfg(windows)]
mod media;
#[cfg(windows)]
mod operations;
mod query;
mod tags;

pub use catalog::{AssignmentPatch, NamedEntity};
pub use collections::SmartCollection;
pub use error::{Error, ErrorCode};
pub use import::{ImportFailure, ImportInput, ImportReport, ImportRequest, Imported};
pub use item::ItemInfo;
pub use library::{API_VERSION, FORMAT_VERSION, Library, LibraryInfo};
pub use query::{MatchMode, Page, PageCursor, QuerySpec, SearchResult};

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "catalog-tests.rs"]
mod catalog_tests;
