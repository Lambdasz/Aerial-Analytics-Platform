//! Plot import tally and Map Explorer layer building (Module 9).
//!
//! Everything here except [`import_candidates`] is pure: the Tauri commands in
//! `crate::commands::plots` read the database, call these functions, and do
//! the I/O (saving the layer, emitting events).
//!
//! Follows the functional style rules NFR-9.1.6–9.1.7
//! (`src/modules/module-09/REQUIREMENTS.md`).

use std::collections::BTreeMap;

use rusqlite::Connection;
use serde::Serialize;
use serde_json::{json, Value};

use super::appended;
use super::indicators::IndicatorRecord;
use super::plots::{insert_plot, polygon_from_geometry, PlotRecord};
use crate::modules::module_03::sp_result::types::{
    FieldDef, LayerDisplayMode, LayerPayload, SpatialGeometry, SpatialProperties, SpatialResult,
};

/// Result of a plot import.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlotImportOutcome {
    /// Plots that were imported.
    pub plots: Vec<PlotRecord>,
    /// Features that were skipped, with the reason.
    pub skipped: Vec<String>,
}

/// Stores every parsed candidate as a plot. Candidates that fail validation or
/// insertion are added to `skipped` instead of aborting the import (FR-9.1.2).
/// Impure — writes rows.
pub fn import_candidates(
    conn: &Connection,
    project_id: Option<String>,
    parsed: crate::plot::ImportResult,
) -> (Vec<PlotRecord>, Vec<String>) {
    parsed.plots.into_iter().fold(
        (Vec::new(), parsed.skipped),
        |(stored, skipped), candidate| {
            let geometry = json!({ "type": "Polygon", "coordinates": candidate.rings });
            match polygon_from_geometry(&geometry).and_then(|polygon| {
                insert_plot(
                    conn,
                    project_id.clone(),
                    None,
                    &candidate.plot_name,
                    &polygon,
                    None,
                )
            }) {
                Ok(record) => (appended(stored, record), skipped),
                Err(error) => (
                    stored,
                    appended(skipped, format!("{}: {error}", candidate.plot_name)),
                ),
            }
        },
    )
}

/// Turns the import tally into an outcome; an import that stored nothing is an
/// error that explains why. Pure.
pub fn import_outcome(
    stored: Vec<PlotRecord>,
    skipped: Vec<String>,
) -> Result<PlotImportOutcome, String> {
    match (stored.is_empty(), skipped.is_empty()) {
        (true, true) => Err("the file contains no plots".to_string()),
        (true, false) => Err(format!(
            "no plot could be imported ({})",
            skipped.join("; ")
        )),
        (false, _) => Ok(PlotImportOutcome {
            plots: stored,
            skipped,
        }),
    }
}

/// Property key of one indicator in the plot layer: plugin and indicator name,
/// so the same metric from two plugins never collides (FR-9.6.3). Pure.
pub fn indicator_property_key(plugin_id: &str, indicator: &str) -> String {
    format!("ind_{plugin_id}_{indicator}")
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'a'..='z' | '0'..='9' | '_' => c,
            _ => '_',
        })
        .collect()
}

/// Display value of a stored indicator: the number, otherwise the text. Pure.
fn indicator_value(row: &IndicatorRecord) -> Option<Value> {
    row.value
        .map(|value| json!(value))
        .or_else(|| row.text_value.as_ref().map(|text| json!(text)))
}

/// Indicator a plugin stores to colour its plot on the map. Module 5 (vegetation
/// coverage analytics) owns the coverage-to-colour rule; Module 9 copies the
/// colour it was given and never maps a percentage to a colour.
pub const FILL_COLOR_KEY: &str = "fill_color";

/// Module 5's coverage class indicator (`low` / `medium` / `high`).
pub const CLASSIFICATION_KEY: &str = "classification";

/// Neutral style of a plot no plugin coloured (the layer's default polygon
/// style in Map Explorer).
pub const DEFAULT_PLOT_COLOR: &str = "#0066cc";
const DEFAULT_PLOT_OPACITY: f64 = 0.25;

