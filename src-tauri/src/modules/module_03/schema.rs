//! Definisi skema database SQLite dan migrasi startup idempoten untuk Modul 03 (Map Explorer).
//!
//! Komponen yang didefinisikan dalam berkas ini:
//! - Konstanta DDL untuk tabel `aoi`, `annotation`, `layer`, `photo`, `sp_result`, `sp_result_feature`, `ortho_image`, dan `import_job`.
//! - `backfill_annotation_metrics`: Mengisi ulang metrik geodesik baris anotasi lama via Diesel ORM.
//! - `migrate_map_schema`: Menjalankan inisialisasi tabel, indeks, kolom aditif, dan backfill secara idempoten.

use diesel::connection::SimpleConnection;
use diesel::prelude::*;
use diesel::sql_types::Text;
use diesel::sqlite::SqliteConnection;

use crate::modules::module_03::orm_schema::annotation;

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

pub const ORTHO_IMAGE_TABLE_DDL: &str = "CREATE TABLE IF NOT EXISTS ortho_image (
    id                 TEXT PRIMARY KEY,
    project_id         TEXT REFERENCES project(id) ON DELETE SET NULL,
    session_id         TEXT REFERENCES session(id) ON DELETE SET NULL,
    schema_version     INTEGER NOT NULL DEFAULT 1,
    filename           TEXT NOT NULL,
    category           TEXT NOT NULL,
    extension          TEXT NOT NULL,
    file_path          TEXT NOT NULL,
    thumbnail_url      TEXT,
    size_bytes         INTEGER NOT NULL,
    display_size_bytes INTEGER,
    width              INTEGER,
    height             INTEGER,
    display_width      INTEGER,
    display_height     INTEGER,
    bounds_south       REAL,
    bounds_west        REAL,
    bounds_north       REAL,
    bounds_east        REAL,
    aspect_ratio       REAL,
    warnings           TEXT,
    technical_metadata TEXT,
    imported_at        TEXT NOT NULL,
    updated_at         TEXT
)";

pub const IMPORT_JOB_TABLE_DDL: &str = "CREATE TABLE IF NOT EXISTS import_job (
    job_id           TEXT PRIMARY KEY,
    status           TEXT NOT NULL,
    stage            TEXT NOT NULL,
    progress_percent REAL NOT NULL DEFAULT 0.0,
    message          TEXT NOT NULL,
    error            TEXT,
    result_image_id  TEXT REFERENCES ortho_image(id) ON DELETE SET NULL,
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL
)";

const INDEX_DDLS: &[&str] = &[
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
    "CREATE INDEX IF NOT EXISTS idx_ortho_image_project_id ON ortho_image(project_id)",
    "CREATE INDEX IF NOT EXISTS idx_ortho_image_session_id ON ortho_image(session_id)",
    "CREATE INDEX IF NOT EXISTS idx_ortho_image_imported_at ON ortho_image(imported_at DESC)",
    "CREATE INDEX IF NOT EXISTS idx_import_job_status ON import_job(status)",
    "CREATE INDEX IF NOT EXISTS idx_import_job_updated_at ON import_job(updated_at DESC)",
];

#[derive(QueryableByName)]
struct PragmaColumnName {
    #[diesel(sql_type = Text)]
    name: String,
}

// ── Schema Migration ─────────────────────────────────────────────────────────

/// Memastikan kolom `calculated_area_sq_m` dan `calculated_length_m` tersedia pada tabel `annotation`.
fn ensure_annotation_metric_columns(conn: &mut SqliteConnection) -> QueryResult<()> {
    let cols: Vec<String> = diesel::sql_query("PRAGMA table_info(annotation)")
        .load::<PragmaColumnName>(conn)?
        .into_iter()
        .map(|row| row.name)
        .collect();

    if !cols.iter().any(|c| c == "calculated_area_sq_m") {
        conn.batch_execute("ALTER TABLE annotation ADD COLUMN calculated_area_sq_m REAL")?;
    }
    if !cols.iter().any(|c| c == "calculated_length_m") {
        conn.batch_execute("ALTER TABLE annotation ADD COLUMN calculated_length_m REAL")?;
    }
    Ok(())
}

