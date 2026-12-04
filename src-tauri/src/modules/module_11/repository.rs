//! Module 11 — ORM-style data access.
//!
//! The project has no ORM crate (only `rusqlite`), so this module plays that
//! role with plain Rust:
//!
//! - [`FromRow`] maps one SQLite row into one typed struct. Each entity has a
//!   single mapper, reused by every query that returns it.
//! - [`DashboardRepository`] owns every SQL statement Module 11 runs, and
//!   delegates to Modules 9 and 10 where they already have the query.
//!
//! # Purity
//!
//! Impure: everything here reads the database, except the row mappers and
//! [`non_negative_count`], which only convert values already loaded.

use rusqlite::{params, Connection, OptionalExtension, Params, Row};

use super::models::{
    IndicatorAggregate, Module11Error, PlotIndicatorRow, PluginUsage, RawPluginRun, SessionStat,
};
use super::transform::clamp_result_limit;
use crate::modules::module_09::plots::{self, PlotRecord};
use crate::modules::module_10::comparisons::{self, ComparisonRecord};

/// Maps one SQLite row into `Self`.
///
/// The row borrows from the running statement (`Row<'_>`); a mapper copies
/// each column into owned fields, so the returned value outlives the query.
pub trait FromRow: Sized {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self>;
}

/// SQLite returns `COUNT(*)` as `i64`; a negative value is clamped to `0`
/// before it becomes a `usize`. Pure.
pub fn non_negative_count(value: i64) -> usize {
    usize::try_from(value.max(0)).unwrap_or(usize::MAX)
}

impl FromRow for IndicatorAggregate {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(IndicatorAggregate {
            indicator: row.get(0)?,
            unit: row.get(1)?,
            plots: non_negative_count(row.get(2)?),
            mean: row.get(3)?,
            min: row.get(4)?,
            max: row.get(5)?,
        })
    }
}

impl FromRow for PluginUsage {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(PluginUsage {
            plugin_id: row.get(0)?,
            images: non_negative_count(row.get(1)?),
            last_run_at: row.get(2)?,
        })
    }
}

impl FromRow for RawPluginRun {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(RawPluginRun {
            image_id: row.get(0)?,
            file_path: row.get(1)?,
            plugin_id: row.get(2)?,
            execution_id: row.get(3)?,
            metrics_json: row.get(4)?,
            artifacts_json: row.get(5)?,
            created_at: row.get(6)?,
        })
    }
}

impl FromRow for PlotIndicatorRow {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(PlotIndicatorRow {
            plot: row.get(0)?,
            plugin: row.get(1)?,
            execution_id: row.get(2)?,
            indicator: row.get(3)?,
            unit: row.get(4)?,
            value: row.get(5)?,
            text_value: row.get(6)?,
            created_at: row.get(7)?,
        })
    }
}

impl FromRow for SessionStat {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(SessionStat {
            session_id: row.get(0)?,
            session_name: row.get(1)?,
            images: non_negative_count(row.get(2)?),
            geotagged_images: non_negative_count(row.get(3)?),
            date_start: row.get(4)?,
        })
    }
}

const COUNT_SESSIONS_SQL: &str = "SELECT COUNT(*) FROM session WHERE project_id = ?1";

const COUNT_IMAGES_SQL: &str =
    "SELECT COUNT(*) FROM image i JOIN session s ON s.id = i.session_id \
     WHERE s.project_id = ?1";

const COUNT_GEOTAGGED_IMAGES_SQL: &str =
    "SELECT COUNT(*) FROM image i JOIN session s ON s.id = i.session_id \
     WHERE s.project_id = ?1 AND i.location_lat IS NOT NULL AND i.location_lon IS NOT NULL";

const COUNT_PLUGIN_RESULTS_SQL: &str = "SELECT COUNT(*) FROM plugin_image_result r \
     JOIN image i ON i.id = r.image_id \
     JOIN session s ON s.id = i.session_id \
     WHERE s.project_id = ?1";

const COUNT_PLOT_PLUGIN_RUNS_SQL: &str = "SELECT COUNT(*) FROM ( \
         SELECT DISTINCT i.plot_id, i.plugin_id \
         FROM plot_indicator i JOIN plot p ON p.id = i.plot_id \
         WHERE p.project_id = ?1 OR p.project_id IS NULL \
     )";

