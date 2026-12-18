//! Error types for the Image Metadata Extraction module (Module 1.3).

use thiserror::Error;

/// Domain error for metadata extraction operations.
///
/// Maps to [`CommandError`](crate::plugin_manager::error::CommandError) for
/// transmission to the frontend via Tauri IPC.
#[derive(Error, Debug)]
pub enum MetadataError {
    /// An I/O operation failed while reading the source image file.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// The file extension or magic bytes do not correspond to a supported
    /// aerial image format (JPEG or DNG).
    #[error("unsupported format for '{path}' (extension: '{extension}')")]
    UnsupportedFormat {
        /// Path of the file.
        path: String,
        /// File extension.
        extension: String,
    },

    /// The file extension claims a supported format, but the leading bytes
    /// do not match that format's magic number.
    #[error("magic byte mismatch for '{path}'")]
    MagicMismatch {
        /// Path of the file.
        path: String,
    },

    /// The EXIF segment was present but could not be parsed.
    #[error("malformed EXIF data: {0}")]
    MalformedExif(String),

    /// The XMP DJI packet was present but could not be parsed.
    #[error("malformed XMP data: {0}")]
    MalformedXmp(String),

    /// The file is a valid image but carries no stored preview image.
    ///
    /// This is not a corrupt file: some DNGs hold only Bayer sensor data and
    /// no embedded JPEG. Callers should say the preview is unavailable rather
    /// than report a failure to read the image.
    #[error("no preview image available for '{path}'")]
    PreviewUnavailable {
        /// Path of the file.
        path: String,
    },
}

impl MetadataError {
    /// Returns a short error code for client-side programmatic matching.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "IO_ERROR",
            Self::UnsupportedFormat { .. } => "UNSUPPORTED_FORMAT",
            Self::MagicMismatch { .. } => "MAGIC_MISMATCH",
            Self::MalformedExif(_) => "MALFORMED_EXIF",
            Self::MalformedXmp(_) => "MALFORMED_XMP",
            Self::PreviewUnavailable { .. } => "PREVIEW_UNAVAILABLE",
        }
    }
}

impl From<MetadataError> for crate::plugin_manager::error::CommandError {
    fn from(err: MetadataError) -> Self {
        crate::plugin_manager::error::CommandError {
            code: err.code().to_string(),
            message: err.to_string(),
        }
    }
}

/// Domain error for Flight Session Management operations (Module 1.4).
///
/// Maps to [`CommandError`](crate::plugin_manager::error::CommandError) for
/// transmission to the frontend via Tauri IPC.
#[derive(Error, Debug)]
pub enum SessionError {
    /// No session exists with the given id.
    #[error("session '{session_id}' not found")]
    NotFound {
        /// The missing session id.
        session_id: uuid::Uuid,
    },

    /// No project exists with the given id.
    #[error("project '{project_id}' not found")]
    ProjectNotFound {
        /// The missing project id.
        project_id: uuid::Uuid,
    },

    /// `assign_image_to_session` was called with an image id that does not
    /// exist in the `image` table.
    #[error("image '{image_id}' not found")]
    ImageNotFound {
        /// The missing image id.
        image_id: uuid::Uuid,
    },

    /// A table rebuild would lose data or a constraint.
    #[error("migration refused: {0}")]
    MigrationRefused(String),

    /// The underlying SQLite operation failed.
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),

    /// The SQLite ORM could not run a statement.
    #[error("database error: {0}")]
    Orm(#[from] diesel::result::Error),

    /// The SQLite ORM connection could not be opened.
    #[error("database error: {0}")]
    OrmConnection(String),

    /// The project's image library could not be located or written to.
    #[error("storage error: {0}")]
    Storage(String),

    /// The shared database mutex was poisoned by a panicking holder.
    ///
    /// Kept distinct from [`SessionError::Db`] so the UI can tell "another
    /// operation crashed mid-write" from "SQLite rejected the statement".
    #[error("database lock poisoned: {0}")]
    LockPoisoned(String),
}

impl SessionError {
    /// Returns a short error code for client-side programmatic matching.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound { .. } => "SESSION_NOT_FOUND",
            Self::ProjectNotFound { .. } => "PROJECT_NOT_FOUND",
            Self::ImageNotFound { .. } => "IMAGE_NOT_FOUND",
            Self::MigrationRefused(_) => "MIGRATION_REFUSED",
            Self::Db(_) | Self::Orm(_) | Self::OrmConnection(_) => "DB_ERROR",
            Self::Storage(_) => "STORAGE_ERROR",
            Self::LockPoisoned(_) => "DB_LOCK_POISONED",
        }
    }
}

impl From<SessionError> for crate::plugin_manager::error::CommandError {
    fn from(err: SessionError) -> Self {
        crate::plugin_manager::error::CommandError {
            code: err.code().to_string(),
            message: err.to_string(),
        }
    }
}
