//! Plot persistence and geodesic metrics (Module 9).
//!
//! A plot is a named polygon boundary inside a project (optionally tied to a
//! flight session) that analysis results are aggregated into. Area and
//! perimeter are computed once on write with the Module 3 geodesic helpers, so
//! ranking and comparison never recompute geometry.
//!
//! # Purity
//!
//! Validation and metric helpers are pure; the `load`/`insert`/`update`/
//! `delete` functions are impure and take an open SQLite connection.
//!
//! # Storage
//!
//! Queries use Diesel's query builder on the tables in
//! [`super::orm_schema`] and the row structs in [`super::orm_struct`], run
//! through [`super::db_io::with_orm`] on the database file of the rusqlite
//! connection the caller passes. The additive startup DDL
//! ([`migrate_plot_schema`]) stays plain SQL, as in Module 3.
//!
//! Follows the functional style rules NFR-9.1.6–9.1.7 in
//! `src/modules/module-09/REQUIREMENTS.md`: branching is `match` and
//! `Option`/`Result` combinators, collections are built with iterators.

use chrono::{DateTime, SecondsFormat, Utc};
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use super::db_io::with_orm;
use super::orm_schema::{plot, project};
use super::orm_struct::PlotRow;
use crate::modules::module_03::geometry::spherical_excess::{calculate_area, calculate_perimeter};
use crate::modules::module_03::types::aoi_type::Polygon;

/// DDL for the `plot` table. Additive: existing databases gain it on startup.
const PLOT_TABLE_DDL: &str = "CREATE TABLE IF NOT EXISTS plot (
    id            TEXT PRIMARY KEY,
    project_id    TEXT,
    session_id    TEXT,
    name          TEXT NOT NULL,
    geometry      TEXT NOT NULL,
    source_aoi_id TEXT,
    area_m2       REAL NOT NULL,
    perimeter_m   REAL NOT NULL,
    created_at    TEXT NOT NULL,
    updated_at    TEXT NOT NULL
)";

/// A stored plot boundary with its geodesic metrics.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlotRecord {
    /// Plot id.
    pub id: String,
    /// Owning project id.
    pub project_id: Option<String>,
    /// Owning flight session id.
    pub session_id: Option<String>,
    /// Plot name.
    pub name: String,
    /// GeoJSON `geometry` object of type `Polygon` (WGS 84, lon/lat order).
    pub geometry: Value,
    /// Map Explorer AOI this plot was created from, when it was not drawn here.
    pub source_aoi_id: Option<String>,
    /// Area in square metres.
    pub area_m2: f64,
    /// Area in hectares.
    pub area_ha: f64,
    /// Geodesic perimeter in metres.
    pub perimeter_m: f64,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
    /// Last update time (RFC 3339 text).
    pub updated_at: String,
}

/// Why a plot could not be stored.
#[derive(Debug)]
pub struct PlotError(pub String);

impl std::fmt::Display for PlotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PlotError {}

impl From<rusqlite::Error> for PlotError {
    fn from(error: rusqlite::Error) -> Self {
        PlotError(error.to_string())
    }
}

impl From<diesel::result::Error> for PlotError {
    fn from(error: diesel::result::Error) -> Self {
        PlotError(error.to_string())
    }
}

impl From<diesel::ConnectionError> for PlotError {
    fn from(error: diesel::ConnectionError) -> Self {
        PlotError(error.to_string())
    }
}

impl From<crate::modules::module_01::error::SessionError> for PlotError {
    fn from(error: crate::modules::module_01::error::SessionError) -> Self {
        PlotError(error.to_string())
    }
}

impl From<crate::plugin_manager::error::CommandError> for PlotError {
    fn from(error: crate::plugin_manager::error::CommandError) -> Self {
        PlotError(error.message)
    }
}

