use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Domain error enum for all Plugin Manager operations (Rust Core)
#[derive(Debug, Error)]
pub enum PluginError {
    /// No plugin with this id is registered.
    #[error("Plugin '{0}' not found in registry")]
    NotFound(String),

    /// The plugin's manifest is invalid.
    #[error("Invalid manifest at '{path}': {message}")]
    ManifestInvalid {
        /// Path of the manifest.
        path: String,
        /// What is wrong.
        message: String,
    },

    /// A contract file the manifest points to is missing or invalid.
    #[error("Sub-contract missing or invalid at '{path}': {message}")]
    SubcontractInvalid {
        /// Path of the contract file.
        path: String,
        /// What is wrong.
        message: String,
    },

    /// A path or archive entry tries to leave the plugin folder.
    #[error("Security violation: {0}")]
    SecurityViolation(String),

    /// The plugin archive could not be read.
    #[error("ZIP archive error: {0}")]
    ArchiveError(String),

    /// The plugin state file could not be read or written.
    #[error("State persistence error: {0}")]
    StateError(String),

    /// The health check failed: plugin id and reason.
    #[error("Healthcheck failed for '{0}': {1}")]
    HealthcheckFailed(String, String),

    /// The plugin run failed.
    #[error("Execution error: {0}")]
    ExecutionError(String),

    /// The run took longer than the limit, in seconds.
    #[error("Execution timed out after {0} seconds")]
    Timeout(u64),

    /// No running job has this id.
    #[error("Job '{0}' not found in active tracker")]
    JobNotFound(String),

    /// The plugin is disabled or not registered.
    #[error("Plugin '{0}' is disabled or not registered")]
    PluginUnavailable(String),

    /// The job has not finished successfully.
    #[error("Job '{0}' is not in Completed state")]
    NotCompleted(String),

    /// An output file the plugin reported does not exist.
    #[error("Artifact file not found on disk: {0}")]
    ArtifactMissing(String),

    /// The run parameters are invalid.
    #[error("Invalid plugin parameters: {0}")]
    InvalidParameters(String),

    /// The plugin does not accept this file type.
    #[error("Unsupported MIME type '{mime}'; the plugin accepts: {supported}")]
    UnsupportedMimeType {
        /// MIME type of the file.
        mime: String,
        /// MIME types the plugin accepts.
        supported: String,
    },

    /// The area of interest is invalid.
    #[error("Invalid area of interest: {0}")]
    InvalidAoi(String),

    /// The plugin process could not be started.
    #[error("Process spawn failed: {0}")]
    SpawnFailed(String),

    /// Data could not be converted to or from JSON.
    #[error("Serialization error: {0}")]
    Serialization(String),

    /// A file operation failed.
    #[error("I/O error: {0}")]
    Io(String),
}

/// Structured Command Error DTO returned to frontend through Tauri IPC
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandError {
    /// Stable error code.
    pub code: String,
    /// Readable message.
    pub message: String,
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}]: {}", self.code, self.message)
    }
}

impl std::error::Error for CommandError {}

impl PluginError {
    /// String error code for client-side programmatic matching in TypeScript
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "PLUGIN_NOT_FOUND",
            Self::ManifestInvalid { .. } => "MANIFEST_INVALID",
            Self::SubcontractInvalid { .. } => "SUBCONTRACT_INVALID",
            Self::SecurityViolation(_) => "SECURITY_VIOLATION",
            Self::ArchiveError(_) => "ARCHIVE_ERROR",
            Self::StateError(_) => "STATE_ERROR",
            Self::HealthcheckFailed(_, _) => "HEALTHCHECK_FAILED",
            Self::ExecutionError(_) => "EXECUTION_ERROR",
            Self::Timeout(_) => "EXECUTION_TIMEOUT",
            Self::JobNotFound(_) => "JOB_NOT_FOUND",
            Self::PluginUnavailable(_) => "PLUGIN_UNAVAILABLE",
            Self::NotCompleted(_) => "JOB_NOT_COMPLETED",
            Self::ArtifactMissing(_) => "ARTIFACT_MISSING",
            Self::InvalidParameters(_) => "INVALID_PARAMETERS",
            Self::UnsupportedMimeType { .. } => "UNSUPPORTED_MIME_TYPE",
            Self::InvalidAoi(_) => "INVALID_AOI",
            Self::SpawnFailed(_) => "SPAWN_FAILED",
            Self::Serialization(_) => "SERIALIZATION_ERROR",
            Self::Io(_) => "IO_ERROR",
        }
    }
}

impl From<PluginError> for CommandError {
    fn from(err: PluginError) -> Self {
        CommandError {
            code: err.code().to_string(),
            message: err.to_string(),
        }
    }
}

impl From<std::io::Error> for PluginError {
    fn from(err: std::io::Error) -> Self {
        PluginError::Io(err.to_string())
    }
}

impl From<zip::result::ZipError> for PluginError {
    fn from(err: zip::result::ZipError) -> Self {
        PluginError::ArchiveError(err.to_string())
    }
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
