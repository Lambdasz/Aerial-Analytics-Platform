//! Module 11 — Diesel ORM data access.
//!
//! All Module 11 queries use Diesel's typed query DSL (`mod schema` below).
//! Plot and comparison reads remain delegated to Modules 9 and 10, which own
//! their existing queries.
//!
//! # Purity
//!
//! Impure: repository methods read the database. [`non_negative_count`] is pure.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use diesel::connection::SimpleConnection;
use diesel::dsl::{count_star, max, sum};
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;
use diesel::Connection as _;
use rusqlite::Connection;

use super::models::{
    ImageMetadataRow, IndicatorAggregate, Module11Error, PlotIndicatorRow, RawPluginRun,
    SessionStat, UsageCount,
};
use super::transform::clamp_result_limit;
use crate::modules::module_09::plots::{self, PlotRecord};
use crate::modules::module_10::comparisons::{self, ComparisonRecord};

mod schema {
    diesel::table! {
        session (id) {
            id -> Text,
            project_id -> Text,
            name -> Text,
            date_start -> Nullable<Text>,
        }
    }

    diesel::table! {
        image (id) {
            id -> Text,
            session_id -> Text,
            file_path -> Text,
            location_lat -> Nullable<Double>,
            location_lon -> Nullable<Double>,
            captured_at -> Nullable<Text>,
            gps_altitude_m -> Nullable<Double>,
            width -> Nullable<BigInt>,
            height -> Nullable<BigInt>,
            format -> Nullable<Text>,
            make -> Nullable<Text>,
            camera_model -> Nullable<Text>,
            analysis_ready -> Nullable<BigInt>,
            blur_score -> Nullable<Double>,
            is_blurry -> Nullable<BigInt>,
            heading_deg -> Nullable<Double>,
            exposure_status -> Nullable<Text>,
            focal_length_mm -> Nullable<Double>,
            focal_length_35mm -> Nullable<BigInt>,
            relative_altitude_m -> Nullable<Double>,
            gsd_m -> Nullable<Double>,
            gsd_source -> Nullable<Text>,
        }
    }

    diesel::table! {
        plugin_image_result (id) {
            id -> Text,
            image_id -> Text,
            plugin_id -> Text,
            execution_id -> Nullable<Text>,
            metrics -> Text,
            created_at -> Text,
        }
    }

    diesel::table! {
        plot (id) {
            id -> Text,
            project_id -> Nullable<Text>,
            name -> Text,
            area_m2 -> Double,
        }
    }

    diesel::table! {
        plot_indicator (id) {
            id -> Text,
            plot_id -> Text,
            plugin_id -> Text,
            execution_id -> Nullable<Text>,
            indicator -> Text,
            unit -> Nullable<Text>,
            value -> Nullable<Double>,
            text_value -> Nullable<Text>,
            created_at -> Text,
        }
    }

    diesel::joinable!(image -> session (session_id));
    diesel::joinable!(plugin_image_result -> image (image_id));
    diesel::joinable!(plot_indicator -> plot (plot_id));
    diesel::allow_tables_to_appear_in_same_query!(
        image,
        plot,
        plot_indicator,
        plugin_image_result,
        session,
    );
}

use schema::{image, plot, plot_indicator, plugin_image_result, session};

static ORM_CONNECTION: OnceLock<Mutex<Option<(String, SqliteConnection)>>> = OnceLock::new();

fn open_orm_connection(path: &str) -> Result<SqliteConnection, Module11Error> {
    let mut connection = SqliteConnection::establish(path)
        .map_err(|error| Module11Error::Connection(error.to_string()))?;
    connection.batch_execute("PRAGMA busy_timeout = 5000; PRAGMA foreign_keys = ON;")?;
    Ok(connection)
}