/// Creates the `plot` table when it is missing. Additive migration: never
/// rewrites existing tables.
pub fn migrate_plot_schema(conn: &Connection) -> Result<(), PlotError> {
    conn.execute(PLOT_TABLE_DDL, [])?;
    // Older databases predate `source_aoi_id`; add it without a rebuild.
    let has_source = conn
        .prepare("SELECT 1 FROM pragma_table_info('plot') WHERE name = 'source_aoi_id'")?
        .exists([])?;
    (!has_source)
        .then(|| conn.execute("ALTER TABLE plot ADD COLUMN source_aoi_id TEXT", []))
        .transpose()?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_plot_project ON plot(project_id)",
        [],
    )?;
    Ok(())
}

/// Reads one `[lon, lat]` position and checks the WGS 84 range. Pure.
fn position_from_value(position: &Value) -> Result<[f64; 2], PlotError> {
    let pair = position
        .as_array()
        .ok_or_else(|| PlotError("polygon position must be [lon, lat]".into()))?;
    match (
        pair.first().and_then(Value::as_f64),
        pair.get(1).and_then(Value::as_f64),
    ) {
        (Some(lon), Some(lat))
            if (-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat) =>
        {
            Ok([lon, lat])
        }
        (Some(lon), Some(lat)) => Err(PlotError(format!(
            "position [{lon}, {lat}] is outside WGS 84 bounds"
        ))),
        _ => Err(PlotError("polygon position must be two numbers".into())),
    }
}

/// Returns the ring closed (first position repeated at the end). Pure.
fn closed_ring(positions: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    match (positions.first().copied(), positions.last().copied()) {
        (Some(first), Some(last)) if first != last => positions
            .into_iter()
            .chain(std::iter::once(first))
            .collect(),
        _ => positions,
    }
}

/// Reads and validates one ring (at least 3 positions), closing it. Pure.
fn ring_from_value(index: usize, ring_value: &Value) -> Result<Vec<[f64; 2]>, PlotError> {
    let positions = ring_value
        .as_array()
        .ok_or_else(|| PlotError("polygon ring must be an array of positions".into()))?
        .iter()
        .map(position_from_value)
        .collect::<Result<Vec<_>, _>>()?;
    match positions.len() {
        count if count < 3 => Err(PlotError(format!(
            "ring {index} needs at least 3 positions"
        ))),
        _ => Ok(closed_ring(positions)),
    }
}

/// Extracts a WGS 84 polygon from a GeoJSON `geometry` value and validates it.
///
/// Accepts `{"type":"Polygon","coordinates":[[[lon,lat],…]]}` and (for
/// convenience) a bare coordinate array. Rings are closed automatically. Pure.
pub fn polygon_from_geometry(geometry: &Value) -> Result<Polygon, PlotError> {
    let kind = geometry.get("type").and_then(Value::as_str);
    let coordinates = match (kind, geometry.is_array()) {
        (Some("Polygon"), _) => geometry
            .get("coordinates")
            .ok_or_else(|| PlotError("Polygon geometry has no coordinates".into()))?,
        (_, true) => geometry,
        (kind, false) => {
            return Err(PlotError(format!(
                "plot geometry must be a Polygon, got {}",
                kind.unwrap_or("unknown")
            )))
        }
    };

    let rings = coordinates
        .as_array()
        .ok_or_else(|| PlotError("polygon coordinates must be an array of rings".into()))
        .and_then(|rings| match rings.is_empty() {
            true => Err(PlotError("polygon has no rings".into())),
            false => Ok(rings),
        })?;

    let polygon: Polygon = rings
        .iter()
        .enumerate()
        .map(|(index, ring)| ring_from_value(index, ring))
        .collect::<Result<_, _>>()?;

    let area = calculate_area(&polygon);
    match area.is_finite() && area > 0.0 {
        true => Ok(polygon),
        false => Err(PlotError(
            "polygon encloses no area (check ring winding and vertex order)".into(),
        )),
    }
}

/// Area in m² and perimeter in m for a validated polygon. Pure.
pub fn metrics(polygon: &Polygon) -> (f64, f64) {
    (calculate_area(polygon), calculate_perimeter(polygon))
}

/// Serialises a polygon back into a GeoJSON `geometry` value. Pure.
pub fn geometry_value(polygon: &Polygon) -> Value {
    json!({ "type": "Polygon", "coordinates": polygon })
}

