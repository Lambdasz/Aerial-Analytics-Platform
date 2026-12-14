//! Aggregator and re-export module for the Map Layer Management submodule.
//!
//! Registered submodules:
//! - `layer_ipc_cmd`: Tauri Command endpoints for reading and persisting layer configurations.
//! - `layer_orm_struct`: Diesel ORM row struct for the SQLite `layer` table.
//! - `layer_state_logic`: Pure logic for validation, opacity clamping, orphan session filtering, and layer sorting.
//! - `layer_state_struct`: `LayerState` data structure definition.
//! - `layer_storage_io`: Diesel ORM SQLite persistence service for layer configurations.

pub mod layer_ipc_cmd;
pub mod layer_orm_struct;
pub mod layer_state_logic;
pub mod layer_state_struct;
pub mod layer_storage_io;

#[cfg(test)]
mod tests;

// Internal backward-compatibility aliases
pub use layer_ipc_cmd as commands;
pub use layer_state_struct as types;
pub use layer_storage_io as store;
