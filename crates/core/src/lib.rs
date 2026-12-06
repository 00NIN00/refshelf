mod db;
mod error;
mod library;

pub use error::{Error, ErrorCode};
pub use library::{API_VERSION, FORMAT_VERSION, Library, LibraryInfo};

#[cfg(test)]
mod tests;
