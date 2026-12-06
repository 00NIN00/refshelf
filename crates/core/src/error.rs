use std::{fmt, io};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ErrorCode {
    NotFound,
    AlreadyExists,
    IncompatibleFormat,
    NewerSchema,
    UnsupportedSchema,
    InvalidCatalog,
    IntegrityFailed,
    AccessDenied,
    NoSpace,
    Busy,
    Storage,
    MigrationFailed,
}

impl ErrorCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotFound => "library_not_found",
            Self::AlreadyExists => "already_exists",
            Self::IncompatibleFormat => "incompatible_format",
            Self::NewerSchema => "newer_schema",
            Self::UnsupportedSchema => "unsupported_schema",
            Self::InvalidCatalog => "invalid_catalog",
            Self::IntegrityFailed => "integrity_failed",
            Self::AccessDenied => "access_denied",
            Self::NoSpace => "no_space",
            Self::Busy => "busy",
            Self::Storage => "storage_error",
            Self::MigrationFailed => "migration_failed",
        }
    }

    pub const fn exit_code(self) -> u8 {
        match self {
            Self::NotFound | Self::AlreadyExists => 3,
            Self::IncompatibleFormat | Self::NewerSchema | Self::UnsupportedSchema => 4,
            Self::InvalidCatalog | Self::IntegrityFailed => 5,
            Self::AccessDenied | Self::NoSpace | Self::Busy | Self::Storage => 6,
            Self::MigrationFailed => 7,
        }
    }
}

#[derive(Debug)]
pub struct Error {
    code: ErrorCode,
    message: String,
}

impl Error {
    pub(crate) fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub const fn code(&self) -> ErrorCode {
        self.code
    }
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        let code = match error.kind() {
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                ErrorCode::AccessDenied
            }
            io::ErrorKind::StorageFull => ErrorCode::NoSpace,
            io::ErrorKind::AlreadyExists => ErrorCode::AlreadyExists,
            _ => ErrorCode::Storage,
        };
        Self::new(code, error.to_string())
    }
}

impl From<rusqlite::Error> for Error {
    fn from(error: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode as Sql;
        let code = match error.sqlite_error_code() {
            Some(Sql::DatabaseBusy | Sql::DatabaseLocked) => ErrorCode::Busy,
            Some(Sql::PermissionDenied | Sql::ReadOnly | Sql::AuthorizationForStatementDenied) => {
                ErrorCode::AccessDenied
            }
            Some(Sql::DiskFull) => ErrorCode::NoSpace,
            Some(Sql::DatabaseCorrupt | Sql::NotADatabase | Sql::Unknown) => {
                ErrorCode::InvalidCatalog
            }
            _ => ErrorCode::Storage,
        };
        Self::new(code, error.to_string())
    }
}
