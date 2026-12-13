//! Pure functional logic (zero I/O, zero `for`, zero `let mut`) for `project_id` and
//! `session_id` isolation on Module 03 AOI and Spatial Annotation entities.
//!
//! All functions here are deterministic and touch neither SQLite nor the filesystem:
//! - [`normalize_scope_query`]: normalizes raw IPC query arguments.
//! - [`resolve_persisted_scope`]: preserves `(project_id, session_id)` ownership on edit.
//! - [`should_include_scoped_entity`]: determines whether a single entity row matches the active scope.
//! - [`filter_scoped_entities`]: lazily filters an entity collection using iterator combinators.

use std::collections::HashSet;

use crate::modules::module_03::photos::photo_query_logic::normalize_optional_id;

/// Validated query parameters for loading scoped AOIs or Annotations.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntityScopeQuery {
    /// Active project ID. When `Some`, only rows belonging to this project pass (strict isolation).
    pub project_id: Option<String>,
    /// Specific flight session ID. When `Some`, only rows belonging to this session pass.
    pub session_id: Option<String>,
    /// When `true` (`None` mode in the session selector), only project-level rows (`session_id = None`) pass.
    pub project_level_only: bool,
    /// When `false` (default), rows bound to an `archived` session are automatically hidden.
    pub include_archived: bool,
}

/// Normalizes scope query arguments from Tauri IPC (trims whitespace and converts empty strings to `None`).
pub fn normalize_scope_query(
    project_id: Option<&str>,
    session_id: Option<&str>,
    project_level_only: bool,
    include_archived: bool,
) -> EntityScopeQuery {
    EntityScopeQuery {
        project_id: normalize_optional_id(project_id),
        session_id: normalize_optional_id(session_id),
        project_level_only,
        include_archived,
    }
}

/// Determines the effective `(project_id, session_id)` when saving or updating an entity.
///
/// A valid (non-empty) `incoming` value always wins; if `incoming` is empty/`None`
/// (e.g., when the user edits text/name/geometry), the `existing` ownership is preserved.
pub fn resolve_persisted_scope(
    incoming_project_id: Option<&str>,
    incoming_session_id: Option<&str>,
    existing_project_id: Option<&str>,
    existing_session_id: Option<&str>,
) -> (Option<String>, Option<String>) {
    let project_id = normalize_optional_id(incoming_project_id)
        .or_else(|| normalize_optional_id(existing_project_id));
    let session_id = normalize_optional_id(incoming_session_id)
        .or_else(|| normalize_optional_id(existing_session_id));
    (project_id, session_id)
}

/// Determines whether a single entity (AOI or Annotation) should be returned for the active `query`.
///
/// Business rules:
/// 1. **Strict project isolation:** when `query.project_id` is `Some(active)`, the entity must
///    have `entity_project_id == Some(active)`. Data from other projects or legacy `None` rows
///    never leak into a new project.
/// 2. **Archived sessions (`archived`):** when `!query.include_archived` and `entity_session_id`
///    is in `archived_session_ids`, the entity is hidden.
/// 3. **Session mode filter:**
///    - `query.project_level_only == true` → only `entity_session_id.is_none()`.
///    - `query.session_id == Some(target)` → only `entity_session_id == Some(target)`.
///    - otherwise (All Active) → allows all active sessions + project-level (`None`).
fn should_include_scoped_entity(
    entity_project_id: Option<&str>,
    entity_session_id: Option<&str>,
    query: &EntityScopeQuery,
    archived_session_ids: &HashSet<String>,
) -> bool {
    let entity_pid = normalize_optional_id(entity_project_id);
    let entity_sid = normalize_optional_id(entity_session_id);

    if let Some(active_pid) = query.project_id.as_deref() {
        if entity_pid.as_deref() != Some(active_pid) {
            return false;
        }
    }

    if !query.include_archived {
        if let Some(sid) = entity_sid.as_deref() {
            if archived_session_ids.contains(sid) {
                return false;
            }
        }
    }

    if query.project_level_only {
        return entity_sid.is_none();
    }

    if let Some(target_sid) = query.session_id.as_deref() {
        return entity_sid.as_deref() == Some(target_sid);
    }

    true
}

/// Lazily filters an entity collection using iterator combinators based on `query`
/// and the `archived_session_ids` set.
pub fn filter_scoped_entities<T, F>(
    items: Vec<T>,
    query: &EntityScopeQuery,
    archived_session_ids: &HashSet<String>,
    extract_scope: F,
) -> Vec<T>
where
    F: Fn(&T) -> (Option<&str>, Option<&str>),
{
    items
        .into_iter()
        .filter(|item| {
            let (pid, sid) = extract_scope(item);
            should_include_scoped_entity(pid, sid, query, archived_session_ids)
        })
        .collect()
}
