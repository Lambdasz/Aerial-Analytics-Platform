//! DTO struct definitions for flight photo session summaries used by the Module 03 Session Selector.

use serde::{Deserialize, Serialize};

/// Summary of a single active flight session with its count of analysis-ready geotagged photos.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionPhotoSummary {
    /// Owning flight session id.
    pub session_id: String,
    /// Owning project id.
    pub project_id: String,
    /// Session name.
    pub name: String,
    /// Capture date of the earliest photograph in the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_start: Option<String>,
    /// Capture date of the latest photograph in the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_end: Option<String>,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
    /// Number of photos in this session with valid GPS coordinates and `analysis_ready != 0`.
    pub geotagged_photo_count: usize,
    /// Total number of photos in this session (including non-geotagged / not yet analysis-ready).
    pub total_photo_count: usize,
}

/// Centralized response for the Module 03 Session Selector and Layers Panel.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectPhotoSessionsSummary {
    /// Owning project id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// List of `active` sessions, ordered newest first (`created_at DESC, session_id DESC`).
    pub active_sessions: Vec<SessionPhotoSummary>,
    /// Number of `archived` sessions in this project (hidden by default).
    pub archived_session_count: usize,
    /// ID of the newest active session with `geotagged_photo_count > 0` (`None` if all are empty).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_session_id: Option<String>,
}

impl ProjectPhotoSessionsSummary {
    /// Builds an empty summary when there is no active project or the project has no sessions yet.
    pub fn empty(project_id: Option<String>) -> Self {
        Self {
            project_id,
            active_sessions: Vec::new(),
            archived_session_count: 0,
            default_session_id: None,
        }
    }
}
