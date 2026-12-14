//! Unit tests for the Diesel ORM SQLite managed state (`MapStore` in `db_io`).

use diesel::prelude::*;
use diesel::sql_types::{BigInt, Text};

use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::orm_schema::{aoi, import_job};

#[derive(QueryableByName)]
struct ScalarVal {
    #[diesel(sql_type = BigInt)]
    v: i64,
}

#[derive(QueryableByName)]
struct TableNameRow {
    #[diesel(sql_type = Text)]
    name: String,
}

fn insert_sample_aoi(
    conn: &mut SqliteConnection,
    id: &str,
    name: &str,
) -> Result<(), MapControllerError> {
    diesel::insert_into(aoi::table)
        .values((
            aoi::id.eq(id),
            aoi::project_id.eq(None::<&str>),
            aoi::session_id.eq(None::<&str>),
            aoi::name.eq(name),
            aoi::aoi_type.eq(None::<&str>),
            aoi::calculated_area_sq_m.eq(100.0),
            aoi::perimeter_m.eq(40.0),
            aoi::geometry.eq(r#"{"type":"Polygon","coordinates":[]}"#),
            aoi::created_at.eq("2026-01-01T00:00:00Z"),
            aoi::updated_at.eq("2026-01-01T00:00:00Z"),
        ))
        .execute(conn)
        .map(|_| ())
        .map_err(MapControllerError::from)
}

#[test]
fn test_map_store_is_lazy_until_first_query() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let db_path = dir.path().join("lazy_map_store.db");

    let store = MapStore::new(db_path.clone());
    assert!(
        !db_path.exists(),
        "MapStore::new tidak boleh membuka atau membuat file DB sebelum query pertama"
    );

    let (scalar, table_names): (i64, Vec<String>) = store
        .with_connection(|conn| {
            let row: ScalarVal = diesel::sql_query("SELECT 42 AS v")
                .get_result(conn)
                .map_err(MapControllerError::from)?;
            let tables: Vec<TableNameRow> = diesel::sql_query(
                "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
            )
            .load(conn)
            .map_err(MapControllerError::from)?;
            Ok((row.v, tables.into_iter().map(|t| t.name).collect()))
        })
        .expect("lazy open and migration succeeds");

    assert!(
        db_path.exists(),
        "File SQLite harus terbuat setelah query pertama dijalankan"
    );
    assert_eq!(scalar, 42);

    let expected_tables = [
        "annotation",
        "aoi",
        "import_job",
        "layer",
        "ortho_image",
        "sp_result",
        "sp_result_feature",
    ];
    let missing: Vec<&str> = expected_tables
        .iter()
        .copied()
        .filter(|expected| !table_names.iter().any(|actual| actual == expected))
        .collect();
    assert!(
        missing.is_empty(),
        "Tabel skema Modul 03 harus lengkap setelah inisialisasi lazy; hilang: {missing:?}"
    );
}

fn insert_sample_import_job(
    conn: &mut SqliteConnection,
    job_id: &str,
    message: &str,
) -> Result<(), MapControllerError> {
    diesel::insert_into(import_job::table)
        .values((
            import_job::job_id.eq(job_id),
            import_job::status.eq("completed"),
            import_job::stage.eq("done"),
            import_job::progress_percent.eq(100.0),
            import_job::message.eq(message),
            import_job::error.eq(None::<&str>),
            import_job::result_image_id.eq(None::<&str>),
            import_job::created_at.eq("2026-01-01T00:00:00Z"),
            import_job::updated_at.eq("2026-01-01T00:00:00Z"),
        ))
        .execute(conn)
        .map(|_| ())
        .map_err(MapControllerError::from)
}

#[test]
fn test_map_store_instances_are_isolated_in_parallel() {
    let dir = tempfile::tempdir().expect("create temp dir");
    let store_a = MapStore::new(dir.path().join("store_a.db"));
    let store_b = MapStore::new(dir.path().join("store_b.db"));

    store_a
        .with_connection(|conn| insert_sample_import_job(conn, "job-iso-a", "Isolasi A"))
        .expect("insert into store A");

    let count_a: i64 = store_a
        .with_connection(|conn| {
            import_job::table
                .count()
                .get_result(conn)
                .map_err(MapControllerError::from)
        })
        .expect("count store A");
    let count_b: i64 = store_b
        .with_connection(|conn| {
            import_job::table
                .count()
                .get_result(conn)
                .map_err(MapControllerError::from)
        })
        .expect("count store B");

    assert_eq!(count_a, 1);
    assert_eq!(
        count_b, 0,
        "Store B harus terisolasi penuh dari mutasi Store A"
    );
}

#[test]
fn test_map_store_clone_shares_single_connection_across_threads() {
    let store = MapStore::in_memory();
    let worker_store = store.clone();

    std::thread::spawn(move || {
        worker_store
            .with_connection(|conn| insert_sample_aoi(conn, "aoi-thread-1", "Dari Worker"))
            .expect("worker thread insert");
    })
    .join()
    .expect("worker thread join");

    let found_name: Option<String> = store
        .with_connection(|conn| {
            aoi::table
                .filter(aoi::id.eq("aoi-thread-1"))
                .select(aoi::name)
                .first(conn)
                .optional()
                .map_err(MapControllerError::from)
        })
        .expect("main thread read");

    assert_eq!(found_name.as_deref(), Some("Dari Worker"));
}
