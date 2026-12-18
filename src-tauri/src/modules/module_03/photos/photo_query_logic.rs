//! Pure logic (zero I/O) for drone photo query resolution, session status filtering,
//! per-session photo count aggregation, and deterministic sorting for Module 03.

use std::collections::{HashMap, HashSet};

use super::drone_photo_struct::PhotoMetadata;
use super::photo_session_struct::{ProjectPhotoSessionsSummary, SessionPhotoSummary};

/// Session scope requested by a `get_photos` query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhotoSessionScope {
    /// Load photos for a single specific session.
    Single(String),
    /// Load photos for an explicit list of sessions (deduplicated, non-empty).
    Multiple(Vec<String>),
    /// Load the newest active session that has at least one analysis-ready geotagged photo.
    LatestActivePopulated,
    /// Load photos from all active sessions in the project (or across all projects when `project_id` is omitted).
    AllActive,
}

/// Validated and normalized photo query specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotoQuerySpec {
    /// Owning project id.
    pub project_id: Option<String>,
    /// Which sessions to include.
    pub scope: PhotoSessionScope,
    /// Whether archived sessions are included.
    pub include_archived: bool,
}

/// Raw input of a single session row from the database for pure aggregation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSessionRecord {
    /// Session id.
    pub id: String,
    /// Owning project id.
    pub project_id: String,
    /// Session name.
    pub name: String,
    /// Session status.
    pub status: String,
    /// Capture date of the earliest photograph in the session.
    pub date_start: Option<String>,
    /// Capture date of the latest photograph in the session.
    pub date_end: Option<String>,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
}

/// Raw input of a single image row from the database for pure per-session count calculation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawImageCountRecord {
    /// Owning flight session id.
    pub session_id: String,
    /// Whether the image has GPS coordinates.
    pub has_gps: bool,
    /// 1 when a plugin may analyse the image (a JPEG, or a DNG with a JPEG sibling).
    pub analysis_ready: bool,
}

/// Pure: trims whitespace and turns blank strings into `None`.
pub fn normalize_optional_id(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

/// Pure: deterministically builds a `PhotoQuerySpec` from raw IPC arguments.
///
/// Scope priority:
/// 1. Explicit `session_id` → `Single`
/// 2. Non-empty `session_ids` → `Multiple` (order-preserving deduplication)
/// 3. `latest_populated_session_only == true` → `LatestActivePopulated`
/// 4. Otherwise → `AllActive`
pub fn build_photo_query_spec(
    project_id: Option<&str>,
    session_id: Option<&str>,
    session_ids: Option<&[String]>,
    latest_populated_session_only: bool,
    include_archived: bool,
) -> PhotoQuerySpec {
    let normalized_project = normalize_optional_id(project_id);
    let normalized_session = normalize_optional_id(session_id);

    let scope = if let Some(sid) = normalized_session {
        PhotoSessionScope::Single(sid)
    } else if let Some(ids) = session_ids {
        // Technical reason for `let mut seen`: `HashSet::insert(&mut self)` for O(n) deduplication while preserving original order.
        let mut seen = HashSet::new();
        let deduped: Vec<String> = ids
            .iter()
            .filter_map(|raw| normalize_optional_id(Some(raw.as_str())))
            .filter(|id| seen.insert(id.clone()))
            .collect();

        if !deduped.is_empty() {
            PhotoSessionScope::Multiple(deduped)
        } else if latest_populated_session_only {
            PhotoSessionScope::LatestActivePopulated
        } else {
            PhotoSessionScope::AllActive
        }
    } else if latest_populated_session_only {
        PhotoSessionScope::LatestActivePopulated
    } else {
        PhotoSessionScope::AllActive
    };

    PhotoQuerySpec {
        project_id: normalized_project,
        scope,
        include_archived,
    }
}

/// Pure: picks the first (newest) active session ID that has at least one geotagged photo.
pub fn select_default_session_id(active_sessions: &[SessionPhotoSummary]) -> Option<String> {
    active_sessions
        .iter()
        .find(|session| session.geotagged_photo_count > 0)
        .map(|session| session.session_id.clone())
}

/// Pure: assembles a `ProjectPhotoSessionsSummary` from raw session rows and raw image rows.
///
/// - Separates `active` sessions from `archived` sessions (case-insensitive).
/// - Computes `total_photo_count` and `geotagged_photo_count` per session.
/// - Sorts `active_sessions` deterministically (`created_at DESC, session_id DESC`).
/// - Selects `default_session_id` via [`select_default_session_id`].
pub fn summarize_project_sessions(
    project_id: Option<String>,
    raw_sessions: Vec<RawSessionRecord>,
    raw_images: &[RawImageCountRecord],
) -> ProjectPhotoSessionsSummary {
    let counts: HashMap<&str, (usize, usize)> = raw_images.iter().fold(
        HashMap::new(),
        // Technical reason for `mut acc`: standard Rust `Iterator::fold` pattern to update the count map zero-copy.
        |mut acc, img| {
            let entry = acc.entry(img.session_id.as_str()).or_insert((0, 0));
            entry.0 += 1;
            if img.has_gps && img.analysis_ready {
                entry.1 += 1;
            }
            acc
        },
    );

    // Technical reason for `mut active_sessions`: required for deterministic `.sort_by(...)` after the fold completes.
    let (mut active_sessions, archived_session_count) = raw_sessions.into_iter().fold(
        (Vec::new(), 0usize),
        // Technical reason for `mut active`: standard Rust `Iterator::fold` pattern to push items into the accumulator vector.
        |(mut active, archived), row| {
            if row.status.eq_ignore_ascii_case("archived") {
                return (active, archived + 1);
            }
            if !row.status.eq_ignore_ascii_case("active") {
                return (active, archived);
            }

            let (total_photo_count, geotagged_photo_count) =
                counts.get(row.id.as_str()).copied().unwrap_or((0, 0));

            active.push(SessionPhotoSummary {
                session_id: row.id,
                project_id: row.project_id,
                name: row.name,
                date_start: row.date_start,
                date_end: row.date_end,
                created_at: row.created_at,
                geotagged_photo_count,
                total_photo_count,
            });
            (active, archived)
        },
    );

    active_sessions.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.session_id.cmp(&a.session_id))
    });

    let default_session_id = select_default_session_id(&active_sessions);

    ProjectPhotoSessionsSummary {
        project_id,
        active_sessions,
        archived_session_count,
        default_session_id,
    }
}

/// Pure: sorts the photo list deterministically (`created_at DESC`, tie-breaker `id DESC`).
pub fn sort_photos_deterministic(mut photos: Vec<PhotoMetadata>) -> Vec<PhotoMetadata> {
    photos.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.id.cmp(&a.id))
    });
    photos
}
