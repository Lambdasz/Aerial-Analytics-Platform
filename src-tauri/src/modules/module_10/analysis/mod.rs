//! Pure functional core for Module 10 (Simple Temporal Change Analysis).
//!
//! All functions in this module are pure (with thin file-decode edges isolated
//! inside `coverage` and `spatial_change`) and operate without database state.

pub mod coverage;
pub mod land_cover;
pub mod magnitude;
pub mod observations;
pub mod spatial_change;
pub mod tree_count;
pub mod visualization;

pub use coverage::*;
pub use land_cover::*;
pub use magnitude::*;
pub use observations::*;
pub use spatial_change::*;
pub use tree_count::*;
pub use visualization::*;
