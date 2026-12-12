//! Module 7 — Tree Detection & Counting Core Integration (GUI Review, Density, Export & Telemetry).
//!
//! Architecture:
//! - [`models`] — IPC-serializable DTOs for hardware/cache status, tree detection runs,
//!   individual detections, manual review patches, and exports.
//! - [`review_core`] — 100% pure functional core for input validation, tree density
//!   recalculation, WGS84/pixel reprojection, RFC 7946 GeoJSON generation, and CSV formatting.
//! - [`service_io`] — Imperative shell reading/writing SQLite (`plugin_image_result`),
//!   atomic JSON/GeoJSON persistence, overlay re-rendering via the Module 7 binary,
//!   Module 3 Map Explorer layer synchronization, and file export.

pub mod models;
pub mod review_core;
pub mod service_io;

pub use models::*;
