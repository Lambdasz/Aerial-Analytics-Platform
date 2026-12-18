//! Pure batch dependency planner, preflight evaluator, and artifact chaining resolver.
//!
//! ## Purity Boundary
//!
//! Sorting, dependency validation, and parameter chaining are strictly pure and
//! deterministic (`zero I/O`, `zero locking`). `load_verified_stored_artifacts`
//! reads SQLite `plugin_image_result` and verifies file presence on disk through an
//! injected `path_exists` predicate for testability.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::batch::PlannedPlugin;
use super::error::CommandError;
use super::models::PluginArtifactConsumption;
use super::result_store::{ResultStore, StoredArtifact};

/// Minimal artifact metadata captured from a completed upstream plugin run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct VerifiedArtifactRef {
    pub file_path: String,
    pub format: String,
}

/// Classification of dependency problems detected before running a batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BatchDependencyIssueKind {
    /// The consuming plugin runs before the plugin it depends on.
    WrongOrder,
    /// The upstream output is not stored for some images.
    MissingUpstreamArtifact,
    /// The upstream plugin is not installed or not enabled.
    ProducerUnavailable,
}

/// A single blocking dependency issue reported by preflight inspection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchDependencyIssue {
    /// Id of the plugin that needs the output.
    pub consumer_id: String,
    /// Name of the plugin that needs the output.
    pub consumer_name: String,
    /// Id of the plugin that produces the output.
    pub producer_id: String,
    /// Name of the plugin that produces the output.
    pub producer_name: String,
    /// Name of the output.
    pub artifact: String,
    /// What is wrong.
    pub kind: BatchDependencyIssueKind,
    /// Number of images missing the output.
    pub missing_image_count: usize,
    /// Number of images in the batch.
    pub total_image_count: usize,
}

/// Coverage summary for a consumer relying on pre-existing stored upstream artifacts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredDependencyStatus {
    /// Id of the plugin that needs the output.
    pub consumer_id: String,
    /// Id of the plugin that produces the output.
    pub producer_id: String,
    /// Name of the output.
    pub artifact: String,
    /// Number of images that already have the output stored.
    pub ready_image_count: usize,
    /// Number of images in the batch.
    pub total_image_count: usize,
}

/// Preflight report returned by `inspect_plugin_batch` and enforced in `prepare_plugin_batch`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPreflightReport {
    /// Whether the batch can start as planned.
    pub ready: bool,
    /// Number of images that can be analysed.
    pub analysable_image_count: usize,
    /// Number of DNG files left out because they have no JPEG sibling.
    pub skipped_dngs: usize,
    /// Outputs that are already stored for every image.
    pub stored_ready: Vec<StoredDependencyStatus>,
    /// Problems that block or weaken the batch.
    pub issues: Vec<BatchDependencyIssue>,
    /// Plugins to add so that every dependency is met.
    pub suggested_plugin_ids: Vec<String>,
}

/// Chaining outcome for a single `(image, plugin)` batch step.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ChainResolution {
    Ready(HashMap<String, serde_json::Value>),
    Blocked(String),
}

