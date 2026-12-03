//! Definisi skema database SQLite dan migrasi startup idempoten untuk Modul 03 (Map Explorer).
//!
//! Komponen yang didefinisikan dalam berkas ini:
//! - Konstanta DDL untuk tabel `aoi`, `annotation`, `layer`, `photo`, `sp_result`, dan `sp_result_feature`.
//! - `backfill_annotation_metrics`: Mengisi ulang metrik geodesik untuk baris anotasi lama yang bernilai `NULL`.
//! - `migrate_map_schema`: Menjalankan inisialisasi tabel, indeks, kolom aditif, dan backfill secara idempoten.

use rusqlite::{params, Connection};

// ── DDL Constants ────────────────────────────────────────────────────────────

pub const AOI_TABLE_DDL: &str = "CREATE TABLE IF NOT EXISTS aoi (
    id                   TEXT PRIMARY KEY,
    project_id           TEXT REFERENCES project(id) ON DELETE SET NULL,
    session_id           TEXT REFERENCES session(id) ON DELETE SET NULL,
    name                 TEXT NOT NULL,
    aoi_type             TEXT,
    calculated_area_sq_m REAL NOT NULL,
    perimeter_m          REAL NOT NULL,
    geometry             TEXT NOT NULL,
    created_at           TEXT NOT NULL,
    updated_at           TEXT NOT NULL
)";

pub const ANNOTATION_TABLE_DDL: &str = "CREATE TABLE IF NOT EXISTS annotation (
    id                   TEXT PRIMARY KEY,
    project_id           TEXT REFERENCES project(id) ON DELETE SET NULL,
    session_id           TEXT REFERENCES session(id) ON DELETE SET NULL,
    image_id             TEXT REFERENCES image(id) ON DELETE SET NULL,
    schema_version       INTEGER NOT NULL DEFAULT 1,
    text                 TEXT NOT NULL,
    geometry             TEXT NOT NULL,
    calculated_area_sq_m REAL,
    calculated_length_m  REAL,
    created_at           TEXT NOT NULL,
    updated_at           TEXT NOT NULL
)";

pub const LAYER_TABLE_DDL: &str = "CREATE TABLE IF NOT EXISTS layer (
    id          TEXT PRIMARY KEY,
    project_id  TEXT REFERENCES project(id) ON DELETE SET NULL,
    session_id  TEXT REFERENCES session(id) ON DELETE SET NULL,
    name        TEXT NOT NULL,
    category    TEXT NOT NULL,
    is_visible  INTEGER NOT NULL DEFAULT 1,
    opacity     REAL NOT NULL DEFAULT 1.0,
    z_index     INTEGER NOT NULL DEFAULT 0,
    source_type TEXT,
    source_id   TEXT,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
)";

pub const PHOTO_TABLE_DDL: &str = "CREATE TABLE IF NOT EXISTS photo (
    id             TEXT PRIMARY KEY,
    session_id     TEXT REFERENCES session(id) ON DELETE SET NULL,
    image_id       TEXT REFERENCES image(id) ON DELETE SET NULL,
    schema_version INTEGER NOT NULL DEFAULT 1,
    file_name      TEXT NOT NULL,
    latitude       REAL NOT NULL,
    longitude      REAL NOT NULL,
    altitude_agl   REAL NOT NULL,
    heading_deg    REAL NOT NULL,
    thumbnail_path TEXT NOT NULL,
    created_at     TEXT NOT NULL
)";

pub const SP_RESULT_TABLE_DDL: &str = "CREATE TABLE IF NOT EXISTS sp_result (
    layer_id           TEXT PRIMARY KEY,
    project_id         TEXT REFERENCES project(id) ON DELETE SET NULL,
    session_id         TEXT REFERENCES session(id) ON DELETE SET NULL,
    layer_name         TEXT NOT NULL,
    display_preference TEXT NOT NULL,
    feature_count      INTEGER NOT NULL DEFAULT 0,
    concurrency_token  TEXT,
    extra              TEXT NOT NULL DEFAULT '{}',
    created_at         TEXT NOT NULL,
    updated_at         TEXT NOT NULL
)";

pub const SP_RESULT_FEATURE_TABLE_DDL: &str = "CREATE TABLE IF NOT EXISTS sp_result_feature (
    id            TEXT PRIMARY KEY,
    layer_id      TEXT NOT NULL REFERENCES sp_result(layer_id) ON DELETE CASCADE,
    feature_index INTEGER NOT NULL,
    source        TEXT NOT NULL,
    geometry      TEXT NOT NULL,
    properties    TEXT NOT NULL,
    image_url     TEXT,
    edited_fields TEXT,
    extra         TEXT NOT NULL DEFAULT '{}'
)";

// ── Schema Migration ─────────────────────────────────────────────────────────

/// Memastikan kolom `calculated_area_sq_m` dan `calculated_length_m` tersedia pada tabel `annotation`.
fn ensure_annotation_metric_columns(conn: &Connection) -> Result<(), rusqlite::Error> {
    let mut stmt = conn.prepare("PRAGMA table_info(annotation)")?;
    let cols: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .filter_map(Result::ok)
        .collect();

    if !cols.iter().any(|c| c == "calculated_area_sq_m") {
        conn.execute(
            "ALTER TABLE annotation ADD COLUMN calculated_area_sq_m REAL",
            [],
        )?;
    }
    if !cols.iter().any(|c| c == "calculated_length_m") {
        conn.execute(
            "ALTER TABLE annotation ADD COLUMN calculated_length_m REAL",
            [],
        )?;
    }
    Ok(())
}

