//! # Mask chaining for per-plot photo analysis (Module 9)
//!
//! Some plugins measure a vegetation mask rather than the raw photo: their
//! `plugin.yaml` declares `consumes` rules (for example Vegetation Coverage
//! Analytics takes `vegetation_mask` from `rgb-vegetation-detection` as its
//! `mask_path`, with `mask_source: file`). Run on its own, such a plugin falls
//! back to deriving a mask from the RGB photo itself. For a plot run from a
//! flight photo, every rule is resolved first, per photo:
//!
//! 1. a mask produced earlier in the same plot run (`produced`); failing that,
//! 2. the newest stored run of the producer on that photo
//!    (`plugin_image_result`) whose mask file still exists, has the declared
//!    format and covers the **whole** photo; failing that,
//! 3. [`MaskChainStep::RunProducer`]: the dialog runs the producer on the
//!    whole photo (no AOI) and asks again with that run in `produced`.
//!
//! The consumer then gets the mask's path in `path_param` plus the rule's
//! `set_params`, so it reads the producer's mask and never derives its own
//! from the raw photo. The same rules drive Module 2's batch chaining
//! (`plugin_manager::batch_dependencies`); this is its per-photo counterpart
//! for plots.
//!
//! **Why "whole photo"**: a producer run with an AOI (Map Explorer's AOI
//! menu) blanks everything outside that AOI and writes the mask as RGBA, with
//! the outside transparent; a run without one writes a plain grayscale mask.
//! A clipped mask would read as "no vegetation" for any plot outside the old
//! AOI, so only masks without an alpha channel are reused. The mask lies on
//! the photo's unrotated `image_bounds` box, as the consumer expects.
//!
//! # Functional Core / Imperative Shell
//!
//! Rule resolution and parameter building are pure; reading stored runs and
//! checking mask files are the shell. Follows NFR-9.1.6–9.1.7.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::modules::module_09::db_io::with_orm;
use crate::modules::module_09::orm_schema::plugin_image_result;
use crate::modules::module_09::orm_struct::PluginResultRow;
use crate::modules::module_09::plots::PlotError;
use crate::plugin_manager::models::PluginArtifactConsumption;
use crate::plugin_manager::result_store::ImagePluginResult;

/// `(producer plugin id, artifact key)`.
type ArtifactKey = (String, String);

// ============================================================================
// DTOs
// ============================================================================

/// An artifact file a producer wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactFile {
    /// Path of the file.
    pub file_path: String,
    /// File format.
    pub format: String,
}

/// A producer run made during the current plot run, as its job result
/// reported it (`artifacts` is the result's `artifacts` object).
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProducedRun {
    /// Id of the plugin that produced the value.
    pub plugin_id: String,
    /// Outputs of the run, as JSON.
    #[serde(default)]
    pub artifacts: Value,
}

/// Where a chained input came from.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ArtifactOrigin {
    /// A stored run of the producer, reused.
    Stored,
    /// A producer run made for this plot run.
    Fresh,
}

/// One resolved `consumes` rule.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChainInput {
    /// Id of the plugin that produced the output.
    pub producer_id: String,
    /// Name of the output.
    pub artifact: String,
    /// Path of the file.
    pub file_path: String,
    /// Where the output came from.
    pub origin: ArtifactOrigin,
}

/// What the dialog does next for one photo.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum MaskChainStep {
    /// Run the consumer with these extra parameters (empty without rules).
    Ready {
        /// Extra parameters for the consumer.
        parameters: Map<String, Value>,
        /// Upstream outputs the parameters point to.
        inputs: Vec<ChainInput>,
    },
    /// Run this producer on the whole photo first, then ask again.
    RunProducer {
        /// Id of the plugin to run.
        producer_id: String,
        /// Name of the output it must produce.
        artifact: String,
    },
    /// The consumer cannot run on this photo.
    Blocked {
        /// Why it cannot run.
        reason: String,
    },
}

/// Everything a rule can be resolved from, already checked on disk.
#[derive(Debug, Clone, Default)]
pub struct ChainSources {
    /// Usable artifacts of producer runs made in this plot run.
    pub fresh: HashMap<ArtifactKey, ArtifactFile>,
    /// Usable artifacts of stored producer runs on the photo.
    pub stored: HashMap<ArtifactKey, ArtifactFile>,
    /// Producers already run on the photo in this plot run.
    pub ran: HashSet<String>,
    /// Producers that are installed and enabled.
    pub enabled: HashSet<String>,
}