/// Deterministic topological sort using Kahn's algorithm with caller-supplied tie-break ranks.
fn topological_order(plugins: &[PlannedPlugin], rank_of: &[usize]) -> Vec<PlannedPlugin> {
    if plugins.len() <= 1 {
        return plugins.to_vec();
    }

    let mut index_by_id: HashMap<&str, usize> = HashMap::with_capacity(plugins.len());
    for (idx, plugin) in plugins.iter().enumerate() {
        index_by_id.entry(plugin.id.as_str()).or_insert(idx);
    }

    let n = plugins.len();
    let mut in_degree = vec![0usize; n];
    let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut seen_edges: HashSet<(usize, usize)> = HashSet::new();

    for (consumer_idx, consumer) in plugins.iter().enumerate() {
        for rule in &consumer.consumes {
            let Some(&producer_idx) = index_by_id.get(rule.from_plugin.as_str()) else {
                continue;
            };
            if producer_idx != consumer_idx && seen_edges.insert((producer_idx, consumer_idx)) {
                dependents[producer_idx].push(consumer_idx);
                in_degree[consumer_idx] += 1;
            }
        }
    }

    let sort_key = |idx: usize| -> (usize, String, String, usize) {
        (
            rank_of[idx],
            plugins[idx].name.to_ascii_lowercase(),
            plugins[idx].id.clone(),
            idx,
        )
    };

    let mut ready = BinaryHeap::new();
    for (idx, &deg) in in_degree.iter().enumerate() {
        if deg == 0 {
            ready.push(Reverse(sort_key(idx)));
        }
    }

    let mut ordered = Vec::with_capacity(n);
    let mut visited = vec![false; n];

    while let Some(Reverse((_, _, _, idx))) = ready.pop() {
        if visited[idx] {
            continue;
        }
        visited[idx] = true;
        ordered.push(plugins[idx].clone());
        for &dep_idx in &dependents[idx] {
            in_degree[dep_idx] -= 1;
            if in_degree[dep_idx] == 0 {
                ready.push(Reverse(sort_key(dep_idx)));
            }
        }
    }

    // Break any cycle deterministically by appending remaining nodes sorted by key.
    let mut remaining: Vec<usize> = (0..n).filter(|idx| !visited[*idx]).collect();
    remaining.sort_by_key(|&idx| sort_key(idx));
    for idx in remaining {
        ordered.push(plugins[idx].clone());
    }

    ordered
}

/// Sorts plugins topologically so declared upstream producers appear before consumers.
///
/// Ties break deterministically by `(name.to_ascii_lowercase(), id)`. Cyclic dependencies
/// fall back to appending remaining nodes in deterministic alphabetical order.
///
/// # Purity
/// Pure deterministic graph sort; zero I/O, zero mutation outside local accumulators.
pub(crate) fn sort_plugins_by_dependencies(plugins: &[PlannedPlugin]) -> Vec<PlannedPlugin> {
    let uniform_ranks = vec![0usize; plugins.len()];
    topological_order(plugins, &uniform_ranks)
}

/// Collects enabled missing upstream producers recursively from `installed`, then computes
/// a valid execution order preserving original relative slots where possible.
fn build_suggested_order(
    selected: &[PlannedPlugin],
    installed: &HashMap<String, PlannedPlugin>,
    enabled_ids: &HashSet<String>,
    issues: &[BatchDependencyIssue],
) -> Vec<String> {
    if issues.is_empty()
        || issues
            .iter()
            .any(|issue| issue.kind == BatchDependencyIssueKind::ProducerUnavailable)
    {
        return Vec::new();
    }

    let mut candidate_rank: HashMap<String, usize> = HashMap::new();
    let mut candidates: Vec<PlannedPlugin> = Vec::with_capacity(selected.len() + issues.len());

    for (idx, plugin) in selected.iter().enumerate() {
        if !candidate_rank.contains_key(&plugin.id) {
            candidate_rank.insert(plugin.id.clone(), idx);
            candidates.push(plugin.clone());
        }
    }

    // BFS upstream through installed + enabled producers; assign newly added producers
    // the rank of their earliest consumer so they land just ahead of it.
    let mut cursor = 0usize;
    while cursor < candidates.len() {
        let consumer_rank = candidate_rank[&candidates[cursor].id];
        let consumes = candidates[cursor].consumes.clone();
        for rule in consumes {
            if candidate_rank.contains_key(&rule.from_plugin) {
                continue;
            }
            if !enabled_ids.contains(&rule.from_plugin) {
                return Vec::new();
            }
            let Some(producer) = installed.get(&rule.from_plugin) else {
                return Vec::new();
            };
            candidate_rank.insert(producer.id.clone(), consumer_rank);
            candidates.push(producer.clone());
        }
        cursor += 1;
    }

    let ranks: Vec<usize> = candidates
        .iter()
        .map(|plugin| candidate_rank[&plugin.id])
        .collect();
    topological_order(&candidates, &ranks)
        .into_iter()
        .map(|plugin| plugin.id)
        .collect()
}

