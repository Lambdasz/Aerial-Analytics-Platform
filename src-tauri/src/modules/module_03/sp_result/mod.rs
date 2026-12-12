//! Modul penanganan hasil pengukuran spasial (`sp_result`) Modul 03 berbasis SQLite.

pub mod photo_frame_logic;
pub mod sp_result_constants;
pub mod sp_result_dispatcher_io;
pub mod sp_result_feature_id_logic;
pub mod sp_result_ipc_cmd;
pub mod sp_result_logic;
pub mod sp_result_mapper_logic;
pub mod sp_result_orm_struct;
pub mod sp_result_struct;
pub mod sp_result_validation_logic;
pub mod sqlite_store;
#[cfg(test)]
mod sqlite_store_tests;

// Alias kompatibilitas mundur
pub use sp_result_constants as constants;
pub use sp_result_dispatcher_io as dispatcher;
pub use sp_result_ipc_cmd as commands;
pub use sp_result_logic as pure;
pub use sp_result_struct as types;
pub use sp_result_validation_logic as validation;

pub use sp_result_constants::*;
pub use sp_result_dispatcher_io::*;
pub use sp_result_feature_id_logic::get_feature_id;
pub use sp_result_ipc_cmd::*;
pub use sp_result_logic::*;
pub use sp_result_struct::*;
