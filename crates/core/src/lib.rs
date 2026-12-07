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

pub use error::{Error, ErrorCode};
pub use import::{ImportFailure, ImportInput, ImportReport, ImportRequest, Imported};
pub use item::ItemInfo;
pub use library::{API_VERSION, FORMAT_VERSION, Library, LibraryInfo};

#[cfg(test)]
mod tests;