// ============================================================================
// 1. FUNCTIONAL CORE (Pure Functions, Zero I/O)
// ============================================================================

fn key(rule: &PluginArtifactConsumption) -> ArtifactKey {
    (rule.from_plugin.clone(), rule.artifact.clone())
}

/// The artifact `key` of a result's `artifacts` object, when it names a
/// file. Pure.
pub fn artifact_file(artifacts: &Value, key: &str) -> Option<ArtifactFile> {
    let entry = artifacts.get(key)?;
    entry
        .get("file_path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .map(|path| ArtifactFile {
            file_path: path.to_string(),
            format: entry
                .get("format")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        })
}

/// Whether the artifact has the rule's declared format (any without one). Pure.
pub fn format_matches(file: &ArtifactFile, rule: &PluginArtifactConsumption) -> bool {
    rule.format_prefix
        .as_deref()
        .is_none_or(|prefix| file.format.starts_with(prefix))
}

/// The newest artifact of `producer_runs` (newest first) for `rule` that has
/// the declared format and passes `usable` (the shell's disk checks). Pure
/// apart from `usable`.
pub fn newest_usable(
    rule: &PluginArtifactConsumption,
    producer_runs: &[ImagePluginResult],
    usable: impl Fn(&ArtifactFile) -> bool,
) -> Option<ArtifactFile> {
    producer_runs
        .iter()
        .filter(|run| run.plugin_id == rule.from_plugin)
        .filter_map(|run| artifact_file(&run.artifacts, &rule.artifact))
        .filter(|file| format_matches(file, rule))
        .find(|file| usable(file))
}

/// The artifacts `rules` ask for among this run's producer runs, the latest
/// run of a producer first, that pass `usable`. Pure apart from `usable`.
pub fn fresh_artifacts(
    rules: &[PluginArtifactConsumption],
    produced: &[ProducedRun],
    usable: impl Fn(&ArtifactFile) -> bool,
) -> HashMap<ArtifactKey, ArtifactFile> {
    rules
        .iter()
        .filter_map(|rule| {
            produced
                .iter()
                .rev()
                .filter(|run| run.plugin_id == rule.from_plugin)
                .filter_map(|run| artifact_file(&run.artifacts, &rule.artifact))
                .filter(|file| format_matches(file, rule))
                .find(|file| usable(file))
                .map(|file| (key(rule), file))
        })
        .collect()
}

fn chain_input(
    rule: &PluginArtifactConsumption,
    file: &ArtifactFile,
    origin: ArtifactOrigin,
) -> ChainInput {
    ChainInput {
        producer_id: rule.from_plugin.clone(),
        artifact: rule.artifact.clone(),
        file_path: file.file_path.clone(),
        origin,
    }
}

/// One rule: a fresh artifact, then a stored one, otherwise why not. Pure.
fn resolve_rule(
    rule: &PluginArtifactConsumption,
    sources: &ChainSources,
) -> Result<ChainInput, MaskChainStep> {
    let fresh = sources
        .fresh
        .get(&key(rule))
        .map(|file| chain_input(rule, file, ArtifactOrigin::Fresh));
    let stored = || {
        sources
            .stored
            .get(&key(rule))
            .map(|file| chain_input(rule, file, ArtifactOrigin::Stored))
    };
    fresh.or_else(stored).ok_or_else(|| {
        match (
            sources.ran.contains(&rule.from_plugin),
            sources.enabled.contains(&rule.from_plugin),
        ) {
            (true, _) => MaskChainStep::Blocked {
                reason: format!(
                    "'{}' ran on this photo but produced no usable '{}'",
                    rule.from_plugin, rule.artifact
                ),
            },
            (false, false) => MaskChainStep::Blocked {
                reason: format!(
                    "needs '{}' from '{}', which is not installed or not enabled",
                    rule.artifact, rule.from_plugin
                ),
            },
            (false, true) => MaskChainStep::RunProducer {
                producer_id: rule.from_plugin.clone(),
                artifact: rule.artifact.clone(),
            },
        }
    })
}

/// Consumer parameters: each rule's `set_params`, then its `path_param` set
/// to the artifact path. Pure.
pub fn chained_parameters(
    rules: &[PluginArtifactConsumption],
    inputs: &[ChainInput],
) -> Map<String, Value> {
    rules
        .iter()
        .zip(inputs)
        .flat_map(|(rule, input)| {
            rule.set_params
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .chain(std::iter::once((
                    rule.path_param.clone(),
                    Value::String(input.file_path.clone()),
                )))
        })
        .collect()
}

