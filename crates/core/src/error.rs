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
    BackupFailed,
    RecoveryRequired,
    NoRecoveryNeeded,
    InvalidDestination,
    UnsupportedPlatform,
    PartialInit,
    ItemNotFound,
    SourceUnavailable,
    SourceChanged,
    InvalidName,
    Conflict,
    InvalidAssignment,
    UnsupportedMedia,
    InvalidMedia,
    DecoderUnavailable,
    Cancelled,
    FileOperationPending,
    InvalidQuery,
    DependencyConflict,
    StalePage,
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
            Self::BackupFailed => "backup_failed",
            Self::RecoveryRequired => "recovery_required",
            Self::NoRecoveryNeeded => "no_recovery_needed",
            Self::InvalidDestination => "invalid_destination",
            Self::UnsupportedPlatform => "unsupported_platform",
            Self::PartialInit => "partial_init",
            Self::ItemNotFound => "item_not_found",
            Self::SourceUnavailable => "source_unavailable",
            Self::SourceChanged => "source_changed",
            Self::InvalidName => "invalid_name",
            Self::Conflict => "conflict",
            Self::InvalidAssignment => "invalid_assignment",
            Self::UnsupportedMedia => "unsupported_media",
            Self::InvalidMedia => "invalid_media",
            Self::DecoderUnavailable => "decoder_unavailable",
            Self::Cancelled => "cancelled",
            Self::FileOperationPending => "file_operation_pending",
            Self::InvalidQuery => "invalid_query",
            Self::DependencyConflict => "dependency_conflict",
            Self::StalePage => "stale_page",
        }
    }

    pub const fn exit_code(self) -> u8 {
        match self {
            Self::NotFound | Self::AlreadyExists | Self::PartialInit | Self::InvalidDestination => {
                3
            }
            Self::IncompatibleFormat
            | Self::NewerSchema
            | Self::UnsupportedSchema
            | Self::UnsupportedPlatform => 4,
            Self::InvalidCatalog | Self::IntegrityFailed => 5,
            Self::AccessDenied | Self::NoSpace | Self::Busy | Self::Storage => 6,
            Self::MigrationFailed => 7,
            Self::BackupFailed => 8,
            Self::RecoveryRequired | Self::NoRecoveryNeeded | Self::FileOperationPending => 9,
            Self::ItemNotFound | Self::InvalidName | Self::Conflict | Self::InvalidAssignment => 3,
            Self::UnsupportedMedia | Self::InvalidMedia | Self::DecoderUnavailable => 4,
            Self::SourceUnavailable | Self::SourceChanged | Self::Cancelled => 6,
            Self::InvalidQuery | Self::DependencyConflict | Self::StalePage => 3,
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
        #[cfg(windows)]
        if matches!(error.raw_os_error(), Some(32 | 33)) {
            return Self::new(ErrorCode::AccessDenied, error.to_string());
        }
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
        if error
            .sqlite_error()
            .is_some_and(|error| error.extended_code == rusqlite::ffi::SQLITE_READONLY_ROLLBACK)
        {
            return Self::new(
                ErrorCode::RecoveryRequired,
                "SQLite recovery is required. Keep catalog.sqlite and catalog.sqlite-journal together. Close all clients, then use 'refshelf library recover <source> <new-destination>' on Windows.",
            );
        }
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
