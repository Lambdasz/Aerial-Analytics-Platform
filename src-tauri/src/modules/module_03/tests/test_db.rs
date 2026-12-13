//! Shared in-memory SQLite database helper for Module 03 unit tests.

use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

fn init_test_schema(conn: &mut SqliteConnection) {
    conn.batch_execute(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS project (
             id TEXT PRIMARY KEY,
             name TEXT NOT NULL,
             description TEXT,
             created_at TEXT NOT NULL,
             updated_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS session (
             id TEXT PRIMARY KEY,
             project_id TEXT NOT NULL,
             name TEXT NOT NULL,
             date_start TEXT,
             date_end TEXT,
             status TEXT NOT NULL DEFAULT 'active',
             created_at TEXT NOT NULL,
             updated_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS image (
             id TEXT PRIMARY KEY,
             session_id TEXT NOT NULL REFERENCES session(id),
             file_path TEXT NOT NULL UNIQUE,
             location_lat REAL,
             location_lon REAL,
             captured_at TEXT,
             gps_altitude_m REAL,
             width INTEGER,
             height INTEGER,
             format TEXT,
             make TEXT,
             camera_model TEXT,
             source_path TEXT,
             content_hash TEXT,
             file_size INTEGER,
             raw_sibling_id TEXT,
             analysis_ready INTEGER,
             blur_score REAL,
             is_blurry INTEGER,
             heading_deg REAL,
             relative_altitude_m REAL,
             gsd_m REAL
         );",
    )
    .expect("init module 01 tables for orm test");
    crate::modules::module_03::orm::migration_io::migrate_map_schema(conn)
        .expect("migrate module 03 schema");
}

pub(crate) fn open_in_memory_orm_db() -> SqliteConnection {
    // Technical reason for `let mut`: schema initialization & Diesel migrations require `&mut SqliteConnection`.
    let mut conn = SqliteConnection::establish(":memory:").expect("in-memory diesel sqlite");
    init_test_schema(&mut conn);
    conn
}
