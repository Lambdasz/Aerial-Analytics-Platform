//! Module 4 - RGB Vegetation Detection Plugin
//!
//! Cara pakai:
//!     main --healthcheck
//!     main --input payload.yaml --output hasil.yaml

use std::process::ExitCode;

use rgb_vegetation::cli::flag_value;
use rgb_vegetation::{healthcheck_info, run_analysis};

const HELP: &str = "\
Module 4 - RGB Vegetation Detection Plugin

Usage:
    main --healthcheck                          Cek plugin siap jalan
    main --input <payload.yaml> --output <result.yaml>
                                                Mode plugin";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--healthcheck") {
        println!("{}", healthcheck_info());
        return ExitCode::SUCCESS;
    }

    match (flag_value(&args, "--input"), flag_value(&args, "--output")) {
        (Some(input), Some(output)) => ExitCode::from(run_analysis(input, output) as u8),
        _ => {
            println!("{HELP}");
            ExitCode::FAILURE
        }
    }
}
