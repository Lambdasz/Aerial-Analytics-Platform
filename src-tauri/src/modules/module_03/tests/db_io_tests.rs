//! Unit tests untuk layanan koneksi Diesel ORM SQLite (`db_io`).

use diesel::prelude::*;
use diesel::sql_types::BigInt;

use crate::modules::module_03::db_io::with_global_db_connection;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::tests::ensure_test_global_orm_db;

#[derive(QueryableByName)]
struct ScalarVal {
    #[diesel(sql_type = BigInt)]
    v: i64,
}

#[test]
fn with_global_db_connection_executes_query() {
    ensure_test_global_orm_db();

    let val: i64 = with_global_db_connection(|c| {
        let row: ScalarVal = diesel::sql_query("SELECT 42 AS v")
            .get_result(c)
            .map_err(MapControllerError::from)?;
        Ok(row.v)
    })
    .expect("query succeeds");
    assert_eq!(val, 42);
}