fn with_orm_for<T>(
    conn: &Connection,
    operation: impl FnOnce(&mut SqliteConnection) -> Result<T, Module11Error>,
) -> Result<T, Module11Error> {
    let path = conn
        .path()
        .filter(|path| !path.is_empty())
        .ok_or_else(|| Module11Error::Connection("in-memory SQLite has no file path".into()))?;
    let slot = ORM_CONNECTION.get_or_init(|| Mutex::new(None));
    let mut guard = slot
        .lock()
        .map_err(|error| Module11Error::Lock(error.to_string()))?;
    let needs_open = guard
        .as_ref()
        .is_none_or(|(cached_path, _)| cached_path != path);
    if needs_open {
        *guard = Some((path.to_string(), open_orm_connection(path)?));
    }
    let (_, orm_conn) = guard
        .as_mut()
        .ok_or_else(|| Module11Error::Connection("ORM connection unavailable".into()))?;
    operation(orm_conn)
}

/// SQLite returns `COUNT(*)` as `i64`; a negative value is clamped to `0`
/// before it becomes a `usize`. Pure.
pub fn non_negative_count(value: i64) -> usize {
    usize::try_from(value.max(0)).unwrap_or(usize::MAX)
}

#[derive(Default)]
struct IndicatorStats {
    plots: HashSet<String>,
    total: f64,
    values: usize,
    min: Option<f64>,
    max: Option<f64>,
}

impl IndicatorStats {
    fn record(&mut self, plot_id: String, value: f64) {
        self.plots.insert(plot_id);
        self.total += value;
        self.values += 1;
        self.min = Some(self.min.map_or(value, |current| current.min(value)));
        self.max = Some(self.max.map_or(value, |current| current.max(value)));
    }
}

/// Read-only queries over a borrowed connection backed by Diesel ORM.
///
/// The repository never owns the connection: `'conn` ties it to the borrow,
/// so it cannot outlive the caller's lock on the database.
pub struct DashboardRepository<'conn> {
    conn: &'conn Connection,
}

impl<'conn> DashboardRepository<'conn> {
    pub fn new(conn: &'conn Connection) -> Self {
        DashboardRepository { conn }
    }

    pub fn count_sessions(&self, project_id: &str) -> Result<usize, Module11Error> {
        with_orm_for(self.conn, |orm| {
            let count = session::table
                .filter(session::project_id.eq(project_id))
                .count()
                .get_result::<i64>(orm)?;
            Ok(non_negative_count(count))
        })
    }

    pub fn count_images(&self, project_id: &str) -> Result<usize, Module11Error> {
        with_orm_for(self.conn, |orm| {
            let count = image::table
                .inner_join(session::table)
                .filter(session::project_id.eq(project_id))
                .count()
                .get_result::<i64>(orm)?;
            Ok(non_negative_count(count))
        })
    }

    pub fn count_geotagged_images(&self, project_id: &str) -> Result<usize, Module11Error> {
        with_orm_for(self.conn, |orm| {
            let count = image::table
                .inner_join(session::table)
                .filter(session::project_id.eq(project_id))
                .filter(image::location_lat.is_not_null())
                .filter(image::location_lon.is_not_null())
                .count()
                .get_result::<i64>(orm)?;
            Ok(non_negative_count(count))
        })
    }

    pub fn count_plugin_results(&self, project_id: &str) -> Result<usize, Module11Error> {
        with_orm_for(self.conn, |orm| {
            let count = session::table
                .inner_join(image::table)
                .inner_join(
                    plugin_image_result::table.on(plugin_image_result::image_id.eq(image::id)),
                )
                .filter(session::project_id.eq(project_id))
                .count()
                .get_result::<i64>(orm)?;
            Ok(non_negative_count(count))
        })
    }

    pub fn count_plot_plugin_runs(&self, project_id: &str) -> Result<usize, Module11Error> {
        with_orm_for(self.conn, |orm| {
            let runs = plot_indicator::table
                .inner_join(plot::table)
                .filter(
                    plot::project_id
                        .eq(project_id)
                        .or(plot::project_id.is_null()),
                )
                .select((plot_indicator::plot_id, plot_indicator::plugin_id))
                .distinct()
                .load::<(String, String)>(orm)?;
            Ok(runs.len())
        })
    }

    /// `(plot count, total area in m²)` for the project.
    pub fn plot_totals(&self, project_id: &str) -> Result<(usize, f64), Module11Error> {
        with_orm_for(self.conn, |orm| {
            let (count, area_m2) = plot::table
                .filter(
                    plot::project_id
                        .eq(project_id)
                        .or(plot::project_id.is_null()),
                )
                .select((count_star(), sum(plot::area_m2)))
                .first::<(i64, Option<f64>)>(orm)?;
            Ok((non_negative_count(count), area_m2.unwrap_or_default()))
        })
    }