/// Returns `true` when `art`'s format satisfies an optional `format_prefix` constraint.
fn artifact_matches_format(art: &VerifiedArtifactRef, format_prefix: Option<&str>) -> bool {
    match format_prefix {
        Some(prefix) => art.format.starts_with(prefix),
        None => true,
    }
}

/// Evaluates whether an ordered batch selection satisfies every `consumes` rule.
///
/// # Purity
/// Pure deterministic validator over caller-supplied slices and maps; zero I/O.
pub(crate) fn evaluate_batch_dependencies(
    selected: &[PlannedPlugin],
    installed: &HashMap<String, PlannedPlugin>,
    enabled_ids: &HashSet<String>,
    analysable_image_ids: &[Uuid],
    verified_stored: &HashMap<(Uuid, String, String), VerifiedArtifactRef>,
    skipped_dngs: usize,
) -> BatchPreflightReport {
    let selected_pos: HashMap<&str, usize> = selected
        .iter()
        .enumerate()
        .map(|(idx, plugin)| (plugin.id.as_str(), idx))
        .collect();

    let total_images = analysable_image_ids.len();
    let mut stored_ready = Vec::new();
    let mut issues = Vec::new();

    for (consumer_idx, consumer) in selected.iter().enumerate() {
        for rule in &consumer.consumes {
            let producer_name = installed
                .get(&rule.from_plugin)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| rule.from_plugin.clone());

            if let Some(&producer_idx) = selected_pos.get(rule.from_plugin.as_str()) {
                if producer_idx < consumer_idx {
                    continue;
                }
                issues.push(BatchDependencyIssue {
                    consumer_id: consumer.id.clone(),
                    consumer_name: consumer.name.clone(),
                    producer_id: rule.from_plugin.clone(),
                    producer_name,
                    artifact: rule.artifact.clone(),
                    kind: BatchDependencyIssueKind::WrongOrder,
                    missing_image_count: total_images,
                    total_image_count: total_images,
                });
                continue;
            }

            let ready_count = analysable_image_ids
                .iter()
                .filter(|image_id| {
                    verified_stored
                        .get(&(**image_id, rule.from_plugin.clone(), rule.artifact.clone()))
                        .is_some_and(|art| {
                            artifact_matches_format(art, rule.format_prefix.as_deref())
                        })
                })
                .count();

            if ready_count > 0 {
                stored_ready.push(StoredDependencyStatus {
                    consumer_id: consumer.id.clone(),
                    producer_id: rule.from_plugin.clone(),
                    artifact: rule.artifact.clone(),
                    ready_image_count: ready_count,
                    total_image_count: total_images,
                });
            }

            let missing_count = total_images.saturating_sub(ready_count);
            if missing_count > 0 {
                let kind = if enabled_ids.contains(&rule.from_plugin) {
                    BatchDependencyIssueKind::MissingUpstreamArtifact
                } else {
                    BatchDependencyIssueKind::ProducerUnavailable
                };
                issues.push(BatchDependencyIssue {
                    consumer_id: consumer.id.clone(),
                    consumer_name: consumer.name.clone(),
                    producer_id: rule.from_plugin.clone(),
                    producer_name,
                    artifact: rule.artifact.clone(),
                    kind,
                    missing_image_count: missing_count,
                    total_image_count: total_images,
                });
            }
        }
    }

    let suggested_plugin_ids = build_suggested_order(selected, installed, enabled_ids, &issues);
    let ready = issues.is_empty();

    BatchPreflightReport {
        ready,
        analysable_image_count: total_images,
        skipped_dngs,
        stored_ready,
        issues,
        suggested_plugin_ids,
    }
}

