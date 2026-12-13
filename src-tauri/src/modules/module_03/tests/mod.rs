//! Unit tests and shared helpers for Module 03 root components (`db_io`, `ipc_handler`, `schema`, `session_scope_logic`).

pub(crate) mod test_db;

mod db_io_tests;
mod ipc_handler_tests;
mod schema_tests;
mod session_scope_logic_tests;

pub(crate) use test_db::open_in_memory_orm_db;
