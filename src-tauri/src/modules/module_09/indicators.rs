//! Per-plot indicator storage (Module 9).
//!
//! Every plugin run executed for a plot stores its numeric (and text) metrics
//! here, keyed by `(plot_id, plugin_id, indicator)`. Keeping the latest value
//! per key makes ranking and comparison a plain query, and re-running a plugin
//! after changing thresholds updates the row instead of duplicating it.
//!
//! # Purity
//!
//! `normalise_indicators` is pure; the read/write helpers are impure and take
//! an open SQLite connection. Follows the functional style rules NFR-9.1.6–9.1.7
//! (`src/modules/module-09/REQUIREMENTS.md`).
//!
//! # Storage
//!
//! Queries use Diesel's query builder ([`super::orm_schema`],
//! [`super::orm_struct`]) through [`super::db_io::with_orm`]; the additive
//! startup DDL ([`migrate_indicator_schema`]) stays plain SQL.

use chrono::{SecondsFormat, Utc};
use diesel::prelude::*;
use diesel::upsert::excluded;
use diesel::Connection as _;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::db_io::with_orm;
use super::orm_schema::{plot, plot_indicator};
use super::orm_struct::{IndicatorRow, NewIndicatorRow};
use super::plots::PlotError;

/// DDL for the indicator table. Additive migration.
const INDICATOR_TABLE_DDL: &str = "CREATE TABLE IF NOT EXISTS plot_indicator (
    id           TEXT PRIMARY KEY,
    plot_id      TEXT NOT NULL,
    plugin_id    TEXT NOT NULL,
    execution_id TEXT,
    indicator    TEXT NOT NULL,
    unit         TEXT,
    value        REAL,
    text_value   TEXT,
    created_at   TEXT NOT NULL,
    UNIQUE(plot_id, plugin_id, indicator)
)";

/// One indicator value to store.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IndicatorInput {
    /// Indicator name.
    pub key: String,
    /// Unit, if known.
    #[serde(default)]
    pub unit: Option<String>,
    /// Raw value.
    pub value: Value,
}

/// A stored indicator row (latest value per plot/plugin/key).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IndicatorRecord {
    /// Id of the plot.
    pub plot_id: String,
    /// Id of the plugin that produced the value.
    pub plugin_id: String,
    /// Id of the plugin run that produced the value.
    pub execution_id: Option<String>,
    /// Indicator name.
    pub indicator: String,
    /// Unit, if known.
    pub unit: Option<String>,
    /// Numeric value, if the raw value is a number.
    pub value: Option<f64>,
    /// Text value, for non-numeric indicators.
    pub text_value: Option<String>,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
}

impl IndicatorRecord {
    /// Display value: the number when present, otherwise the text. Pure.
    pub fn display(&self) -> String {
        match (self.value, &self.text_value) {
            (Some(value), _) => match self.unit.as_deref().unwrap_or("") {
                "" => format!("{value:.4}"),
                unit => format!("{value:.4} {unit}"),
            },
            (None, Some(text)) => text.clone(),
            _ => String::new(),
        }
    }
}

/// Creates the indicator table when missing. Additive migration.
pub fn migrate_indicator_schema(conn: &Connection) -> Result<(), PlotError> {
    conn.execute(INDICATOR_TABLE_DDL, [])?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_plot_indicator_plot ON plot_indicator(plot_id)",
        [],
    )?;
    Ok(())
}

/// Flattens a plugin `metrics` object into indicator inputs, keeping numbers
/// and strings and dropping nulls/objects/arrays (they have no ranking value).
/// Unknown units stay `None`. Pure.
pub fn normalise_indicators(metrics: &Value) -> Vec<IndicatorInput> {
    metrics
        .as_object()
        .into_iter()
        .flat_map(|map| map.iter())
        .filter_map(|(key, value)| indicator_input(key, value))
        .collect()
}

/// Indicator input for one metric, or `None` when the metric has no
/// indicator value (see [`indicator_unit_and_value`]). Pure.
fn indicator_input(key: &str, value: &Value) -> Option<IndicatorInput> {
    let (unit, value) = indicator_unit_and_value(key, value)?;
    Some(IndicatorInput {
        key: key.to_string(),
        unit,
        value,
    })
}

/// Unit and stored value of one metric: a number as `f64` with the key's
/// known unit, text and booleans unchanged without a unit, and `None` for
/// nulls, objects and arrays. Pure.
fn indicator_unit_and_value(key: &str, value: &Value) -> Option<(Option<String>, Value)> {
    match value {
        Value::Number(number) => Some((number_unit(key), Value::from(number.as_f64()?))),
        Value::String(_) | Value::Bool(_) => Some((None, value.clone())),
        _ => None,
    }
}