/// Resolves runtime parameter overrides for one batch step from in-batch artifacts or stored DB fallbacks.
///
/// When a declared upstream plugin (`from_plugin`) is part of the current batch (`planned_in_batch`),
/// the downstream step must consume that batch run's fresh artifact; if the upstream plugin failed
/// or omitted the artifact on `image_id`, downstream execution is blocked rather than falling back
/// to a stale stored artifact or standalone `"auto"` logic.
///
/// # Purity
/// Pure deterministic parameter builder over borrowed maps; zero I/O.
#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_chained_parameters(
    image_id: Uuid,
    file_name: &str,
    consumes: &[PluginArtifactConsumption],
    planned_in_batch: &HashSet<String>,
    in_batch_artifacts: &HashMap<(Uuid, String, String), VerifiedArtifactRef>,
    in_batch_failed: &HashSet<(Uuid, String)>,
    verified_stored: &HashMap<(Uuid, String, String), VerifiedArtifactRef>,
) -> ChainResolution {
    if consumes.is_empty() {
        return ChainResolution::Ready(HashMap::new());
    }

    let mut params = HashMap::new();

    for rule in consumes {
        let art = if planned_in_batch.contains(&rule.from_plugin) {
            if in_batch_failed.contains(&(image_id, rule.from_plugin.clone())) {
                return ChainResolution::Blocked(format!(
                    "Skipped {file_name}: upstream plugin '{}' failed on this image",
                    rule.from_plugin
                ));
            }
            let Some(art) = in_batch_artifacts.get(&(
                image_id,
                rule.from_plugin.clone(),
                rule.artifact.clone(),
            )) else {
                return ChainResolution::Blocked(format!(
                    "Skipped {file_name}: upstream plugin '{}' did not produce '{}'",
                    rule.from_plugin, rule.artifact
                ));
            };
            art
        } else {
            let Some(art) =
                verified_stored.get(&(image_id, rule.from_plugin.clone(), rule.artifact.clone()))
            else {
                return ChainResolution::Blocked(format!(
                    "Skipped {file_name}: missing stored '{}' artifact from '{}'",
                    rule.artifact, rule.from_plugin
                ));
            };
            art
        };

        if !artifact_matches_format(art, rule.format_prefix.as_deref()) {
            let expected = rule.format_prefix.as_deref().unwrap_or_default();
            return ChainResolution::Blocked(format!(
                "Skipped {file_name}: artifact '{}' from '{}' has format '{}' (expected '{expected}*')",
                rule.artifact, rule.from_plugin, art.format
            ));
        }

        let artifact_path = art.file_path.clone();

        for (key, value) in &rule.set_params {
            params.insert(key.clone(), value.clone());
        }
        params.insert(
            rule.path_param.clone(),
            serde_json::Value::String(artifact_path),
        );
    }

    ChainResolution::Ready(params)
}

