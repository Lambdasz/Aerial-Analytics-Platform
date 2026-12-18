use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Plugin State Persistence Models (plugin_state.yaml)
// ---------------------------------------------------------------------------

/// Canonical filename for persisted plugin operational state.
pub(crate) const STATE_FILE: &str = "plugin_state.yaml";

/// Cached result of the most recent pre-flight dependency health check.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CachedHealthcheck {
    /// `healthy` or `unhealthy`.
    pub status: String, // "healthy" | "unhealthy"
    /// Time of the check (ISO 8601).
    pub checked_at: String, // ISO 8601
    /// Message from the check, if any.
    #[serde(default)]
    pub message: Option<String>,
}

/// Cumulative execution metrics and last-run timestamp tracked per plugin.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginStats {
    /// Number of runs.
    #[serde(default)]
    pub execution_count: u64,
    /// Time of the last run, if any.
    #[serde(default)]
    pub last_executed_at: Option<String>,
}

/// Operational state record stored per plugin in `plugin_state.yaml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PluginStateRecord {
    /// Installed version.
    pub version: String,
    /// Whether the item is enabled.
    pub enabled: bool,
    /// Time of installation.
    pub installed_at: String,
    /// Last health check, if any.
    #[serde(default)]
    pub last_healthcheck: Option<CachedHealthcheck>,
    /// Parameter values the user saved.
    #[serde(default)]
    pub custom_parameters: serde_json::Value,
    /// Run statistics.
    #[serde(default)]
    pub stats: PluginStats,
}

/// Canonical root state store atomically persisted to `plugin_state.yaml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PluginStateStore {
    /// Version of the stored record layout.
    pub schema_version: u32,
    /// Last update time (RFC 3339 text).
    pub updated_at: String,
    /// State of each plugin by id.
    pub plugins: HashMap<String, PluginStateRecord>,
}

/// Pure predicate validating plugin identifier format matching `^[a-z0-9-_]+$`.
///
/// # Purity
/// Pure deterministic predicate over `&str`; zero I/O, zero allocations, zero side effects.
pub(crate) fn is_valid_plugin_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

impl PluginStateRecord {
    /// Constructs a fresh [`PluginStateRecord`] with empty parameters, stats, and no cached health check.
    ///
    /// # Purity
    /// Pure constructor; reads no clock and performs no I/O (`installed_at` is passed explicitly).
    pub(crate) fn new_default(version: &str, enabled: bool, installed_at: &str) -> Self {
        Self {
            version: version.to_string(),
            enabled,
            installed_at: installed_at.to_string(),
            last_healthcheck: None,
            custom_parameters: serde_json::json!({}),
            stats: PluginStats::default(),
        }
    }
}

impl PluginStateStore {
    /// Returns a cloned [`PluginStateStore`] with `updated_at = now_iso` and the entry for
    /// `plugin_id` inserted via `default_fn` (when absent) and updated via `update_fn`.
    ///
    /// # Purity
    /// Pure immutable state transition; clones `&self` without mutating the caller's store
    /// and performs no I/O or clock access.
    ///
    /// # Complexity
    /// Time and Space: `O(s)` to clone `s` stored plugin records (`O(1)` average hash upsert).
    pub(crate) fn with_updated_record(
        &self,
        plugin_id: &str,
        now_iso: &str,
        default_fn: impl FnOnce() -> PluginStateRecord,
        update_fn: impl FnOnce(&mut PluginStateRecord),
    ) -> Self {
        let mut next_store = self.clone();
        next_store.updated_at = now_iso.to_string();
        let record = next_store
            .plugins
            .entry(plugin_id.to_string())
            .or_insert_with(default_fn);
        update_fn(record);
        next_store
    }
}