    pub fn list_indicator_aggregates(
        &self,
        project_id: &str,
    ) -> Result<Vec<IndicatorAggregate>, Module11Error> {
        let rows = with_orm_for(self.conn, |orm| {
            Ok(plot_indicator::table
                .inner_join(plot::table)
                .filter(
                    plot::project_id
                        .eq(project_id)
                        .or(plot::project_id.is_null()),
                )
                .filter(plot_indicator::value.is_not_null())
                .order((
                    plot_indicator::indicator,
                    plot_indicator::unit,
                    plot_indicator::plot_id,
                ))
                .select((
                    plot_indicator::indicator,
                    plot_indicator::unit,
                    plot_indicator::plot_id,
                    plot_indicator::value,
                ))
                .load::<(String, Option<String>, String, Option<f64>)>(orm)?)
        })?;
        let mut aggregates: BTreeMap<(String, Option<String>), IndicatorStats> = BTreeMap::new();
        for (indicator, unit, plot_id, value) in rows {
            if let Some(value) = value {
                aggregates
                    .entry((indicator, unit))
                    .or_default()
                    .record(plot_id, value);
            }
        }
        Ok(aggregates
            .into_iter()
            .map(|((indicator, unit), stats)| IndicatorAggregate {
                indicator,
                unit,
                plots: stats.plots.len(),
                mean: stats.total / stats.values as f64,
                min: stats.min.unwrap_or_default(),
                max: stats.max.unwrap_or_default(),
            })
            .collect())
    }

    pub fn list_plugin_usage(&self, project_id: &str) -> Result<Vec<UsageCount>, Module11Error> {
        let rows = with_orm_for(self.conn, |orm| {
            Ok(session::table
                .inner_join(image::table)
                .inner_join(
                    plugin_image_result::table.on(plugin_image_result::image_id.eq(image::id)),
                )
                .filter(session::project_id.eq(project_id))
                .group_by(plugin_image_result::plugin_id)
                .order(plugin_image_result::plugin_id)
                .select((
                    plugin_image_result::plugin_id,
                    count_star(),
                    max(plugin_image_result::created_at),
                ))
                .load::<(String, i64, Option<String>)>(orm)?)
        })?;
        Ok(rows
            .into_iter()
            .map(|(plugin_id, count, last_run_at)| UsageCount {
                plugin_id,
                count: non_negative_count(count),
                last_run_at,
            })
            .collect())
    }

    pub fn list_plot_plugin_usage(
        &self,
        project_id: &str,
    ) -> Result<Vec<UsageCount>, Module11Error> {
        let rows = with_orm_for(self.conn, |orm| {
            Ok(plot_indicator::table
                .inner_join(plot::table)
                .filter(
                    plot::project_id
                        .eq(project_id)
                        .or(plot::project_id.is_null()),
                )
                .select((
                    plot_indicator::plugin_id,
                    plot_indicator::plot_id,
                    plot_indicator::created_at,
                ))
                .load::<(String, String, String)>(orm)?)
        })?;
        let mut usage: BTreeMap<String, (HashSet<String>, Option<String>)> = BTreeMap::new();
        for (plugin_id, plot_id, created_at) in rows {
            let (plots, last_run_at) = usage.entry(plugin_id).or_default();
            plots.insert(plot_id);
            if last_run_at
                .as_ref()
                .is_none_or(|current| created_at > *current)
            {
                *last_run_at = Some(created_at);
            }
        }
        Ok(usage
            .into_iter()
            .map(|(plugin_id, (plots, last_run_at))| UsageCount {
                plugin_id,
                count: plots.len(),
                last_run_at,
            })
            .collect())
    }