// TODO(module-05): remove once vegetation-coverage-analytics emits fill_color in metrics
/// Module 5's plugin id, read only by the temporary class fallback.
const COVERAGE_PLUGIN_ID: &str = "vegetation-coverage-analytics";

/// Whether `text` is a `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` colour, the
/// forms Map Explorer accepts for a feature's `fill`. Pure.
pub fn is_hex_color(text: &str) -> bool {
    text.strip_prefix('#').is_some_and(|digits| {
        matches!(digits.len(), 3 | 4 | 6 | 8) && digits.chars().all(|c| c.is_ascii_hexdigit())
    })
}

/// Whether `row` came from its plugin's latest save for its plot. One save
/// stamps every indicator with the same time, so an older row is a value the
/// latest run did not write: a colour left over from a direct run must not
/// paint a plot that was measured again on an existing mask. Pure.
fn from_latest_save(row: &IndicatorRecord, indicators: &[IndicatorRecord]) -> bool {
    indicators
        .iter()
        .filter(|other| other.plot_id == row.plot_id && other.plugin_id == row.plugin_id)
        .all(|other| other.created_at <= row.created_at)
}

/// Fill colour of a plot: the valid `fill_color` a plugin stored with its
/// latest run for that plot, the newest one when several plugins stored one.
/// `None` (no run, another plugin, or a run that gave no colour) leaves the
/// plot in the layer's single default style. Pure.
pub fn plot_fill_color<'a>(plot_id: &str, indicators: &'a [IndicatorRecord]) -> Option<&'a str> {
    indicators
        .iter()
        .filter(|row| row.plot_id == plot_id && row.indicator == FILL_COLOR_KEY)
        .filter(|row| from_latest_save(row, indicators))
        .filter_map(|row| {
            row.text_value
                .as_deref()
                .map(str::trim)
                .filter(|color| is_hex_color(color))
                .map(|color| (row.created_at.as_str(), color))
        })
        .max_by(|left, right| left.0.cmp(right.0))
        .map(|(_, color)| color)
}

// TODO(module-05): remove once vegetation-coverage-analytics emits fill_color in metrics
/// Temporary fill of a Module 5 coverage class. Module 5 v1.2.2 returns only
/// `classification` in its metrics and puts its colours in its GeoJSON
/// artifacts, which are not stored per plot; these are the `fill` values of
/// its `classification_style`. Any other class has no colour. Pure.
fn class_fill_color(class: &str) -> Option<&'static str> {
    match class.trim() {
        "low" => Some("#ef4444"),
        "medium" => Some("#f59e0b"),
        "high" => Some("#10b981"),
        _ => None,
    }
}

// TODO(module-05): remove once vegetation-coverage-analytics emits fill_color in metrics
/// Temporary fill of a plot from the coverage class Module 5 stored with its
/// latest run for that plot. Another plugin's `classification`, or a class left
/// over from an earlier run, gives none. Pure.
fn plot_class_color(plot_id: &str, indicators: &[IndicatorRecord]) -> Option<&'static str> {
    indicators
        .iter()
        .filter(|row| {
            row.plot_id == plot_id
                && row.plugin_id == COVERAGE_PLUGIN_ID
                && row.indicator == CLASSIFICATION_KEY
        })
        .filter(|row| from_latest_save(row, indicators))
        .find_map(|row| row.text_value.as_deref().and_then(class_fill_color))
}

/// Map colour of a plot (FR-9.8.7): the plugin's `fill_color` first, then the
/// temporary Module 5 class fallback. `None` keeps the neutral default style
/// ([`DEFAULT_PLOT_COLOR`]): an unanalysed plot, a plugin that gives no
/// colour (Modules 4, 6, 7, 8), or a plot measured on an existing result. Pure.
pub fn plot_color<'a>(plot_id: &str, indicators: &'a [IndicatorRecord]) -> Option<&'a str> {
    plot_fill_color(plot_id, indicators).or_else(|| plot_class_color(plot_id, indicators))
}

