#![deny(clippy::too_many_arguments)]
#![deny(clippy::correctness)]
#![deny(missing_docs)]
#![warn(clippy::perf)]

//! Entrypoint CLI resmi plugin Module 6 pada kontrak orchestrator Module 2 (*YAML Payload/Result*).
//!
//! Mendukung mode:
//! - `main --healthcheck` — memverifikasi ketersediaan manifest YAML dan dependensi Rust.
//! - `main --input <payload.yaml> --output <result.yaml>` — menjalankan analisis lengkap.

use std::process::ExitCode;

use vegetation_condition::controllers::{
    healthcheck_info, parse_main_cli, run_analysis, MainCliAction,
};

const HELP: &str = "\
Module 6 - RGB Vegetation Condition Analysis Plugin (Pure Functional MVC Rust)

Usage:
    main --healthcheck                          Verify plugin readiness and dependencies
    main --input <payload.yaml> --output <result.yaml>
                                                Run condition analysis from YAML payload";

/// Titik masuk eksekusi biner plugin `main`.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match parse_main_cli(&args) {
        MainCliAction::Healthcheck => {
            println!("{}", healthcheck_info());
            ExitCode::SUCCESS
        }
        MainCliAction::Execute { input, output } => {
            ExitCode::from(run_analysis(&input, &output) as u8)
        }
        MainCliAction::Help => {
            println!("{HELP}");
            ExitCode::FAILURE
        }
    }
}