    /// Newest runs first, at most `limit` (clamped to `1..=500`).
    pub fn list_raw_plugin_runs(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<RawPluginRun>, Module11Error> {
        let bounded = i64::try_from(clamp_result_limit(limit)).unwrap_or(i64::MAX);
        let rows = with_orm_for(self.conn, |orm| {
            Ok(session::table
                .inner_join(image::table)
                .inner_join(
                    plugin_image_result::table.on(plugin_image_result::image_id.eq(image::id)),
                )
                .filter(session::project_id.eq(project_id))
                .order(plugin_image_result::created_at.desc())
                .limit(bounded)
                .select((
                    plugin_image_result::image_id,
                    image::file_path,
                    plugin_image_result::plugin_id,
                    plugin_image_result::execution_id,
                    plugin_image_result::metrics,
                    plugin_image_result::created_at,
                ))
                .load::<(String, String, String, Option<String>, String, String)>(orm)?)
        })?;
        Ok(rows
            .into_iter()
            .map(
                |(image_id, file_path, plugin_id, execution_id, metrics_json, created_at)| {
                    RawPluginRun {
                        image_id,
                        file_path,
                        plugin_id,
                        execution_id,
                        metrics_json,
                        created_at,
                    }
                },
            )
            .collect())
    }

    /// The one query behind plot comparison, CSV export, and the HTML report.
    pub fn list_plot_indicator_rows(
        &self,
        project_id: &str,
    ) -> Result<Vec<PlotIndicatorRow>, Module11Error> {
        let rows = with_orm_for(self.conn, |orm| {
            Ok(plot_indicator::table
                .inner_join(plot::table)
                .filter(
                    plot::project_id
                        .eq(project_id)
                        .or(plot::project_id.is_null()),
                )
                .order((
                    plot_indicator::created_at,
                    plot::name,
                    plot_indicator::plugin_id,
                    plot_indicator::indicator,
                ))
                .select((
                    plot::name,
                    plot_indicator::plugin_id,
                    plot_indicator::execution_id,
                    plot_indicator::indicator,
                    plot_indicator::unit,
                    plot_indicator::value,
                    plot_indicator::text_value,
                    plot_indicator::created_at,
                ))
                .load::<(
                    String,
                    String,
                    Option<String>,
                    String,
                    Option<String>,
                    Option<f64>,
                    Option<String>,
                    String,
                )>(orm)?)
        })?;
        Ok(rows
            .into_iter()
            .map(
                |(plot, plugin, execution_id, indicator, unit, value, text_value, created_at)| {
                    PlotIndicatorRow {
                        plot,
                        plugin,
                        execution_id,
                        indicator,
                        unit,
                        value,
                        text_value,
                        created_at,
                    }
                },
            )
            .collect())
    }

    /// Image and geotag counts per flight session for project/session statistics charts.
    pub fn list_session_stats(&self, project_id: &str) -> Result<Vec<SessionStat>, Module11Error> {
        let (sessions, images) = with_orm_for(self.conn, |orm| {
            let sessions = session::table
                .filter(session::project_id.eq(project_id))
                .order((session::date_start, session::name))
                .select((session::id, session::name, session::date_start))
                .load::<(String, String, Option<String>)>(orm)?;
            let images = image::table
                .inner_join(session::table)
                .filter(session::project_id.eq(project_id))
                .select((image::session_id, image::location_lat, image::location_lon))
                .load::<(String, Option<f64>, Option<f64>)>(orm)?;
            Ok((sessions, images))
        })?;
        let mut counts: HashMap<String, (usize, usize)> = HashMap::new();
        for (session_id, latitude, longitude) in images {
            let (image_count, geotagged_count) = counts.entry(session_id).or_default();
            *image_count += 1;
            if latitude.is_some() && longitude.is_some() {
                *geotagged_count += 1;
            }
        }
        Ok(sessions
            .into_iter()
            .map(|(session_id, session_name, date_start)| {
                let (images, geotagged_images) = counts.remove(&session_id).unwrap_or_default();
                SessionStat {
                    session_id,
                    session_name,
                    images,
                    geotagged_images,
                    date_start,
                }
            })
            .collect())
    }

    /// Per-image metadata (GPS, altitude, camera, GSD) and Module 1 quality-check
    /// results for every image in the project, ordered by session and capture time.
    pub fn list_image_metadata(
        &self,
        project_id: &str,
    ) -> Result<Vec<ImageMetadataRow>, Module11Error> {
        type IdentityPart = (
            String,
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<i64>,
            Option<i64>,
        );
        type GeoPart = (
            Option<f64>,
            Option<f64>,
            Option<f64>,
            Option<f64>,
            Option<f64>,
            Option<f64>,
            Option<String>,
        );
        type CameraQualityPart = (
            Option<String>,
            Option<String>,
            Option<f64>,
            Option<i64>,
            Option<f64>,
            Option<i64>,
            Option<String>,
            Option<i64>,
        );

        let rows = with_orm_for(self.conn, |orm| {
            Ok(image::table
                .inner_join(session::table)
                .filter(session::project_id.eq(project_id))
                .order((session::name, image::captured_at, image::file_path))
                .select((
                    (
                        image::id,
                        image::session_id,
                        session::name,
                        image::file_path,
                        image::captured_at,
                        image::format,
                        image::width,
                        image::height,
                    ),
                    (
                        image::location_lat,
                        image::location_lon,
                        image::gps_altitude_m,
                        image::relative_altitude_m,
                        image::heading_deg,
                        image::gsd_m,
                        image::gsd_source,
                    ),
                    (
                        image::make,
                        image::camera_model,
                        image::focal_length_mm,
                        image::focal_length_35mm,
                        image::blur_score,
                        image::is_blurry,
                        image::exposure_status,
                        image::analysis_ready,
                    ),
                ))
                .load::<(IdentityPart, GeoPart, CameraQualityPart)>(orm)?)
        })?;

        let project_name = self.project_name(project_id);
        Ok(rows
            .into_iter()
            .map(|(ident, geo, quality)| ImageMetadataRow {
                id: ident.0,
                project_name: project_name.clone(),
                session_id: ident.1,
                session_name: ident.2,
                filename: super::transform::extract_filename(&ident.3).to_string(),
                captured_at: ident.4,
                format: ident.5,
                width: ident.6,
                height: ident.7,
                latitude: geo.0,
                longitude: geo.1,
                gps_altitude_m: geo.2,
                relative_altitude_m: geo.3,
                heading_deg: geo.4,
                gsd_m: geo.5,
                gsd_source: geo.6,
                make: quality.0,
                camera_model: quality.1,
                focal_length_mm: quality.2,
                focal_length_35mm: quality.3,
                blur_score: quality.4,
                is_blurry: quality.5.map(|flag| flag != 0),
                exposure_status: quality.6,
                analysis_ready: quality.7.map(|flag| flag != 0),
            })
            .collect())
    }

    /// Delegates to Module 9, which already has the query and its row mapper.
    pub fn list_plots(&self, project_id: &str) -> Result<Vec<PlotRecord>, Module11Error> {
        Ok(plots::list_plots(self.conn, Some(project_id))?)
    }

    /// Project name from Module 9's lookup; falls back to the id when the
    /// project is unknown or cannot be read.
    pub fn project_name(&self, project_id: &str) -> String {
        plots::project_name(self.conn, Some(project_id))
            .ok()
            .flatten()
            .unwrap_or_else(|| project_id.to_string())
    }

    /// Delegates to Module 10. Newest first.
    pub fn list_comparisons(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<ComparisonRecord>, Module11Error> {
        Ok(comparisons::list_comparisons(
            self.conn,
            Some(project_id),
            limit,
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open(dir.path().join("repo-test.db")).unwrap();
        (dir, conn)
    }

    #[test]
    fn non_negative_count_clamps_below_zero() {
        assert_eq!(non_negative_count(-3), 0);
        assert_eq!(non_negative_count(0), 0);
        assert_eq!(non_negative_count(42), 42);
    }

    #[test]
    fn project_name_falls_back_to_the_id() {
        let (_dir, conn) = temp_db();
        assert_eq!(DashboardRepository::new(&conn).project_name("p1"), "p1");
    }

    #[test]
    fn count_sessions_uses_diesel_orm() {
        let (_dir, conn) = temp_db();
        conn.execute(
            "CREATE TABLE session (id TEXT PRIMARY KEY, project_id TEXT NOT NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session (id, project_id) VALUES ('s1', 'p1')",
            [],
        )
        .unwrap();
        assert_eq!(
            DashboardRepository::new(&conn)
                .count_sessions("p1")
                .unwrap(),
            1
        );
    }
}
