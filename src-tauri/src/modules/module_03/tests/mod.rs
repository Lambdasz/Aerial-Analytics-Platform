//! Unit tests dan helper bersama untuk komponen root Modul 03 (`db_io`, `ipc_handler`, `schema`).

pub(crate) mod test_db;

mod db_io_tests;
mod ipc_handler_tests;
mod schema_tests;

pub(crate) use test_db::{ensure_test_global_orm_db, open_in_memory_orm_db};
