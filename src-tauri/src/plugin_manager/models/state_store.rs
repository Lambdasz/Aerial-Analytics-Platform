use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ---------------------------------------------------------------------------
// Plugin State Persistence Models (plugin_state.yaml)
// ---------------------------------------------------------------------------

/// Origin source classification of an installed plugin.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PluginSource {
    /// Shipped with core platform (cannot be uninstalled).
    Builtin,
    /// Uploaded as a `.zip` archive by the user.
    User,
}

impl PluginSource {
    /// Maps a bundle source label (`"user"` vs `"builtin"`) to [`PluginSource`].
    ///
    /// # Purity
    /// Pure deterministic mapping over `&str`.
    ///
    /// # Complexity
    /// Time and Space: `O(1)`.
    pub(crate) fn from_label(label: &str) -> Self {
        if label == "user" {
            Self::User
        } else {
            Self::Builtin
        }
    }
}

/// Cached result of the most recent pre-flight dependency health check.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CachedHealthcheck {
    pub status: String,     // "healthy" | "unhealthy"
    pub checked_at: String, // ISO 8601
    #[serde(default)]
    pub message: Option<String>,
}

/// Cumulative execution metrics and last-run timestamp tracked per plugin.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PluginStats {
    #[serde(default)]
    pub execution_count: u64,
    #[serde(default)]
    pub last_executed_at: Option<String>,
}

/// Operational state record stored per plugin in `plugin_state.yaml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PluginStateRecord {
    pub version: String,
    pub source: PluginSource,
    pub enabled: bool,
    pub installed_at: String,
    #[serde(default)]
    pub last_healthcheck: Option<CachedHealthcheck>,
    #[serde(default)]
    pub custom_parameters: serde_json::Value,
    #[serde(default)]
    pub stats: PluginStats,
}

/// Canonical root state store atomically persisted to `plugin_state.yaml`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PluginStateStore {
    pub schema_version: u32,
    pub updated_at: String,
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
    pub(crate) fn new_default(
        version: &str,
        source: PluginSource,
        enabled: bool,
        installed_at: &str,
    ) -> Self {
        Self {
            version: version.to_string(),
            source,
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
