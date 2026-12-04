//! Module 10 — Simple Temporal Change Analysis.
//!
//! Modular architecture separating pure domain analysis (`analysis`), shared models
//! (`models`), SQLite persistence (`repositories`), business orchestration (`services`),
//! cross-module contracts (`functions`), and thin command entry points (`commands`).

pub mod analysis;
pub mod commands;
pub mod errors;
pub mod functions;
pub mod models;
pub mod repositories;
pub mod services;

pub use analysis::coverage;
pub use analysis::observations;
pub use analysis::spatial_change;
pub use analysis::visualization;
pub use repositories::comparison_repository as comparisons;