/// Known unit of a numeric metric, owned. Pure.
fn number_unit(key: &str) -> Option<String> {
    default_unit(key).map(str::to_string)
}

/// Known units for metrics the vegetation plugins emit. Pure.
pub fn default_unit(key: &str) -> Option<&'static str> {
    match key {
        "coverage_percentage"
        | "vigorous_pct"
        | "moderate_stress_pct"
        | "severe_stress_pct"
        | "yellowing_pct"
        | "browning_pct"
        | "vegetation_coverage_pct"
        | "canopy_pct"
        | "dominant_pct" => Some("%"),
        "vegetation_area_sqm" | "total_area_sqm" => Some("m²"),
        "area_m2" => Some("m²"),
        "perimeter_m" => Some("m"),
        "gsd_m" => Some("m/px"),
        "mean_hue_deg" => Some("°"),
        "total_pixels" | "vegetation_pixels" | "canopy_pixels" | "green_coverage" => Some("px"),
        "tree_count" | "grid_cells" | "plots_analyzed" => Some("items"),
        _ => None,
    }
}

/// Stores (or refreshes) the indicators of one plugin run for one plot, in
/// one transaction: a row per `(plot_id, plugin_id, indicator)` is inserted,
/// or updated in place when it exists. Every row of the run gets the same
/// `created_at`. Impure.
pub fn save_indicators(
    conn: &Connection,
    plot_id: &str,
    plugin_id: &str,
    execution_id: Option<&str>,
    indicators: &[IndicatorInput],
) -> Result<usize, PlotError> {
    let created_at = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let rows: Vec<NewIndicatorRow> = indicators
        .iter()
        .map(|input| {
            NewIndicatorRow::new(
                Uuid::new_v4().to_string(),
                plot_id,
                plugin_id,
                execution_id,
                input,
                &created_at,
            )
        })
        .collect();
    with_orm(conn, |db| {
        db.transaction(|tx| {
            rows.iter().try_for_each(|row| {
                diesel::insert_into(plot_indicator::table)
                    .values(row)
                    .on_conflict((
                        plot_indicator::plot_id,
                        plot_indicator::plugin_id,
                        plot_indicator::indicator,
                    ))
                    .do_update()
                    .set((
                        plot_indicator::execution_id.eq(excluded(plot_indicator::execution_id)),
                        plot_indicator::unit.eq(excluded(plot_indicator::unit)),
                        plot_indicator::value.eq(excluded(plot_indicator::value)),
                        plot_indicator::text_value.eq(excluded(plot_indicator::text_value)),
                        plot_indicator::created_at.eq(excluded(plot_indicator::created_at)),
                    ))
                    .execute(tx)
                    .map(|_| ())
            })
        })?;
        Ok(rows.len())
    })
}

/// Lists indicators, optionally narrowed to one plot or one project. Only
/// indicators of existing plots are listed. Impure.
pub fn list_indicators(
    conn: &Connection,
    plot_id: Option<&str>,
    project_id: Option<&str>,
) -> Result<Vec<IndicatorRecord>, PlotError> {
    let all = plot_indicator::table
        .inner_join(plot::table)
        .select(IndicatorRow::as_select())
        .into_boxed();
    let query = match (plot_id, project_id) {
        (Some(id), _) => all
            .filter(plot_indicator::plot_id.eq(id))
            .order(plot_indicator::indicator),
        (None, Some(id)) => all
            .filter(plot::project_id.eq(id))
            .order((plot_indicator::plot_id, plot_indicator::indicator)),
        (None, None) => all.order((plot_indicator::plot_id, plot_indicator::indicator)),
    };
    with_orm(conn, |db| {
        Ok(query
            .load(db)?
            .into_iter()
            .map(IndicatorRow::into_record)
            .collect())
    })
}

/// Latest value of one indicator for one plot. Impure.
pub fn latest_indicator(
    conn: &Connection,
    plot_id: &str,
    indicator: &str,
) -> Result<Option<IndicatorRecord>, PlotError> {
    with_orm(conn, |db| {
        Ok(plot_indicator::table
            .filter(plot_indicator::plot_id.eq(plot_id))
            .filter(plot_indicator::indicator.eq(indicator))
            .select(IndicatorRow::as_select())
            .first(db)
            .optional()?
            .map(IndicatorRow::into_record))
    })
}

