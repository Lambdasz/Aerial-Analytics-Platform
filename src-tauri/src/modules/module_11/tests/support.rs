//! Shared Diesel-backed test database setup for Module 11 tests (no raw SQL).

use std::path::PathBuf;

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;
use diesel::Connection as DieselConnection;
use rusqlite::Connection;

mod schema {
    diesel::table! {
        project (id) {
            id -> Text,
            name -> Text,
            created_at -> Text,
            updated_at -> Text,
        }
    }

    diesel::table! {
        session (id) {
            id -> Text,
            project_id -> Text,
            name -> Text,
            date_start -> Nullable<Text>,
            date_end -> Nullable<Text>,
            status -> Text,
            created_at -> Text,
            updated_at -> Text,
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
            heading_deg -> Nullable<Double>,
        }
    }
}

use schema::{image, project, session};

pub struct TestDb {
    pub dir: tempfile::TempDir,
    pub path: PathBuf,
    pub conn: Connection,
}

impl TestDb {
    /// Creates a temporary SQLite database with all schemas initialized via each module's migrator.
    pub fn open(filename: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(filename);
        let conn = Connection::open(&path).unwrap();
        crate::modules::module_01::flight_session::init_schema(&conn).unwrap();
        crate::modules::module_09::plots::migrate_plot_schema(&conn).unwrap();
        crate::modules::module_09::indicators::migrate_indicator_schema(&conn).unwrap();
        crate::modules::module_10::comparisons::migrate_comparison_schema(&conn).unwrap();
        crate::plugin_manager::result_store::migrate_result_schema(&conn).unwrap();
        Self { dir, path, conn }
    }

    /// Creates a blank temporary SQLite database without migrations.
    pub fn open_empty(filename: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(filename);
        let conn = Connection::open(&path).unwrap();
        Self { dir, path, conn }
    }

    fn orm(&self) -> SqliteConnection {
        SqliteConnection::establish(&self.path.to_string_lossy()).unwrap()
    }

    pub fn insert_project(&self, id: &str, name: &str) {
        let mut orm = self.orm();
        diesel::insert_into(project::table)
            .values((
                project::id.eq(id),
                project::name.eq(name),
                project::created_at.eq("2026-01-01T00:00:00"),
                project::updated_at.eq("2026-01-01T00:00:00"),
            ))
            .execute(&mut orm)
            .unwrap();
    }

    pub fn insert_session(&self, id: &str, project_id: &str, name: &str) {
        let mut orm = self.orm();
        diesel::insert_into(session::table)
            .values((
                session::id.eq(id),
                session::project_id.eq(project_id),
                session::name.eq(name),
                session::date_start.eq(Some("2026-01-01T00:00:00")),
                session::date_end.eq(Some("2026-01-01T00:00:00")),
                session::status.eq("active"),
                session::created_at.eq("2026-01-01T00:00:00"),
                session::updated_at.eq("2026-01-01T00:00:00"),
            ))
            .execute(&mut orm)
            .unwrap();
    }

    pub fn insert_image(
        &self,
        id: &str,
        session_id: &str,
        file_path: &str,
        lat: Option<f64>,
        lon: Option<f64>,
    ) {
        let mut orm = self.orm();
        diesel::insert_into(image::table)
            .values((
                image::id.eq(id),
                image::session_id.eq(session_id),
                image::file_path.eq(file_path),
                image::location_lat.eq(lat),
                image::location_lon.eq(lon),
                image::captured_at.eq(Some("2026-01-01T00:00:00")),
                image::heading_deg.eq(Some(0.0)),
            ))
            .execute(&mut orm)
            .unwrap();
    }
}