/// Loads stored artifact paths from `plugin_image_result` via [`ResultStore`] for all
/// `(from_plugin, artifact)` rules referenced by `selected` without a preceding in-batch
/// producer, filtering out entries whose files no longer exist per `path_exists`.
///
/// # Purity
/// Imperative shell helper: queries Diesel [`ResultStore`] and calls the caller-provided
/// `path_exists` predicate.
pub(crate) fn load_verified_stored_artifacts(
    store: &ResultStore,
    image_ids: &[Uuid],
    selected: &[PlannedPlugin],
    path_exists: impl Fn(&Path) -> bool,
) -> Result<HashMap<(Uuid, String, String), VerifiedArtifactRef>, CommandError> {
    if image_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let selected_pos: HashMap<&str, usize> = selected
        .iter()
        .enumerate()
        .map(|(idx, plugin)| (plugin.id.as_str(), idx))
        .collect();

    let mut queries_needed: HashSet<(String, String)> = HashSet::new();
    for (consumer_idx, consumer) in selected.iter().enumerate() {
        for rule in &consumer.consumes {
            let producer_runs_before = selected_pos
                .get(rule.from_plugin.as_str())
                .is_some_and(|&prod_idx| prod_idx < consumer_idx);
            if !producer_runs_before {
                queries_needed.insert((rule.from_plugin.clone(), rule.artifact.clone()));
            }
        }
    }

    if queries_needed.is_empty() {
        return Ok(HashMap::new());
    }

    let image_id_strings: Vec<String> = image_ids.iter().map(Uuid::to_string).collect();
    let uuid_by_str: HashMap<&str, Uuid> = image_id_strings
        .iter()
        .zip(image_ids.iter())
        .map(|(s, &id)| (s.as_str(), id))
        .collect();

    let mut verified = HashMap::new();
    for (producer_id, artifact_key) in queries_needed {
        let rows = store
            .stored_artifacts_for_images(&image_id_strings, &producer_id, &artifact_key, None)
            .map_err(|err| CommandError {
                code: "DB_ERROR".to_string(),
                message: format!("Failed to query stored upstream plugin artifacts: {err}"),
            })?;

        for (img_str, StoredArtifact { file_path, format }) in rows {
            if !path_exists(Path::new(&file_path)) {
                continue;
            }
            if let Some(&img_uuid) = uuid_by_str.get(img_str.as_str()) {
                verified.insert(
                    (img_uuid, producer_id.clone(), artifact_key.clone()),
                    VerifiedArtifactRef { file_path, format },
                );
            }
        }
    }

    Ok(verified)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn plugin(id: &str, name: &str, consumes: Vec<PluginArtifactConsumption>) -> PlannedPlugin {
        PlannedPlugin {
            id: id.to_string(),
            name: name.to_string(),
            consumes,
        }
    }

    fn stored_png(path: &str) -> VerifiedArtifactRef {
        VerifiedArtifactRef {
            file_path: path.to_string(),
            format: "image/png".to_string(),
        }
    }

    fn m4_consume() -> PluginArtifactConsumption {
        let mut set_params = BTreeMap::new();
        set_params.insert("mask_source".to_string(), serde_json::json!("file"));
        PluginArtifactConsumption {
            from_plugin: "rgb-vegetation-detection".to_string(),
            artifact: "vegetation_mask".to_string(),
            path_param: "mask_path".to_string(),
            set_params,
            format_prefix: Some("image/".to_string()),
        }
    }

    #[test]
    fn sort_plugins_by_dependencies_orders_producers_before_consumers_and_handles_cycles() {
        let m4 = plugin("rgb-vegetation-detection", "M4", vec![]);
        let m5 = plugin("vegetation-coverage-analytics", "M5", vec![m4_consume()]);
        let m6 = plugin("vegetation-condition-analysis", "M6", vec![m4_consume()]);

        let sorted = sort_plugins_by_dependencies(&[m6.clone(), m5.clone(), m4.clone()]);
        let ids: Vec<&str> = sorted.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "rgb-vegetation-detection",
                "vegetation-coverage-analytics",
                "vegetation-condition-analysis",
            ]
        );

        let cyc_a = plugin(
            "plug-b",
            "Beta",
            vec![PluginArtifactConsumption {
                from_plugin: "plug-a".to_string(),
                artifact: "x".to_string(),
                path_param: "p".to_string(),
                set_params: BTreeMap::new(),
                format_prefix: None,
            }],
        );
        let cyc_b = plugin(
            "plug-a",
            "Alpha",
            vec![PluginArtifactConsumption {
                from_plugin: "plug-b".to_string(),
                artifact: "y".to_string(),
                path_param: "p".to_string(),
                set_params: BTreeMap::new(),
                format_prefix: None,
            }],
        );
        let cyc_sorted = sort_plugins_by_dependencies(&[cyc_a, cyc_b]);
        assert_eq!(cyc_sorted.len(), 2);
        assert_eq!(cyc_sorted[0].id, "plug-a");
        assert_eq!(cyc_sorted[1].id, "plug-b");
    }

    #[test]
    fn evaluate_batch_dependencies_detects_wrong_order_even_when_stored_artifact_exists() {
        let m4 = plugin("rgb-vegetation-detection", "RGB Veg", vec![]);
        let m5 = plugin(
            "vegetation-coverage-analytics",
            "Veg Cov",
            vec![m4_consume()],
        );
        let installed = HashMap::from([(m4.id.clone(), m4.clone()), (m5.id.clone(), m5.clone())]);
        let enabled_ids = HashSet::from([m4.id.clone(), m5.id.clone()]);
        let img = Uuid::new_v4();
        let verified_stored = HashMap::from([(
            (img, m4.id.clone(), "vegetation_mask".to_string()),
            stored_png("/tmp/old.png"),
        )]);

        let report = evaluate_batch_dependencies(
            &[m5.clone(), m4.clone()],
            &installed,
            &enabled_ids,
            &[img],
            &verified_stored,
            0,
        );

        assert!(!report.ready);
        assert_eq!(report.issues.len(), 1);
        assert_eq!(report.issues[0].kind, BatchDependencyIssueKind::WrongOrder);
        assert_eq!(
            report.suggested_plugin_ids,
            vec![m4.id.clone(), m5.id.clone()]
        );
    }

    #[test]
    fn evaluate_batch_dependencies_accepts_consumer_alone_when_all_images_have_stored_mask() {
        let m4 = plugin("rgb-vegetation-detection", "RGB Veg", vec![]);
        let m5 = plugin(
            "vegetation-coverage-analytics",
            "Veg Cov",
            vec![m4_consume()],
        );
        let installed = HashMap::from([(m4.id.clone(), m4.clone()), (m5.id.clone(), m5.clone())]);
        let enabled_ids = HashSet::from([m4.id.clone(), m5.id.clone()]);
        let img1 = Uuid::new_v4();
        let img2 = Uuid::new_v4();
        let verified_stored = HashMap::from([
            (
                (img1, m4.id.clone(), "vegetation_mask".to_string()),
                stored_png("/tmp/1.png"),
            ),
            (
                (img2, m4.id.clone(), "vegetation_mask".to_string()),
                stored_png("/tmp/2.png"),
            ),
        ]);

        let report = evaluate_batch_dependencies(
            std::slice::from_ref(&m5),
            &installed,
            &enabled_ids,
            &[img1, img2],
            &verified_stored,
            0,
        );

        assert!(report.ready);
        assert!(report.issues.is_empty());
        assert_eq!(report.stored_ready.len(), 1);
        assert_eq!(report.stored_ready[0].ready_image_count, 2);
        assert_eq!(report.stored_ready[0].total_image_count, 2);
    }

    #[test]
    fn evaluate_batch_dependencies_blocks_partial_missing_stored_mask_and_suggests_producer() {
        let m4 = plugin("rgb-vegetation-detection", "RGB Veg", vec![]);
        let m5 = plugin(
            "vegetation-coverage-analytics",
            "Veg Cov",
            vec![m4_consume()],
        );
        let installed = HashMap::from([(m4.id.clone(), m4.clone()), (m5.id.clone(), m5.clone())]);
        let enabled_ids = HashSet::from([m4.id.clone(), m5.id.clone()]);
        let img1 = Uuid::new_v4();
        let img2 = Uuid::new_v4();
        let verified_stored = HashMap::from([(
            (img1, m4.id.clone(), "vegetation_mask".to_string()),
            stored_png("/tmp/1.png"),
        )]);

        let report = evaluate_batch_dependencies(
            std::slice::from_ref(&m5),
            &installed,
            &enabled_ids,
            &[img1, img2],
            &verified_stored,
            1,
        );

        assert!(!report.ready);
        assert_eq!(report.skipped_dngs, 1);
        assert_eq!(report.issues.len(), 1);
        assert_eq!(
            report.issues[0].kind,
            BatchDependencyIssueKind::MissingUpstreamArtifact
        );
        assert_eq!(report.issues[0].missing_image_count, 1);
        assert_eq!(report.issues[0].total_image_count, 2);
        assert_eq!(report.suggested_plugin_ids, vec![m4.id, m5.id]);
    }

    #[test]
    fn evaluate_batch_dependencies_reports_producer_unavailable_when_disabled_or_missing() {
        let m5 = plugin(
            "vegetation-coverage-analytics",
            "Veg Cov",
            vec![m4_consume()],
        );
        let installed = HashMap::from([(m5.id.clone(), m5.clone())]);
        let enabled_ids = HashSet::from([m5.id.clone()]);
        let img1 = Uuid::new_v4();

        let report = evaluate_batch_dependencies(
            std::slice::from_ref(&m5),
            &installed,
            &enabled_ids,
            &[img1],
            &HashMap::new(),
            0,
        );

        assert!(!report.ready);
        assert_eq!(report.issues.len(), 1);
        assert_eq!(
            report.issues[0].kind,
            BatchDependencyIssueKind::ProducerUnavailable
        );
        assert!(report.suggested_plugin_ids.is_empty());
    }

    #[test]
    fn resolve_chained_parameters_blocks_when_in_batch_upstream_failed_without_using_stale_db_mask()
    {
        let img = Uuid::new_v4();
        let consumes = vec![m4_consume()];
        let planned_in_batch = HashSet::from(["rgb-vegetation-detection".to_string()]);
        let in_batch_failed = HashSet::from([(img, "rgb-vegetation-detection".to_string())]);
        let verified_stored = HashMap::from([(
            (
                img,
                "rgb-vegetation-detection".to_string(),
                "vegetation_mask".to_string(),
            ),
            stored_png("/tmp/stale.png"),
        )]);

        let res = resolve_chained_parameters(
            img,
            "DJI_0001.JPG",
            &consumes,
            &planned_in_batch,
            &HashMap::new(),
            &in_batch_failed,
            &verified_stored,
        );

        assert!(matches!(res, ChainResolution::Blocked(_)));
    }

    #[test]
    fn resolve_chained_parameters_injects_path_and_set_params_from_in_batch_or_stored_artifact() {
        let img = Uuid::new_v4();
        let consumes = vec![m4_consume()];

        let in_batch = HashMap::from([(
            (
                img,
                "rgb-vegetation-detection".to_string(),
                "vegetation_mask".to_string(),
            ),
            VerifiedArtifactRef {
                file_path: "/runs/fresh_mask.png".to_string(),
                format: "image/png".to_string(),
            },
        )]);
        let res_fresh = resolve_chained_parameters(
            img,
            "DJI_0001.JPG",
            &consumes,
            &HashSet::from(["rgb-vegetation-detection".to_string()]),
            &in_batch,
            &HashSet::new(),
            &HashMap::new(),
        );
        match res_fresh {
            ChainResolution::Ready(params) => {
                assert_eq!(params["mask_path"], "/runs/fresh_mask.png");
                assert_eq!(params["mask_source"], "file");
            }
            ChainResolution::Blocked(err) => panic!("expected Ready, got Blocked({err})"),
        }

        let stored = HashMap::from([(
            (
                img,
                "rgb-vegetation-detection".to_string(),
                "vegetation_mask".to_string(),
            ),
            stored_png("/runs/stored_mask.png"),
        )]);
        let res_stored = resolve_chained_parameters(
            img,
            "DJI_0001.JPG",
            &consumes,
            &HashSet::new(),
            &HashMap::new(),
            &HashSet::new(),
            &stored,
        );
        match res_stored {
            ChainResolution::Ready(params) => {
                assert_eq!(params["mask_path"], "/runs/stored_mask.png");
                assert_eq!(params["mask_source"], "file");
            }
            ChainResolution::Blocked(err) => panic!("expected Ready, got Blocked({err})"),
        }
    }

    #[test]
    fn load_verified_stored_artifacts_skips_deleted_files_on_disk() {
        let store = ResultStore::in_memory();
        let img1 = Uuid::new_v4();
        let img2 = Uuid::new_v4();

        store
            .upsert_result(
                &img1.to_string(),
                None,
                "rgb-vegetation-detection",
                None,
                &serde_json::json!({}),
                &serde_json::json!({
                    "vegetation_mask": { "file_path": "/present/mask1.png", "format": "image/png" }
                }),
            )
            .unwrap();
        store
            .upsert_result(
                &img2.to_string(),
                None,
                "rgb-vegetation-detection",
                None,
                &serde_json::json!({}),
                &serde_json::json!({
                    "vegetation_mask": { "file_path": "/missing/mask2.png", "format": "image/png" }
                }),
            )
            .unwrap();

        let selected = vec![plugin("veg-cov", "Veg Cov", vec![m4_consume()])];
        let verified = load_verified_stored_artifacts(&store, &[img1, img2], &selected, |p| {
            p == Path::new("/present/mask1.png")
        })
        .unwrap();

        assert_eq!(verified.len(), 1);
        assert_eq!(
            verified.get(&(
                img1,
                "rgb-vegetation-detection".to_string(),
                "vegetation_mask".to_string()
            )),
            Some(&VerifiedArtifactRef {
                file_path: "/present/mask1.png".to_string(),
                format: "image/png".to_string(),
            })
        );
    }

    #[test]
    fn evaluate_and_resolve_respect_distinct_format_prefixes_for_shared_stored_artifact() {
        let store = ResultStore::in_memory();
        let img = Uuid::new_v4();

        store
            .upsert_result(
                &img.to_string(),
                None,
                "rgb-vegetation-detection",
                None,
                &serde_json::json!({}),
                &serde_json::json!({
                    "vegetation_mask": { "file_path": "/present/mask1.png", "format": "image/png" }
                }),
            )
            .unwrap();

        let tiff_consumer = plugin(
            "c-tiff",
            "TIFF Consumer",
            vec![PluginArtifactConsumption {
                from_plugin: "rgb-vegetation-detection".to_string(),
                artifact: "vegetation_mask".to_string(),
                path_param: "mask_path".to_string(),
                set_params: BTreeMap::new(),
                format_prefix: Some("image/tiff".to_string()),
            }],
        );
        let png_consumer = plugin(
            "c-png",
            "PNG Consumer",
            vec![PluginArtifactConsumption {
                from_plugin: "rgb-vegetation-detection".to_string(),
                artifact: "vegetation_mask".to_string(),
                path_param: "mask_path".to_string(),
                set_params: BTreeMap::new(),
                format_prefix: Some("image/png".to_string()),
            }],
        );

        let selected = vec![tiff_consumer.clone(), png_consumer.clone()];
        let verified = load_verified_stored_artifacts(&store, &[img], &selected, |_| true).unwrap();

        let installed = HashMap::from([
            (tiff_consumer.id.clone(), tiff_consumer.clone()),
            (png_consumer.id.clone(), png_consumer.clone()),
        ]);
        let enabled_ids = HashSet::from([tiff_consumer.id.clone(), png_consumer.id.clone()]);
        let report =
            evaluate_batch_dependencies(&selected, &installed, &enabled_ids, &[img], &verified, 0);

        // c-png matches image/png (ready); c-tiff mismatches image/tiff (ProducerUnavailable).
        assert!(!report.ready);
        assert_eq!(report.stored_ready.len(), 1);
        assert_eq!(report.stored_ready[0].consumer_id, "c-png");
        assert_eq!(report.issues.len(), 1);
        assert_eq!(report.issues[0].consumer_id, "c-tiff");

        assert!(matches!(
            resolve_chained_parameters(
                img,
                "a.jpg",
                &tiff_consumer.consumes,
                &HashSet::new(),
                &HashMap::new(),
                &HashSet::new(),
                &verified,
            ),
            ChainResolution::Blocked(_)
        ));
        assert!(matches!(
            resolve_chained_parameters(
                img,
                "a.jpg",
                &png_consumer.consumes,
                &HashSet::new(),
                &HashMap::new(),
                &HashSet::new(),
                &verified,
            ),
            ChainResolution::Ready(_)
        ));
    }
}