/// Mengisi ulang kolom metrik geodesik (`calculated_area_sq_m`, `calculated_length_m`)
/// untuk baris anotasi lama di SQLite yang masih bernilai `NULL`.
pub fn backfill_annotation_metrics(conn: &Connection) -> Result<usize, rusqlite::Error> {
    let mut stmt = conn.prepare(
        "SELECT id, geometry FROM annotation
         WHERE calculated_area_sq_m IS NULL AND calculated_length_m IS NULL",
    )?;
    let pending: Vec<(String, String)> = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .filter_map(Result::ok)
        .collect();

    let mut updated = 0usize;
    for (id, geom_str) in pending {
        let Ok(geometry) = serde_json::from_str::<
            crate::modules::module_03::types::geometry_type::SpatialGeometry,
        >(&geom_str) else {
            continue;
        };
        let Ok((area, length)) =
            crate::modules::module_03::annotations::annotation_builder_logic::compute_annotation_metrics(
                &geometry,
            )
        else {
            continue;
        };
        if area.is_some() || length.is_some() {
            conn.execute(
                "UPDATE annotation
                 SET calculated_area_sq_m = ?1, calculated_length_m = ?2
                 WHERE id = ?3",
                params![area, length, id],
            )?;
            updated += 1;
        }
    }
    Ok(updated)
}

/// Menginisialisasi skema relasional Modul 03 (tabel, indeks, kolom aditif, dan backfill metrik).
pub fn migrate_map_schema(conn: &Connection) -> Result<(), rusqlite::Error> {
    // 1. Tables & Additive Columns
    conn.execute(AOI_TABLE_DDL, [])?;
    conn.execute(ANNOTATION_TABLE_DDL, [])?;
    ensure_annotation_metric_columns(conn)?;
    let _ = backfill_annotation_metrics(conn)?;
    conn.execute(LAYER_TABLE_DDL, [])?;
    conn.execute(PHOTO_TABLE_DDL, [])?;
    conn.execute(SP_RESULT_TABLE_DDL, [])?;
    conn.execute(SP_RESULT_FEATURE_TABLE_DDL, [])?;

    // 2. Indexes
    for ddl in [
        "CREATE INDEX IF NOT EXISTS idx_aoi_project_id ON aoi(project_id)",
        "CREATE INDEX IF NOT EXISTS idx_aoi_session_id ON aoi(session_id)",
        "CREATE INDEX IF NOT EXISTS idx_annotation_session_id ON annotation(session_id)",
        "CREATE INDEX IF NOT EXISTS idx_annotation_image_id ON annotation(image_id)",
        "CREATE INDEX IF NOT EXISTS idx_layer_z_index ON layer(z_index)",
        "CREATE INDEX IF NOT EXISTS idx_layer_project_id ON layer(project_id)",
        "CREATE INDEX IF NOT EXISTS idx_photo_session_id ON photo(session_id)",
        "CREATE INDEX IF NOT EXISTS idx_photo_image_id ON photo(image_id)",
        "CREATE INDEX IF NOT EXISTS idx_sp_result_project_id ON sp_result(project_id)",
        "CREATE INDEX IF NOT EXISTS idx_sp_result_session_id ON sp_result(session_id)",
        "CREATE INDEX IF NOT EXISTS idx_sp_result_feature_layer ON sp_result_feature(layer_id, feature_index)",
    ] {
        conn.execute(ddl, [])?;
    }

    Ok(())
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn memory_db() -> Connection {
        let conn = Connection::open_in_memory().expect("open in-memory db");
        crate::modules::module_01::init_schema(&conn).expect("init module 01 schema");
        migrate_map_schema(&conn).expect("migrate map schema");
        conn
    }

    #[test]
    fn test_migrate_map_schema_is_idempotent() {
        let conn = memory_db();
        assert!(migrate_map_schema(&conn).is_ok());
    }

    #[test]
    fn test_backfill_annotation_metrics_populates_null_rows() {
        let conn = memory_db();

        let line_geom =
            r#"{"type":"LineString","coordinates":[[116.833,-1.270],[116.835,-1.270]]}"#;
        let poly_geom = r#"{"type":"Polygon","coordinates":[[[116.833,-1.270],[116.834,-1.270],[116.834,-1.271],[116.833,-1.271],[116.833,-1.270]]]}"#;
        let point_geom = r#"{"type":"Point","coordinates":[116.833,-1.270]}"#;

        for (id, geom) in [
            ("old_line", line_geom),
            ("old_poly", poly_geom),
            ("old_point", point_geom),
        ] {
            conn.execute(
                "INSERT INTO annotation (id, schema_version, text, geometry, calculated_area_sq_m, calculated_length_m, created_at, updated_at)
                 VALUES (?1, 1, 'legacy', ?2, NULL, NULL, '2026-11-01T00:00:00Z', '2026-11-01T00:00:00Z')",
                params![id, geom],
            )
            .expect("insert legacy annotation");
        }

        let updated = backfill_annotation_metrics(&conn).expect("backfill");
        assert_eq!(updated, 2);

        let (line_area, line_len): (Option<f64>, Option<f64>) = conn
            .query_row(
                "SELECT calculated_area_sq_m, calculated_length_m FROM annotation WHERE id = 'old_line'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("query line");
        assert_eq!(line_area, None);
        assert!(line_len.expect("line len") > 200.0);

        let (poly_area, poly_len): (Option<f64>, Option<f64>) = conn
            .query_row(
                "SELECT calculated_area_sq_m, calculated_length_m FROM annotation WHERE id = 'old_poly'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("query poly");
        assert!(poly_area.expect("poly area") > 0.0);
        assert!(poly_len.expect("poly perim") > 0.0);

        // Idempotent: running a second time should update 0 rows
        let updated_again = backfill_annotation_metrics(&conn).expect("re-backfill");
        assert_eq!(updated_again, 0);
    }
}