/// Popup properties of one plot: name, area, perimeter and its latest
/// indicators (FR-9.8.2, FR-9.8.3), plus `fill` when the plot has a colour
/// ([`plot_color`], FR-9.8.7); without one the layer's default style applies.
/// Pure.
pub fn plot_properties(
    plot: &PlotRecord,
    indicators: &[IndicatorRecord],
) -> serde_json::Map<String, Value> {
    let base = [
        ("plot_id".to_string(), json!(plot.id)),
        ("plot_name".to_string(), json!(plot.name)),
        ("area_m2".to_string(), json!(plot.area_m2)),
        ("area_ha".to_string(), json!(plot.area_ha)),
        ("perimeter_m".to_string(), json!(plot.perimeter_m)),
    ];
    let measured = indicators
        .iter()
        .filter(|row| row.plot_id == plot.id)
        .filter_map(|row| {
            indicator_value(row).map(|value| {
                (
                    indicator_property_key(&row.plugin_id, &row.indicator),
                    value,
                )
            })
        });
    let styled = plot_color(&plot.id, indicators).map(|color| ("fill".to_string(), json!(color)));
    base.into_iter().chain(measured).chain(styled).collect()
}

fn field(key: &str, label: &str, unit: Option<&str>, kind: &str) -> FieldDef {
    FieldDef {
        key: key.to_string(),
        label: label.to_string(),
        unit: unit.map(str::to_string),
        visible: true,
        custom: false,
        kind: Some(kind.to_string()),
    }
}

/// Popup field definitions: the plot fields, then one field per
/// (plugin, indicator) pair, sorted for a stable popup order. Pure.
pub fn plot_layer_fields(indicators: &[IndicatorRecord]) -> Vec<FieldDef> {
    let base = [
        field("plot_name", "Plot", None, "text"),
        field("area_ha", "Area", Some("ha"), "number"),
        field("perimeter_m", "Perimeter", Some("m"), "number"),
    ];
    let indicator_fields: BTreeMap<(String, String), FieldDef> = indicators
        .iter()
        .map(|row| {
            let label = format!("{} ({})", row.indicator.replace('_', " "), row.plugin_id);
            let kind = row.value.map(|_| "number").unwrap_or("text");
            (
                (row.plugin_id.clone(), row.indicator.clone()),
                field(
                    &indicator_property_key(&row.plugin_id, &row.indicator),
                    &label,
                    row.unit.as_deref(),
                    kind,
                ),
            )
        })
        .collect();
    base.into_iter()
        .chain(indicator_fields.into_values())
        .collect()
}

/// Layer id for a project's plot layer. Pure.
pub fn plot_layer_id(project_id: Option<&str>) -> String {
    project_id
        .map(|id| format!("plots_{}", id.replace('-', "")))
        .unwrap_or_else(|| "plots_all".to_string())
}

/// Display name of a project's plot layer: `Plots — <project>` so layers of
/// different projects can be told apart in Map Explorer, or `Plots` when the
/// project is unknown or unnamed. Pure.
pub fn plot_layer_name(project_name: Option<&str>) -> String {
    match project_name.map(str::trim) {
        Some(name) if !name.is_empty() => format!("Plots — {name}"),
        _ => "Plots".to_string(),
    }
}

/// What to do with a project's plot layer after plots or indicators changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerSync {
    /// Write the layer again from the current plots and indicators.
    Publish,
    /// Drop the layer: it exists but the project has no plots left.
    Remove,
    /// Leave Map Explorer as it is.
    Skip,
}