/// The next step for one photo. A blocked rule wins over a producer still to
/// run, so no producer runs for a consumer that cannot run anyway. Pure.
pub fn resolve_mask_chain(
    rules: &[PluginArtifactConsumption],
    sources: &ChainSources,
) -> MaskChainStep {
    let resolved: Vec<Result<ChainInput, MaskChainStep>> = rules
        .iter()
        .map(|rule| resolve_rule(rule, sources))
        .collect();
    let first = |wanted: fn(&MaskChainStep) -> bool| {
        resolved
            .iter()
            .filter_map(|outcome| outcome.as_ref().err())
            .find(|step| wanted(step))
            .cloned()
    };
    first(|step| matches!(step, MaskChainStep::Blocked { .. }))
        .or_else(|| first(|step| matches!(step, MaskChainStep::RunProducer { .. })))
        .unwrap_or_else(|| {
            let inputs: Vec<ChainInput> = resolved.into_iter().filter_map(Result::ok).collect();
            MaskChainStep::Ready {
                parameters: chained_parameters(rules, &inputs),
                inputs,
            }
        })
}

// ============================================================================
// 2. IMPERATIVE SHELL (Database and File Checks)
// ============================================================================

fn file_exists(file: &ArtifactFile) -> bool {
    Path::new(&file.file_path).is_file()
}

/// Whether a mask file covers the whole photo: it decodes and has no alpha
/// channel (see the module docs). Reads only the image header. Impure.
pub fn covers_whole_photo(file: &ArtifactFile) -> bool {
    image::ImageReader::open(&file.file_path)
        .and_then(|reader| reader.with_guessed_format())
        .ok()
        .and_then(|reader| reader.into_decoder().ok())
        .is_some_and(|decoder| !image::ImageDecoder::color_type(&decoder).has_alpha())
}

/// Stored runs of `producers` on `image_id`, newest first. Impure.
fn producer_runs(
    db: &mut SqliteConnection,
    image_id: &str,
    producers: &[String],
) -> Result<Vec<ImagePluginResult>, PlotError> {
    Ok(plugin_image_result::table
        .filter(plugin_image_result::image_id.eq(image_id))
        .filter(plugin_image_result::plugin_id.eq_any(producers))
        .order(plugin_image_result::created_at.desc())
        .select(PluginResultRow::as_select())
        .load(db)?
        .into_iter()
        .map(PluginResultRow::into_result)
        .collect())
}