// Plots keep the Module 9 rule: project matches or is unset.
const PLOT_TOTALS_SQL: &str = "SELECT COUNT(*), COALESCE(SUM(area_m2), 0) FROM plot \
     WHERE project_id = ?1 OR project_id IS NULL";

const INDICATOR_AGGREGATES_SQL: &str =
    "SELECT i.indicator, i.unit, COUNT(DISTINCT i.plot_id), AVG(i.value), MIN(i.value), \
            MAX(i.value) \
     FROM plot_indicator i JOIN plot p ON p.id = i.plot_id \
     WHERE (p.project_id = ?1 OR p.project_id IS NULL) AND i.value IS NOT NULL \
     GROUP BY i.indicator, i.unit ORDER BY i.indicator";

const PLUGIN_USAGE_SQL: &str =
    "SELECT r.plugin_id, COUNT(*), MAX(r.created_at) FROM plugin_image_result r \
     JOIN image i ON i.id = r.image_id \
     JOIN session s ON s.id = i.session_id \
     WHERE s.project_id = ?1 \
     GROUP BY r.plugin_id ORDER BY r.plugin_id";

const PLOT_PLUGIN_USAGE_SQL: &str =
    "SELECT i.plugin_id, COUNT(DISTINCT i.plot_id), MAX(i.created_at) \
     FROM plot_indicator i JOIN plot p ON p.id = i.plot_id \
     WHERE p.project_id = ?1 OR p.project_id IS NULL \
     GROUP BY i.plugin_id ORDER BY i.plugin_id";

const RAW_PLUGIN_RUNS_SQL: &str =
    "SELECT r.image_id, i.file_path, r.plugin_id, r.execution_id, r.metrics, r.artifacts, r.created_at \
     FROM plugin_image_result r \
     JOIN image i ON i.id = r.image_id \
     JOIN session s ON s.id = i.session_id \
     WHERE s.project_id = ?1 \
     ORDER BY r.created_at DESC LIMIT ?2";

const FIND_PLUGIN_ARTIFACTS_SQL: &str = "SELECT r.artifacts FROM plugin_image_result r \
     JOIN image i ON i.id = r.image_id \
     JOIN session s ON s.id = i.session_id \
     WHERE s.project_id = ?1 AND r.image_id = ?2 AND r.plugin_id = ?3 \
     LIMIT 1";

const PLOT_INDICATOR_ROWS_SQL: &str =
    "SELECT p.name, i.plugin_id, i.execution_id, i.indicator, i.unit, i.value, i.text_value, i.created_at \
     FROM plot_indicator i JOIN plot p ON p.id = i.plot_id \
     WHERE p.project_id = ?1 OR p.project_id IS NULL \
     ORDER BY i.created_at, p.name, i.plugin_id, i.indicator";

const SESSION_STATS_SQL: &str =
    "SELECT s.id, s.name, COUNT(i.id), \
            SUM(CASE WHEN i.location_lat IS NOT NULL AND i.location_lon IS NOT NULL THEN 1 ELSE 0 END), \
            s.date_start \
     FROM session s \
     LEFT JOIN image i ON i.session_id = s.id \
     WHERE s.project_id = ?1 \
     GROUP BY s.id, s.name, s.date_start \
     ORDER BY s.date_start, s.name";

