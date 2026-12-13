//! Module 5 - Vegetation Coverage Analytics Plugin
//!
//! Usage:
//!     main --healthcheck
//!     main --input payload.yaml --output result.yaml

use std::process::ExitCode;

use vegetation_coverage::{healthcheck_info, run_analysis};

const HELP: &str = "\
Module 5 - Vegetation Coverage Analytics Plugin

Usage:
    main --healthcheck                          Verify the plugin can run
    main --input <payload.yaml> --output <result.yaml>
                                                Plugin mode";

/// Value following a flag in the argument list.
fn flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--healthcheck") {
        println!("{}", healthcheck_info().await);
        return ExitCode::SUCCESS;
    }

    match (flag_value(&args, "--input"), flag_value(&args, "--output")) {
        (Some(input), Some(output)) => ExitCode::from(run_analysis(input, output).await as u8),
        _ => {
            println!("{HELP}");
            ExitCode::FAILURE
        }
    }
}
