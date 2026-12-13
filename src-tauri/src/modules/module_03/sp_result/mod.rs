//! Modul penanganan hasil pengukuran spasial (`sp_result`) Modul 03 berbasis SQLite.

pub mod photo_frame_logic;
pub mod sp_result_feature_id_logic;
pub mod sp_result_ipc_cmd;
pub mod sp_result_mapper_logic;
pub mod sp_result_orm_struct;
pub mod sp_result_struct;
pub mod sqlite_store;
#[cfg(test)]
mod tests;

// Alias kompatibilitas mundur
pub use sp_result_ipc_cmd as commands;
pub use sp_result_struct as types;

pub use sp_result_feature_id_logic::get_feature_id;
pub use sp_result_ipc_cmd::*;
pub use sp_result_struct::*;
