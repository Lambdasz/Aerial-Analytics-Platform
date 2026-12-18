//! Diesel ORM row structs for Module 9 and their conversion to the domain
//! records ([`PlotRecord`], [`IndicatorRecord`], [`ImagePluginResult`]).
//!
//! Replaces the manual column-index mapping (`row.get(0)`, ...) of the old
//! rusqlite readers. All conversions here are pure.

use diesel::prelude::*;
use serde_json::{json, Map, Value};

use super::indicators::{IndicatorInput, IndicatorRecord};
use super::orm_schema::{ortho_image, plot, plot_indicator, plugin_image_result};
use super::plots::{PlotError, PlotRecord};
use crate::plugin_manager::result_store::ImagePluginResult;

/// One row of the `plot` table.
#[derive(Debug, Clone, Queryable, Selectable, Insertable)]
#[diesel(table_name = plot)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct PlotRow {
    /// Plot id.
    pub id: String,
    /// Owning project id.
    pub project_id: Option<String>,
    /// Owning flight session id.
    pub session_id: Option<String>,
    /// Plot name.
    pub name: String,
    /// Plot outline as GeoJSON.
    pub geometry: String,
    /// Id of the area of interest the plot was created from.
    pub source_aoi_id: Option<String>,
    /// Area in square metres.
    pub area_m2: f64,
    /// Geodesic perimeter in metres.
    pub perimeter_m: f64,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
    /// Last update time (RFC 3339 text).
    pub updated_at: String,
}

impl PlotRow {
    /// Row to store for a plot record (geometry as GeoJSON text). Pure.
    pub fn from_record(record: &PlotRecord) -> Result<Self, PlotError> {
        Ok(PlotRow {
            id: record.id.clone(),
            project_id: record.project_id.clone(),
            session_id: record.session_id.clone(),
            name: record.name.clone(),
            geometry: serde_json::to_string(&record.geometry)
                .map_err(|error| PlotError(error.to_string()))?,
            source_aoi_id: record.source_aoi_id.clone(),
            area_m2: record.area_m2,
            perimeter_m: record.perimeter_m,
            created_at: record.created_at.clone(),
            updated_at: record.updated_at.clone(),
        })
    }

    /// Domain record: geometry parsed back (an empty polygon when the stored
    /// text is unreadable) and the area in hectares derived. Pure.
    pub fn into_record(self) -> PlotRecord {
        let geometry: Value = serde_json::from_str(&self.geometry)
            .unwrap_or_else(|_| json!({"type": "Polygon", "coordinates": []}));
        PlotRecord {
            id: self.id,
            project_id: self.project_id,
            session_id: self.session_id,
            name: self.name,
            geometry,
            source_aoi_id: self.source_aoi_id,
            area_m2: self.area_m2,
            area_ha: self.area_m2 / 10_000.0,
            perimeter_m: self.perimeter_m,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// The columns of a `plot_indicator` row that make up an [`IndicatorRecord`].
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = plot_indicator)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct IndicatorRow {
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
    /// Numeric value, if any.
    pub value: Option<f64>,
    /// Text value, for non-numeric indicators.
    pub text_value: Option<String>,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
}

impl IndicatorRow {
    /// Domain record of a stored indicator. Pure.
    pub fn into_record(self) -> IndicatorRecord {
        IndicatorRecord {
            plot_id: self.plot_id,
            plugin_id: self.plugin_id,
            execution_id: self.execution_id,
            indicator: self.indicator,
            unit: self.unit,
            value: self.value,
            text_value: self.text_value,
            created_at: self.created_at,
        }
    }
}

/// A `plot_indicator` row to insert (or to refresh on conflict).
#[derive(Debug, Clone, Insertable)]
#[diesel(table_name = plot_indicator)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct NewIndicatorRow {
    /// Row id.
    pub id: String,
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
    /// Numeric value, if any.
    pub value: Option<f64>,
    /// Text value, for non-numeric indicators.
    pub text_value: Option<String>,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
}

/// Stored `(value, text_value)` of an indicator: numbers in `value`, text in
/// `text_value`, booleans in both (`1`/`0` and `"true"`/`"false"`), other
/// values in neither. Pure.
pub fn indicator_columns(value: &Value) -> (Option<f64>, Option<String>) {
    match value {
        Value::Number(number) => (number.as_f64(), None),
        Value::String(text) => (None, Some(text.clone())),
        Value::Bool(flag) => (Some(f64::from(u8::from(*flag))), Some(flag.to_string())),
        _ => (None, None),
    }
}

impl NewIndicatorRow {
    /// Row for one indicator of one plugin run on one plot. Pure apart from
    /// the id, which the caller passes in.
    pub fn new(
        id: String,
        plot_id: &str,
        plugin_id: &str,
        execution_id: Option<&str>,
        input: &IndicatorInput,
        created_at: &str,
    ) -> Self {
        let (value, text_value) = indicator_columns(&input.value);
        NewIndicatorRow {
            id,
            plot_id: plot_id.to_string(),
            plugin_id: plugin_id.to_string(),
            execution_id: execution_id.map(str::to_string),
            indicator: input.key.clone(),
            unit: input.unit.clone(),
            value,
            text_value,
            created_at: created_at.to_string(),
        }
    }
}

/// One row of Module 2's `plugin_image_result` table (read-only here).
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = plugin_image_result)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct PluginResultRow {
    /// Result id.
    pub id: String,
    /// Id of the analysed image.
    pub image_id: String,
    /// Owning flight session id.
    pub session_id: Option<String>,
    /// Id of the plugin that produced the value.
    pub plugin_id: String,
    /// Id of the plugin run that produced the value.
    pub execution_id: Option<String>,
    /// Metrics, as JSON.
    pub metrics: String,
    /// Output files, as JSON.
    pub artifacts: String,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
}