/// The next chaining step for running a consumer with `rules` on flight photo
/// `image_id`, given the producer runs made so far in this plot run. Impure:
/// reads `plugin_image_result` and checks mask files.
pub(crate) fn resolve_plot_mask_chain(
    conn: &Connection,
    rules: &[PluginArtifactConsumption],
    enabled: HashSet<String>,
    image_id: &str,
    produced: &[ProducedRun],
) -> Result<MaskChainStep, PlotError> {
    let producers: Vec<String> = rules
        .iter()
        .map(|rule| rule.from_plugin.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let runs = match producers.is_empty() {
        true => Vec::new(),
        false => with_orm(conn, |db| producer_runs(db, image_id, &producers))?,
    };
    let stored = rules
        .iter()
        .filter_map(|rule| {
            newest_usable(rule, &runs, |file| {
                file_exists(file) && covers_whole_photo(file)
            })
            .map(|file| (key(rule), file))
        })
        .collect();
    let sources = ChainSources {
        fresh: fresh_artifacts(rules, produced, file_exists),
        stored,
        ran: produced.iter().map(|run| run.plugin_id.clone()).collect(),
        enabled,
    };
    Ok(resolve_mask_chain(rules, &sources))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_manager::result_store::{migrate_result_schema, upsert_result};
    use serde_json::json;
    use std::collections::BTreeMap;

    const M4: &str = "rgb-vegetation-detection";
    const MASK: &str = "vegetation_mask";

    fn mask_rule() -> PluginArtifactConsumption {
        PluginArtifactConsumption {
            from_plugin: M4.to_string(),
            artifact: MASK.to_string(),
            path_param: "mask_path".to_string(),
            set_params: BTreeMap::from([("mask_source".to_string(), json!("file"))]),
            format_prefix: Some("image/".to_string()),
        }
    }

    fn png(path: &str) -> ArtifactFile {
        ArtifactFile {
            file_path: path.to_string(),
            format: "image/png".to_string(),
        }
    }

    fn mask_artifacts(path: &str) -> Value {
        json!({ MASK: { "file_path": path, "format": "image/png" } })
    }

    fn stored_run(id: &str, plugin_id: &str, artifacts: Value) -> ImagePluginResult {
        ImagePluginResult {
            id: id.to_string(),
            image_id: "img".to_string(),
            session_id: None,
            plugin_id: plugin_id.to_string(),
            execution_id: None,
            metrics: json!({}),
            artifacts,
            created_at: String::new(),
        }
    }

    /// The parameters and inputs of a `Ready` step; panics on any other.
    fn ready(step: MaskChainStep) -> (Map<String, Value>, Vec<ChainInput>) {
        match step {
            MaskChainStep::Ready { parameters, inputs } => (parameters, inputs),
            other => panic!("expected ready, got {other:?}"),
        }
    }

    fn enabled(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn a_plugin_without_rules_runs_as_it_is() {
        assert_eq!(
            resolve_mask_chain(&[], &ChainSources::default()),
            MaskChainStep::Ready {
                parameters: Map::new(),
                inputs: Vec::new(),
            }
        );
    }

    #[test]
    fn a_stored_mask_becomes_the_mask_path_with_the_rule_settings() {
        let sources = ChainSources {
            stored: HashMap::from([(key(&mask_rule()), png("/runs/m4/mask.png"))]),
            enabled: enabled(&[M4]),
            ..ChainSources::default()
        };
        let (parameters, inputs) = ready(resolve_mask_chain(&[mask_rule()], &sources));
        assert_eq!(parameters["mask_path"], json!("/runs/m4/mask.png"));
        assert_eq!(parameters["mask_source"], json!("file"));
        assert_eq!(inputs[0].origin, ArtifactOrigin::Stored);
    }

    #[test]
    fn a_mask_made_in_this_run_wins_over_a_stored_one() {
        let sources = ChainSources {
            fresh: HashMap::from([(key(&mask_rule()), png("/runs/new/mask.png"))]),
            stored: HashMap::from([(key(&mask_rule()), png("/runs/old/mask.png"))]),
            ran: enabled(&[M4]),
            enabled: enabled(&[M4]),
        };
        let (parameters, inputs) = ready(resolve_mask_chain(&[mask_rule()], &sources));
        assert_eq!(parameters["mask_path"], json!("/runs/new/mask.png"));
        assert_eq!(inputs[0].origin, ArtifactOrigin::Fresh);
    }

    #[test]
    fn without_a_mask_the_producer_runs_first_and_never_twice() {
        let fresh_start = ChainSources {
            enabled: enabled(&[M4]),
            ..ChainSources::default()
        };
        assert_eq!(
            resolve_mask_chain(&[mask_rule()], &fresh_start),
            MaskChainStep::RunProducer {
                producer_id: M4.to_string(),
                artifact: MASK.to_string(),
            }
        );
        let already_ran = ChainSources {
            ran: enabled(&[M4]),
            ..fresh_start
        };
        assert!(matches!(
            resolve_mask_chain(&[mask_rule()], &already_ran),
            MaskChainStep::Blocked { .. }
        ));
    }

    #[test]
    fn a_missing_producer_blocks_before_any_other_producer_runs() {
        let other = PluginArtifactConsumption {
            from_plugin: "other-producer".to_string(),
            artifact: "other_mask".to_string(),
            ..mask_rule()
        };
        let sources = ChainSources {
            enabled: enabled(&[M4]),
            ..ChainSources::default()
        };
        match resolve_mask_chain(&[mask_rule(), other], &sources) {
            MaskChainStep::Blocked { reason } => assert!(reason.contains("other-producer")),
            step => panic!("expected blocked, got {step:?}"),
        }
    }

    #[test]
    fn the_newest_usable_stored_mask_of_the_producer_is_chosen() {
        let runs = [
            stored_run("newest_clipped", M4, mask_artifacts("/clipped.png")),
            stored_run(
                "other_plugin",
                "landcover",
                mask_artifacts("/landcover.png"),
            ),
            stored_run(
                "wrong_format",
                M4,
                json!({ MASK: { "file_path": "/mask.geojson", "format": "application/geo+json" } }),
            ),
            stored_run("whole", M4, mask_artifacts("/whole.png")),
            stored_run("older_whole", M4, mask_artifacts("/older.png")),
        ];
        let chosen = newest_usable(&mask_rule(), &runs, |file| file.file_path != "/clipped.png");
        assert_eq!(chosen, Some(png("/whole.png")));
        assert_eq!(newest_usable(&mask_rule(), &runs, |_| false), None);
    }

    #[test]
    fn fresh_artifacts_use_the_latest_producer_run() {
        let produced = [
            ProducedRun {
                plugin_id: M4.to_string(),
                artifacts: mask_artifacts("/first.png"),
            },
            ProducedRun {
                plugin_id: M4.to_string(),
                artifacts: mask_artifacts("/second.png"),
            },
            ProducedRun {
                plugin_id: M4.to_string(),
                artifacts: json!({}),
            },
        ];
        let fresh = fresh_artifacts(&[mask_rule()], &produced, |_| true);
        assert_eq!(fresh.get(&key(&mask_rule())), Some(&png("/second.png")));
    }

    #[test]
    fn steps_serialise_with_a_kind_tag_and_camel_case_fields() {
        let step = MaskChainStep::RunProducer {
            producer_id: M4.to_string(),
            artifact: MASK.to_string(),
        };
        assert_eq!(
            serde_json::to_value(step).unwrap(),
            json!({ "kind": "runProducer", "producerId": M4, "artifact": MASK })
        );
        let produced: ProducedRun =
            serde_json::from_value(json!({ "pluginId": M4, "artifacts": {} })).unwrap();
        assert_eq!(produced.plugin_id, M4);
    }

    #[test]
    fn only_a_grayscale_mask_counts_as_covering_the_whole_photo() {
        let dir = tempfile::tempdir().unwrap();
        let whole = dir.path().join("whole.png");
        image::GrayImage::from_pixel(4, 4, image::Luma([255]))
            .save(&whole)
            .unwrap();
        let clipped = dir.path().join("clipped.png");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 255, 255, 0]))
            .save(&clipped)
            .unwrap();
        assert!(covers_whole_photo(&png(&whole.to_string_lossy())));
        assert!(!covers_whole_photo(&png(&clipped.to_string_lossy())));
        assert!(!covers_whole_photo(&png(&dir
            .path()
            .join("gone.png")
            .to_string_lossy())));
    }

    #[test]
    fn stored_runs_are_read_per_photo_and_clipped_masks_are_skipped() {
        let (conn, dir) = crate::modules::module_09::db_io::test_db().into_parts();
        migrate_result_schema(&conn).unwrap();
        let clipped = dir.path().join("clipped.png");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 255, 255, 0]))
            .save(&clipped)
            .unwrap();
        let whole = dir.path().join("whole.png");
        image::GrayImage::from_pixel(4, 4, image::Luma([255]))
            .save(&whole)
            .unwrap();
        let clipped_path = clipped.to_string_lossy().into_owned();
        let whole_path = whole.to_string_lossy().into_owned();

        // Only an AOI-clipped mask stored for this photo: the producer must run.
        upsert_result(
            &conn,
            "photo_a",
            None,
            M4,
            Some("e1"),
            &json!({}),
            &mask_artifacts(&clipped_path),
        )
        .unwrap();
        let first =
            resolve_plot_mask_chain(&conn, &[mask_rule()], enabled(&[M4]), "photo_a", &[]).unwrap();
        assert!(matches!(first, MaskChainStep::RunProducer { .. }));

        // The producer's fresh whole-photo mask is then chained.
        let produced = [ProducedRun {
            plugin_id: M4.to_string(),
            artifacts: mask_artifacts(&whole_path),
        }];
        let second =
            resolve_plot_mask_chain(&conn, &[mask_rule()], enabled(&[M4]), "photo_a", &produced)
                .unwrap();
        let (parameters, _) = ready(second);
        assert_eq!(parameters["mask_path"], json!(whole_path));

        // A whole-photo mask stored for another photo is reused there.
        upsert_result(
            &conn,
            "photo_b",
            None,
            M4,
            Some("e2"),
            &json!({}),
            &mask_artifacts(&whole_path),
        )
        .unwrap();
        let reused =
            resolve_plot_mask_chain(&conn, &[mask_rule()], enabled(&[M4]), "photo_b", &[]).unwrap();
        let (_, inputs) = ready(reused);
        assert_eq!(inputs[0].origin, ArtifactOrigin::Stored);
        assert_eq!(inputs[0].file_path, whole_path);
    }
}