/// Mengisi ulang kolom metrik geodesik (`calculated_area_sq_m`, `calculated_length_m`)
/// untuk baris anotasi lama di SQLite yang masih bernilai `NULL`.
pub fn backfill_annotation_metrics(conn: &mut SqliteConnection) -> QueryResult<usize> {
    let pending: Vec<(String, String)> = annotation::table
        .select((annotation::id, annotation::geometry))
        .filter(
            annotation::calculated_area_sq_m
                .is_null()
                .and(annotation::calculated_length_m.is_null()),
        )
        .load(conn)?;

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
            diesel::update(annotation::table.filter(annotation::id.eq(&id)))
                .set((
                    annotation::calculated_area_sq_m.eq(area),
                    annotation::calculated_length_m.eq(length),
                ))
                .execute(conn)?;
            updated += 1;
        }
    }
    Ok(updated)
}

/// Menginisialisasi skema relasional Modul 03 (tabel, indeks, kolom aditif, dan backfill metrik).
pub fn migrate_map_schema(conn: &mut SqliteConnection) -> QueryResult<()> {
    for ddl in [
        AOI_TABLE_DDL,
        ANNOTATION_TABLE_DDL,
        LAYER_TABLE_DDL,
        PHOTO_TABLE_DDL,
        SP_RESULT_TABLE_DDL,
        SP_RESULT_FEATURE_TABLE_DDL,
        ORTHO_IMAGE_TABLE_DDL,
        IMPORT_JOB_TABLE_DDL,
    ] {
        conn.batch_execute(ddl)?;
    }

    ensure_annotation_metric_columns(conn)?;
    let _ = backfill_annotation_metrics(conn)?;

    for ddl in INDEX_DDLS {
        conn.batch_execute(ddl)?;
    }

    Ok(())
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::module_03::db_io::open_in_memory_orm_db;

    #[test]
    fn test_migrate_map_schema_is_idempotent() {
        let mut conn = open_in_memory_orm_db();
        assert!(migrate_map_schema(&mut conn).is_ok());
    }

    #[test]
    fn test_backfill_annotation_metrics_populates_null_rows() {
        let mut conn = open_in_memory_orm_db();

        let line_geom =
            r#"{"type":"LineString","coordinates":[[116.833,-1.270],[116.835,-1.270]]}"#;
        let poly_geom = r#"{"type":"Polygon","coordinates":[[[116.833,-1.270],[116.834,-1.270],[116.834,-1.271],[116.833,-1.271],[116.833,-1.270]]]}"#;
        let point_geom = r#"{"type":"Point","coordinates":[116.833,-1.270]}"#;

        for (id, geom) in [
            ("old_line", line_geom),
            ("old_poly", poly_geom),
            ("old_point", point_geom),
        ] {
            diesel::insert_into(annotation::table)
                .values((
                    annotation::id.eq(id),
                    annotation::schema_version.eq(1),
                    annotation::text.eq("legacy"),
                    annotation::geometry.eq(geom),
                    annotation::calculated_area_sq_m.eq(None::<f64>),
                    annotation::calculated_length_m.eq(None::<f64>),
                    annotation::created_at.eq("2026-11-01T00:00:00Z"),
                    annotation::updated_at.eq("2026-11-01T00:00:00Z"),
                ))
                .execute(&mut conn)
                .expect("insert legacy annotation");
        }

        let updated = backfill_annotation_metrics(&mut conn).expect("backfill");
        assert_eq!(updated, 2);

        let (line_area, line_len): (Option<f64>, Option<f64>) = annotation::table
            .filter(annotation::id.eq("old_line"))
            .select((
                annotation::calculated_area_sq_m,
                annotation::calculated_length_m,
            ))
            .first(&mut conn)
            .expect("query line");
        assert_eq!(line_area, None);
        assert!(line_len.expect("line len") > 200.0);

        let (poly_area, poly_len): (Option<f64>, Option<f64>) = annotation::table
            .filter(annotation::id.eq("old_poly"))
            .select((
                annotation::calculated_area_sq_m,
                annotation::calculated_length_m,
            ))
            .first(&mut conn)
            .expect("query poly");
        assert!(poly_area.expect("poly area") > 0.0);
        assert!(poly_len.expect("poly perim") > 0.0);

        let updated_again = backfill_annotation_metrics(&mut conn).expect("re-backfill");
        assert_eq!(updated_again, 0);
    }
}