/// Read-only queries over a borrowed connection.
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

    /// Runs `sql` and maps every row with `T::from_row`. Stops at the first
    /// row that fails to map.
    pub fn query_all<T: FromRow, P: Params>(
        &self,
        sql: &str,
        params: P,
    ) -> Result<Vec<T>, Module11Error> {
        // `query_map` needs `&mut Statement`; the statement is local to this call.
        let mut statement = self.conn.prepare(sql)?;
        let rows = statement
            .query_map(params, T::from_row)?
            .collect::<Result<Vec<T>, _>>()?;
        Ok(rows)
    }

    /// Runs a `SELECT COUNT(*) ... WHERE ... = ?1` query.
    pub fn query_count(&self, sql: &str, project_id: &str) -> Result<usize, Module11Error> {
        let raw: i64 = self
            .conn
            .query_row(sql, params![project_id], |row| row.get(0))?;
        Ok(non_negative_count(raw))
    }

    pub fn count_sessions(&self, project_id: &str) -> Result<usize, Module11Error> {
        self.query_count(COUNT_SESSIONS_SQL, project_id)
    }

    pub fn count_images(&self, project_id: &str) -> Result<usize, Module11Error> {
        self.query_count(COUNT_IMAGES_SQL, project_id)
    }

    pub fn count_geotagged_images(&self, project_id: &str) -> Result<usize, Module11Error> {
        self.query_count(COUNT_GEOTAGGED_IMAGES_SQL, project_id)
    }

    pub fn count_plugin_results(&self, project_id: &str) -> Result<usize, Module11Error> {
        self.query_count(COUNT_PLUGIN_RESULTS_SQL, project_id)
    }

    pub fn count_plot_plugin_runs(&self, project_id: &str) -> Result<usize, Module11Error> {
        self.query_count(COUNT_PLOT_PLUGIN_RUNS_SQL, project_id)
    }

    /// `(plot count, total area in m²)` for the project.
    pub fn plot_totals(&self, project_id: &str) -> Result<(usize, f64), Module11Error> {
        let (plots, area_m2): (i64, f64) =
            self.conn
                .query_row(PLOT_TOTALS_SQL, params![project_id], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })?;
        Ok((non_negative_count(plots), area_m2))
    }

    pub fn list_indicator_aggregates(
        &self,
        project_id: &str,
    ) -> Result<Vec<IndicatorAggregate>, Module11Error> {
        self.query_all(INDICATOR_AGGREGATES_SQL, params![project_id])
    }

    pub fn list_plugin_usage(&self, project_id: &str) -> Result<Vec<PluginUsage>, Module11Error> {
        self.query_all(PLUGIN_USAGE_SQL, params![project_id])
    }

    pub fn list_plot_plugin_usage(
        &self,
        project_id: &str,
    ) -> Result<Vec<PluginUsage>, Module11Error> {
        self.query_all(PLOT_PLUGIN_USAGE_SQL, params![project_id])
    }

    /// Newest runs first, at most `limit` (clamped to `1..=500`).
    pub fn list_raw_plugin_runs(
        &self,
        project_id: &str,
        limit: usize,
    ) -> Result<Vec<RawPluginRun>, Module11Error> {
        let limit = i64::try_from(clamp_result_limit(limit)).unwrap_or(i64::MAX);
        self.query_all(RAW_PLUGIN_RUNS_SQL, params![project_id, limit])
    }

    /// Reads the raw `artifacts` JSON string for one `(project, image, plugin)` run.
    pub fn find_plugin_artifacts_json(
        &self,
        project_id: &str,
        image_id: &str,
        plugin_id: &str,
    ) -> Result<Option<String>, Module11Error> {
        Ok(self
            .conn
            .query_row(
                FIND_PLUGIN_ARTIFACTS_SQL,
                params![project_id, image_id, plugin_id],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// The one query behind plot comparison, CSV export, and the HTML report.
    pub fn list_plot_indicator_rows(
        &self,
        project_id: &str,
    ) -> Result<Vec<PlotIndicatorRow>, Module11Error> {
        self.query_all(PLOT_INDICATOR_ROWS_SQL, params![project_id])
    }

    /// Image and geotag counts per flight session for project/session statistics charts.
    pub fn list_session_stats(&self, project_id: &str) -> Result<Vec<SessionStat>, Module11Error> {
        self.query_all(SESSION_STATS_SQL, params![project_id])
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

    #[test]
    fn non_negative_count_clamps_below_zero() {
        assert_eq!(non_negative_count(-3), 0);
        assert_eq!(non_negative_count(0), 0);
        assert_eq!(non_negative_count(42), 42);
    }

    #[test]
    fn project_name_falls_back_to_the_id() {
        // No `project` table at all: the lookup fails and the id is used.
        let conn = Connection::open_in_memory().unwrap();
        assert_eq!(DashboardRepository::new(&conn).project_name("p1"), "p1");
    }

    #[test]
    fn query_all_maps_rows_with_from_row() {
        let conn = Connection::open_in_memory().unwrap();
        let rows: Vec<PluginUsage> = DashboardRepository::new(&conn)
            .query_all(
                "SELECT 'plugin-a', 3, '2026-01-01' UNION ALL SELECT 'plugin-b', -1, NULL",
                [],
            )
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].images, 3);
        assert_eq!(rows[1].images, 0);
        assert!(rows[1].last_run_at.is_none());
    }
}