/// Deletes every indicator of a plot (called when the plot is removed). Impure.
pub fn delete_plot_indicators(conn: &Connection, plot_id: &str) -> Result<usize, PlotError> {
    with_orm(conn, |db| {
        Ok(
            diesel::delete(plot_indicator::table.filter(plot_indicator::plot_id.eq(plot_id)))
                .execute(db)?,
        )
    })
}

/// Empty-safe map helper used by tests.
#[cfg(test)]
fn metrics_from(pairs: &[(&str, Value)]) -> Value {
    Value::Object(
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), value.clone()))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A temporary database file with one plot (the Diesel connection needs
    /// a file; see `db_io`).
    fn memory_db() -> crate::modules::module_09::db_io::TestDb {
        let conn = crate::modules::module_09::db_io::test_db();
        crate::modules::module_09::plots::migrate_plot_schema(&conn).unwrap();
        migrate_indicator_schema(&conn).unwrap();
        let polygon = crate::modules::module_09::plots::polygon_from_geometry(&json!({
            "type": "Polygon",
            "coordinates": [[[0.0, 0.0], [0.002, 0.0], [0.002, 0.002], [0.0, 0.002]]]
        }))
        .unwrap();
        crate::modules::module_09::plots::insert_plot(
            &conn,
            Some("project-1".into()),
            None,
            "Plot A",
            &polygon,
            None,
        )
        .unwrap();
        conn
    }

    #[test]
    fn normalisation_keeps_scalars_and_drops_nulls() {
        let metrics = metrics_from(&[
            ("coverage_percentage", json!(43.1)),
            ("classification", json!("medium")),
            ("dominant_condition", json!("vigorous")),
            ("nothing", json!(null)),
            ("nested", json!({"a": 1})),
            ("flags", json!([1, 2])),
        ]);
        let inputs = normalise_indicators(&metrics);
        let keys: Vec<&str> = inputs.iter().map(|i| i.key.as_str()).collect();
        assert_eq!(keys.len(), 3);
        assert!(keys.contains(&"coverage_percentage"));
        let coverage = inputs
            .iter()
            .find(|input| input.key == "coverage_percentage")
            .unwrap();
        assert_eq!(coverage.unit.as_deref(), Some("%"));
    }

    #[test]
    fn save_upserts_latest_value_per_key() {
        let conn = memory_db();
        let plot_id: String = conn
            .query_row("SELECT id FROM plot LIMIT 1", [], |row| row.get(0))
            .unwrap();

        save_indicators(
            &conn,
            &plot_id,
            "vegetation-coverage-analytics",
            Some("exec-1"),
            &[
                IndicatorInput {
                    key: "coverage_percentage".into(),
                    unit: Some("%".into()),
                    value: json!(40.0),
                },
                IndicatorInput {
                    key: "classification".into(),
                    unit: None,
                    value: json!("medium"),
                },
            ],
        )
        .unwrap();

        let first = latest_indicator(&conn, &plot_id, "coverage_percentage")
            .unwrap()
            .unwrap();
        assert_eq!(first.value, Some(40.0));
        assert_eq!(first.display(), "40.0000 %");

        // Re-running replaces instead of duplicating.
        save_indicators(
            &conn,
            &plot_id,
            "vegetation-coverage-analytics",
            Some("exec-2"),
            &[IndicatorInput {
                key: "coverage_percentage".into(),
                unit: Some("%".into()),
                value: json!(52.5),
            }],
        )
        .unwrap();
        let listed = list_indicators(&conn, Some(&plot_id), None).unwrap();
        assert_eq!(listed.len(), 2);
        let latest = latest_indicator(&conn, &plot_id, "coverage_percentage")
            .unwrap()
            .unwrap();
        assert_eq!(latest.value, Some(52.5));
        assert_eq!(latest.execution_id.as_deref(), Some("exec-2"));
    }

    #[test]
    fn project_filter_and_plot_deletion() {
        let conn = memory_db();
        let plot_id: String = conn
            .query_row("SELECT id FROM plot LIMIT 1", [], |row| row.get(0))
            .unwrap();
        save_indicators(
            &conn,
            &plot_id,
            "plugin-a",
            None,
            &[IndicatorInput {
                key: "vigorous_pct".into(),
                unit: Some("%".into()),
                value: json!(19.7),
            }],
        )
        .unwrap();

        assert_eq!(
            list_indicators(&conn, None, Some("project-1"))
                .unwrap()
                .len(),
            1
        );
        assert!(list_indicators(&conn, None, Some("other"))
            .unwrap()
            .is_empty());

        delete_plot_indicators(&conn, &plot_id).unwrap();
        assert!(list_indicators(&conn, Some(&plot_id), None)
            .unwrap()
            .is_empty());
    }
}
