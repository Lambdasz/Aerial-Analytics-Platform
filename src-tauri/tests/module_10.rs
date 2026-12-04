//! Separated unit and integration test suite for Module 10 (Simple Temporal Change Analysis).

#[path = "module_10/common/mod.rs"]
mod common;

#[path = "module_10/analysis_unit_tests.rs"]
mod analysis_unit_tests;

#[path = "module_10/tree_count_tests.rs"]
mod tree_count_tests;

#[path = "module_10/comparison_tests.rs"]
mod comparison_tests;

#[path = "module_10/integration_tests.rs"]
mod integration_tests;
