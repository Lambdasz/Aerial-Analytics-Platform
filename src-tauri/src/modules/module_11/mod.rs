//! Module 11 — dashboard and result export (P1–P5 scope).
//!
//! Read-only aggregation for the analytics dashboard plus file exports for GIS
//! and statistical use, split into a functional core and an imperative shell:
//!
//! - Pure core: [`models`], [`transform`], [`export_format`], [`report_render`],
//!   [`report_text`] (report wording per UI language).
//! - Impure shell: [`repository`] (database reads), [`io`] (clock and files),
//!   and the thin pipelines [`dashboard`], [`exports`], [`report`].

pub mod dashboard;
pub mod export_format;
pub mod exports;
pub mod io;
pub mod models;
pub mod report;
pub mod report_render;
pub mod report_text;
pub mod repository;
pub mod transform;

pub use dashboard::{build_project_dashboard, list_plugin_results, ProjectDashboard};
pub use models::Module11Error;

#[cfg(test)]
mod tests;