fn validate_name(name: &str) -> Result<String, PlotError> {
    match name.trim() {
        "" => Err(PlotError("plot name must not be empty".into())),
        trimmed if trimmed.chars().count() > 100 => {
            Err(PlotError("plot name must be at most 100 characters".into()))
        }
        trimmed => Ok(trimmed.to_string()),
    }
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Inserts a new plot. Impure — writes a row.
pub fn insert_plot(
    conn: &Connection,
    project_id: Option<String>,
    session_id: Option<String>,
    name: &str,
    polygon: &Polygon,
    source_aoi_id: Option<String>,
) -> Result<PlotRecord, PlotError> {
    let name = validate_name(name)?;
    let (area_m2, perimeter_m) = metrics(polygon);
    let timestamp = now();
    let record = PlotRecord {
        id: Uuid::new_v4().to_string(),
        project_id,
        session_id,
        name,
        geometry: geometry_value(polygon),
        source_aoi_id: source_aoi_id.clone(),
        area_m2,
        area_ha: area_m2 / 10_000.0,
        perimeter_m,
        created_at: timestamp.clone(),
        updated_at: timestamp,
    };
    let row = PlotRow::from_record(&record)?;
    with_orm(conn, |db| {
        diesel::insert_into(plot::table).values(&row).execute(db)?;
        Ok(record)
    })
}

/// Lists plots, newest first, optionally filtered to one project. Impure.
pub fn list_plots(
    conn: &Connection,
    project_id: Option<&str>,
) -> Result<Vec<PlotRecord>, PlotError> {
    let all = plot::table
        .select(PlotRow::as_select())
        .order(plot::created_at.desc())
        .into_boxed();
    let query = match project_id {
        // Plots imported before a project was selected carry NULL; keep them
        // visible instead of hiding them behind the project filter.
        Some(id) => all.filter(plot::project_id.eq(id).or(plot::project_id.is_null())),
        None => all,
    };
    with_orm(conn, |db| {
        Ok(query
            .load(db)?
            .into_iter()
            .map(PlotRow::into_record)
            .collect())
    })
}

/// One plot by id on an open Diesel connection, for callers that read
/// several things inside one [`with_orm`] call. Impure.
pub(super) fn load_plot(
    db: &mut SqliteConnection,
    plot_id: &str,
) -> Result<Option<PlotRecord>, PlotError> {
    Ok(plot::table
        .find(plot_id)
        .select(PlotRow::as_select())
        .first(db)
        .optional()?
        .map(PlotRow::into_record))
}

/// Fetches one plot by id. Impure.
pub fn get_plot(conn: &Connection, plot_id: &str) -> Result<Option<PlotRecord>, PlotError> {
    with_orm(conn, |db| load_plot(db, plot_id))
}

/// Name of a Module 1 project, read-only; `None` without a project id or when
/// the project is unknown. Used to label the plot layer. Impure.
pub fn project_name(
    conn: &Connection,
    project_id: Option<&str>,
) -> Result<Option<String>, PlotError> {
    match project_id {
        None => Ok(None),
        Some(id) => with_orm(conn, |db| {
            Ok(project::table
                .find(id)
                .select(project::name)
                .first::<Option<String>>(db)
                .optional()?
                .flatten())
        }),
    }
}

/// Renames a plot. Impure.
pub fn rename_plot(conn: &Connection, plot_id: &str, name: &str) -> Result<PlotRecord, PlotError> {
    let name = validate_name(name)?;
    let updated = now();
    with_orm(conn, |db| {
        let changed = diesel::update(plot::table.find(plot_id))
            .set((plot::name.eq(&name), plot::updated_at.eq(&updated)))
            .execute(db)?;
        match changed {
            0 => Ok(None),
            _ => load_plot(db, plot_id),
        }
    })?
    .ok_or_else(|| PlotError(format!("plot '{plot_id}' not found")))
}

/// Deletes a plot. Impure.
pub fn delete_plot(conn: &Connection, plot_id: &str) -> Result<(), PlotError> {
    match with_orm(conn, |db| {
        Ok(diesel::delete(plot::table.find(plot_id)).execute(db)?)
    })? {
        0 => Err(PlotError(format!("plot '{plot_id}' not found"))),
        _ => Ok(()),
    }
}

/// Formats a stored timestamp for display, falling back to the raw value. Pure.
pub fn display_timestamp(raw: &str) -> String {
    raw.parse::<DateTime<Utc>>()
        .map(|value| value.to_rfc3339_opts(SecondsFormat::Millis, true))
        .unwrap_or_else(|_| raw.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(lon: f64, lat: f64, side: f64) -> Value {
        json!({
            "type": "Polygon",
            "coordinates": [[
                [lon, lat],
                [lon + side, lat],
                [lon + side, lat + side],
                [lon, lat + side]
            ]]
        })
    }

    /// A temporary database file with the plot table (the Diesel connection
    /// needs a file; see `db_io`).
    fn memory_db() -> crate::modules::module_09::db_io::TestDb {
        let conn = crate::modules::module_09::db_io::test_db();
        migrate_plot_schema(&conn).unwrap();
        conn
    }

    #[test]
    fn polygon_is_closed_and_measured() {
        let polygon = polygon_from_geometry(&square(116.833, -1.270, 0.001)).unwrap();
        let ring = &polygon[0];
        assert_eq!(ring.first(), ring.last());
        let (area, perimeter) = metrics(&polygon);
        // ~111 m sides: 0.001 deg lon at 1.27 S is ~111 m.
        assert!((area - 12_300.0).abs() < 500.0, "area {area}");
        assert!((perimeter - 444.0).abs() < 10.0, "perimeter {perimeter}");
    }

    #[test]
    fn invalid_geometry_is_rejected() {
        assert!(polygon_from_geometry(&json!({ "type": "Point", "coordinates": [0, 0] })).is_err());
        assert!(polygon_from_geometry(&json!({ "type": "Polygon", "coordinates": [] })).is_err());
        // Two positions cannot enclose area.
        assert!(polygon_from_geometry(&json!({
            "type": "Polygon",
            "coordinates": [[[0, 0], [1, 1]]]
        }))
        .is_err());
        // Out of WGS 84 bounds.
        assert!(polygon_from_geometry(&json!({
            "type": "Polygon",
            "coordinates": [[[0, 0], [500, 0], [500, 1]]]
        }))
        .is_err());
    }

    #[test]
    fn crud_roundtrip() {
        let conn = memory_db();
        let polygon = polygon_from_geometry(&square(116.833, -1.270, 0.002)).unwrap();
        let created = insert_plot(
            &conn,
            Some("project-1".into()),
            None,
            " Plot A ",
            &polygon,
            None,
        )
        .unwrap();
        assert_eq!(created.name, "Plot A");
        assert!(created.area_ha > 0.0);

        let listed = list_plots(&conn, Some("project-1")).unwrap();
        assert_eq!(listed.len(), 1);
        assert!(list_plots(&conn, Some("other")).unwrap().is_empty());

        let renamed = rename_plot(&conn, &created.id, "North field").unwrap();
        assert_eq!(renamed.name, "North field");

        delete_plot(&conn, &created.id).unwrap();
        assert!(get_plot(&conn, &created.id).unwrap().is_none());
        assert!(delete_plot(&conn, &created.id).is_err());
    }

    #[test]
    fn empty_names_are_rejected() {
        let conn = memory_db();
        let polygon = polygon_from_geometry(&square(0.0, 0.0, 0.001)).unwrap();
        assert!(insert_plot(&conn, None, None, "   ", &polygon, None).is_err());
        assert!(insert_plot(&conn, None, None, &"x".repeat(101), &polygon, None).is_err());
    }

    #[test]
    fn project_name_is_read_when_known() {
        let conn = memory_db();
        conn.execute(
            "CREATE TABLE project (id TEXT PRIMARY KEY, name TEXT NOT NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project (id, name) VALUES ('p1', 'Kebun A')",
            [],
        )
        .unwrap();
        assert_eq!(
            project_name(&conn, Some("p1")).unwrap().as_deref(),
            Some("Kebun A")
        );
        assert_eq!(project_name(&conn, Some("missing")).unwrap(), None);
        assert_eq!(project_name(&conn, None).unwrap(), None);
    }
}