/// JSON text parsed back; unreadable text reads as an empty object, as
/// `result_store` does. Pure.
fn json_object(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| Value::Object(Map::new()))
}

impl PluginResultRow {
    /// Domain record with `metrics` and `artifacts` parsed. Pure.
    pub fn into_result(self) -> ImagePluginResult {
        ImagePluginResult {
            metrics: json_object(&self.metrics),
            artifacts: json_object(&self.artifacts),
            id: self.id,
            image_id: self.image_id,
            session_id: self.session_id,
            plugin_id: self.plugin_id,
            execution_id: self.execution_id,
            created_at: self.created_at,
        }
    }
}

/// The columns of Module 3's `ortho_image` that place an orthomosaic.
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = ortho_image)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct OrthoSourceRow {
    /// File name.
    pub filename: String,
    /// Owning project id.
    pub project_id: Option<String>,
    /// Western bound in degrees longitude.
    pub bounds_west: Option<f64>,
    /// Southern bound in degrees latitude.
    pub bounds_south: Option<f64>,
    /// Eastern bound in degrees longitude.
    pub bounds_east: Option<f64>,
    /// Northern bound in degrees latitude.
    pub bounds_north: Option<f64>,
}

impl OrthoSourceRow {
    /// `[west, south, east, north]` when all four are stored and valid. Pure.
    pub fn bounds(&self) -> Option<[f64; 4]> {
        match (
            self.bounds_west,
            self.bounds_south,
            self.bounds_east,
            self.bounds_north,
        ) {
            (Some(west), Some(south), Some(east), Some(north))
                if aap_geo::bounds_valid([west, south, east, north]) =>
            {
                Some([west, south, east, north])
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_result_row_parses_json_and_tolerates_broken_text() {
        let row = PluginResultRow {
            id: "r1".into(),
            image_id: "img".into(),
            session_id: None,
            plugin_id: "veg".into(),
            execution_id: Some("exec".into()),
            metrics: r#"{"coverage_percentage": 50.0}"#.into(),
            artifacts: "not json".into(),
            created_at: "2026-12-01T00:00:00Z".into(),
        };
        let result = row.into_result();
        assert_eq!(result.metrics["coverage_percentage"], json!(50.0));
        assert_eq!(result.artifacts, json!({}));
        assert_eq!(result.execution_id.as_deref(), Some("exec"));
    }

    #[test]
    fn ortho_bounds_need_all_four_valid_sides() {
        let row = OrthoSourceRow {
            filename: "field.tif".into(),
            project_id: None,
            bounds_west: Some(100.0),
            bounds_south: Some(0.0),
            bounds_east: Some(100.01),
            bounds_north: Some(0.01),
        };
        assert_eq!(row.bounds(), Some([100.0, 0.0, 100.01, 0.01]));
        let missing = OrthoSourceRow {
            bounds_north: None,
            ..row.clone()
        };
        assert_eq!(missing.bounds(), None);
        let inverted = OrthoSourceRow {
            bounds_west: Some(100.02),
            ..row
        };
        assert_eq!(inverted.bounds(), None);
    }

    #[test]
    fn plot_row_round_trips_and_derives_hectares() {
        let record = PlotRecord {
            id: "a".into(),
            project_id: Some("p1".into()),
            session_id: None,
            name: "Plot A".into(),
            geometry: json!({"type": "Polygon", "coordinates": [[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0]]]}),
            source_aoi_id: Some("aoi-1".into()),
            area_m2: 25_000.0,
            area_ha: 2.5,
            perimeter_m: 640.0,
            created_at: "2026-12-01T00:00:00.000Z".into(),
            updated_at: "2026-12-02T00:00:00.000Z".into(),
        };
        let row = PlotRow::from_record(&record).unwrap();
        assert_eq!(row.into_record(), record);
        let broken = PlotRow {
            geometry: "not json".into(),
            ..PlotRow::from_record(&record).unwrap()
        };
        assert_eq!(broken.into_record().geometry["coordinates"], json!([]));
    }

    #[test]
    fn indicator_values_map_to_their_columns() {
        assert_eq!(indicator_columns(&json!(43.1)), (Some(43.1), None));
        assert_eq!(
            indicator_columns(&json!("medium")),
            (None, Some("medium".into()))
        );
        assert_eq!(
            indicator_columns(&json!(true)),
            (Some(1.0), Some("true".into()))
        );
        assert_eq!(indicator_columns(&json!(null)), (None, None));
    }
}