/// Decides how to keep the plot layer in step with the plot table. An
/// existing layer always follows the plots (republished, or removed once no
/// plot is left); a missing layer is only created when `create_if_missing`
/// (after an analysis or the "On map" button), never by a rename or delete.
/// Pure.
pub fn plot_layer_sync(
    plot_count: usize,
    layer_exists: bool,
    create_if_missing: bool,
) -> LayerSync {
    match (plot_count, layer_exists, create_if_missing) {
        (0, true, _) => LayerSync::Remove,
        (0, false, _) => LayerSync::Skip,
        (_, true, _) | (_, false, true) => LayerSync::Publish,
        (_, false, false) => LayerSync::Skip,
    }
}

/// Builds the Map Explorer layer for a set of plots. Plots whose geometry
/// cannot be read as a spatial geometry are left out. Pure (the timestamp is
/// passed in).
pub fn plot_layer_payload(
    project_id: Option<&str>,
    layer_name: Option<String>,
    plots: &[PlotRecord],
    indicators: &[IndicatorRecord],
    updated_at: String,
) -> LayerPayload {
    let features: Vec<SpatialResult> = plots
        .iter()
        .filter_map(|plot| {
            let geometry: SpatialGeometry = serde_json::from_value(plot.geometry.clone()).ok()?;
            Some(SpatialResult {
                source: plot.id.clone(),
                geometry,
                properties: SpatialProperties::Generic(plot_properties(plot, indicators)),
                image_url: None,
                edited_fields: None,
                extra: serde_json::Map::new(),
            })
        })
        .collect();
    let plot_ids: Vec<&str> = plots.iter().map(|plot| plot.id.as_str()).collect();
    let own_indicators: Vec<IndicatorRecord> = indicators
        .iter()
        .filter(|row| plot_ids.contains(&row.plot_id.as_str()))
        .cloned()
        .collect();

    LayerPayload {
        layer_id: plot_layer_id(project_id),
        project_id: project_id.map(str::to_string),
        session_id: None,
        layer_name: layer_name.unwrap_or_else(|| "Plots".to_string()),
        display_preference: LayerDisplayMode::Polygon {
            color: DEFAULT_PLOT_COLOR.to_string(),
            opacity: DEFAULT_PLOT_OPACITY,
            image_url: None,
            fields: Some(plot_layer_fields(&own_indicators)),
        },
        spatial_results: features,
        updated_at: Some(updated_at),
        concurrency_token: None,
        extra: serde_json::Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plot(id: &str) -> PlotRecord {
        PlotRecord {
            id: id.to_string(),
            project_id: Some("p1".into()),
            session_id: None,
            name: format!("Plot {id}"),
            geometry: json!({
                "type": "Polygon",
                "coordinates": [[[0.0, 0.0], [0.001, 0.0], [0.001, 0.001], [0.0, 0.0]]]
            }),
            source_aoi_id: None,
            area_m2: 5000.0,
            area_ha: 0.5,
            perimeter_m: 340.0,
            created_at: "2026-11-25T00:00:00.000Z".into(),
            updated_at: "2026-11-25T00:00:00.000Z".into(),
        }
    }

    fn indicator(plot_id: &str, plugin_id: &str, name: &str, value: f64) -> IndicatorRecord {
        IndicatorRecord {
            plot_id: plot_id.to_string(),
            plugin_id: plugin_id.to_string(),
            execution_id: None,
            indicator: name.to_string(),
            unit: Some("%".into()),
            value: Some(value),
            text_value: None,
            created_at: "2026-11-25T00:00:00.000Z".into(),
        }
    }

    #[test]
    fn properties_carry_plot_metrics_and_own_indicators() {
        let rows = [
            indicator("a", "veg-cov", "coverage_percentage", 40.0),
            indicator("b", "veg-cov", "coverage_percentage", 70.0),
        ];
        let props = plot_properties(&plot("a"), &rows);
        assert_eq!(props["plot_name"], "Plot a");
        assert_eq!(props["area_ha"], 0.5);
        assert_eq!(props["ind_veg_cov_coverage_percentage"], 40.0);
    }

    #[test]
    fn same_indicator_from_two_plugins_gets_two_fields() {
        let rows = [
            indicator("a", "plugin-x", "coverage_percentage", 40.0),
            indicator("a", "plugin-y", "coverage_percentage", 55.0),
            indicator("b", "plugin-x", "coverage_percentage", 70.0),
        ];
        let fields = plot_layer_fields(&rows);
        let keys: Vec<&str> = fields.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "plot_name",
                "area_ha",
                "perimeter_m",
                "ind_plugin_x_coverage_percentage",
                "ind_plugin_y_coverage_percentage"
            ]
        );
        let props = plot_properties(&plot("a"), &rows);
        assert_eq!(props["ind_plugin_x_coverage_percentage"], 40.0);
        assert_eq!(props["ind_plugin_y_coverage_percentage"], 55.0);
    }

    const MODULE_5: &str = "vegetation-coverage-analytics";

    fn text(plot_id: &str, plugin_id: &str, name: &str, text: &str) -> IndicatorRecord {
        IndicatorRecord {
            unit: None,
            value: None,
            text_value: Some(text.to_string()),
            ..indicator(plot_id, plugin_id, name, 0.0)
        }
    }

    fn saved_at(row: IndicatorRecord, created_at: &str) -> IndicatorRecord {
        IndicatorRecord {
            created_at: created_at.to_string(),
            ..row
        }
    }

    #[test]
    fn hex_colours_are_validated() {
        ["#abc", "#abcd", "#10b981", "#10B981cc"]
            .iter()
            .for_each(|color| assert!(is_hex_color(color), "{color}"));
        ["10b981", "#10b98", "#xyzxyz", "green", "", "#"]
            .iter()
            .for_each(|color| assert!(!is_hex_color(color), "{color}"));
    }

    #[test]
    fn fill_color_comes_first() {
        let rows = [
            indicator("a", MODULE_5, "coverage_percentage", 70.0),
            text("a", MODULE_5, CLASSIFICATION_KEY, "low"),
            text("a", MODULE_5, FILL_COLOR_KEY, " #10b981 "),
            text("b", "plugin-x", FILL_COLOR_KEY, "#123456"),
        ];
        let props = plot_properties(&plot("a"), &rows);
        // The plugin's colour wins over the class fallback.
        assert_eq!(props["fill"], "#10b981");
        // Module 9 adds no style of its own: opacity and stroke come from the
        // layer default in Map Explorer.
        assert!(!props.contains_key("fill_opacity"));
        assert!(!props.contains_key("stroke"));
        // Any plugin's colour is used, not only Module 5's.
        assert_eq!(plot_color("b", &rows), Some("#123456"));
    }

    #[test]
    fn module_5_class_colours_the_plot_until_it_emits_fill_color() {
        [
            ("low", "#ef4444"),
            ("medium", "#f59e0b"),
            ("high", "#10b981"),
        ]
        .iter()
        .for_each(|(class, color)| {
            let rows = [
                indicator("a", MODULE_5, "coverage_percentage", 50.0),
                text("a", MODULE_5, CLASSIFICATION_KEY, class),
            ];
            assert_eq!(plot_properties(&plot("a"), &rows)["fill"], *color);
        });
        // An invalid `fill_color` falls through to the class.
        let rows = [
            text("a", MODULE_5, FILL_COLOR_KEY, "green"),
            text("a", MODULE_5, CLASSIFICATION_KEY, "high"),
        ];
        assert_eq!(plot_color("a", &rows), Some("#10b981"));
    }

    #[test]
    fn plot_without_a_colour_keeps_the_neutral_default_style() {
        // Not analysed, another plugin (Modules 4, 6, 7, 8: no colour and no
        // Module 5 class), another plugin's `classification`, an unknown
        // class, or an invalid colour: no `fill`, so the default applies.
        let unstyled = [
            Vec::new(),
            vec![indicator(
                "a",
                "rgb-vegetation-detection",
                "green_coverage",
                40.0,
            )],
            vec![text("a", "plugin-x", CLASSIFICATION_KEY, "high")],
            vec![text("a", MODULE_5, CLASSIFICATION_KEY, "dense")],
            vec![text("a", MODULE_5, FILL_COLOR_KEY, "green")],
        ];
        unstyled.iter().for_each(|rows| {
            assert_eq!(plot_color("a", rows), None);
            assert!(!plot_properties(&plot("a"), rows).contains_key("fill"));
        });
        let payload = plot_layer_payload(None, None, &[plot("a")], &[], "now".into());
        match payload.display_preference {
            LayerDisplayMode::Polygon { color, opacity, .. } => {
                assert_eq!(color, DEFAULT_PLOT_COLOR);
                assert_eq!(opacity, 0.25);
            }
            other => panic!("unexpected display mode {other:?}"),
        }
    }

    #[test]
    fn colour_or_class_left_over_from_an_older_run_is_ignored() {
        // A direct Module 5 run stored a colour and a class; the plot was then
        // measured again on an existing result, which rewrote the coverage
        // but stores neither. Both no longer match the coverage.
        let direct = "2026-12-01T00:00:00.000Z";
        let existing = "2026-12-02T00:00:00.000Z";
        let rows = [
            saved_at(text("a", MODULE_5, FILL_COLOR_KEY, "#10b981"), direct),
            saved_at(text("a", MODULE_5, CLASSIFICATION_KEY, "high"), direct),
            saved_at(
                indicator("a", MODULE_5, "coverage_percentage", 12.0),
                existing,
            ),
        ];
        assert_eq!(plot_color("a", &rows), None);
        assert!(!plot_properties(&plot("a"), &rows).contains_key("fill"));
        // A later run of another plugin does not hide Module 5's latest run.
        let other_plugin = [
            saved_at(text("a", MODULE_5, CLASSIFICATION_KEY, "high"), direct),
            saved_at(
                indicator("a", "plugin-x", "coverage_percentage", 12.0),
                existing,
            ),
        ];
        assert_eq!(plot_color("a", &other_plugin), Some("#10b981"));
    }

    #[test]
    fn import_outcome_reports_why_nothing_was_stored() {
        assert!(import_outcome(Vec::new(), Vec::new())
            .unwrap_err()
            .contains("no plots"));
        assert!(import_outcome(Vec::new(), vec!["bad".into()])
            .unwrap_err()
            .contains("bad"));
        let outcome = import_outcome(vec![plot("a")], vec!["bad".into()]).unwrap();
        assert_eq!(outcome.plots.len(), 1);
        assert_eq!(outcome.skipped, ["bad"]);
    }

    #[test]
    fn layer_id_depends_on_project() {
        assert_eq!(plot_layer_id(Some("ab-cd")), "plots_abcd");
        assert_eq!(plot_layer_id(None), "plots_all");
    }

    #[test]
    fn layer_name_names_the_project() {
        assert_eq!(plot_layer_name(Some("Balikpapan")), "Plots — Balikpapan");
        assert_eq!(plot_layer_name(Some("  Kebun A ")), "Plots — Kebun A");
        assert_eq!(plot_layer_name(Some("   ")), "Plots");
        assert_eq!(plot_layer_name(None), "Plots");
    }

    #[test]
    fn layer_sync_follows_plots_and_only_creates_on_request() {
        // Existing layer: always kept in step with the plots.
        assert_eq!(plot_layer_sync(3, true, false), LayerSync::Publish);
        assert_eq!(plot_layer_sync(3, true, true), LayerSync::Publish);
        assert_eq!(plot_layer_sync(0, true, false), LayerSync::Remove);
        assert_eq!(plot_layer_sync(0, true, true), LayerSync::Remove);
        // Missing layer: created only on request, never for zero plots.
        assert_eq!(plot_layer_sync(3, false, true), LayerSync::Publish);
        assert_eq!(plot_layer_sync(3, false, false), LayerSync::Skip);
        assert_eq!(plot_layer_sync(0, false, true), LayerSync::Skip);
        assert_eq!(plot_layer_sync(0, false, false), LayerSync::Skip);
    }
}
