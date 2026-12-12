//! Module 7 - Tree Detection & Counting Plugin
//!
//! Usage:
//!     main --healthcheck
//!     main --input payload.yaml --output result.yaml
//!     main --render-overlay plugin_output.json overlay.png

use std::path::Path;
use std::process::ExitCode;

use treedet::shell::{healthcheck, plugin_root, render_overlay_from_output, run};

const HELP: &str = "\
Module 7 - Tree Detection & Counting Plugin

Usage:
    main --healthcheck                                             Verify the plugin can run
    main --input <payload.yaml> --output <result.yaml>             Plugin mode
    main --render-overlay <plugin_output.json> <overlay.png>       Re-render overlay after review";

/// Value following a flag in the argument list.
fn flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--healthcheck") {
        return healthcheck(&plugin_root());
    }

    if let Some(pos) = args.iter().position(|a| a == "--render-overlay") {
        if let (Some(output_json), Some(overlay_png)) = (args.get(pos + 1), args.get(pos + 2)) {
            return render_overlay_from_output(
                &plugin_root(),
                Path::new(output_json),
                Path::new(overlay_png),
            );
        }
    }

    match (flag_value(&args, "--input"), flag_value(&args, "--output")) {
        (Some(input), Some(output)) => run(&plugin_root(), Path::new(input), Path::new(output)),
        _ => {
            println!("{HELP}");
            ExitCode::FAILURE
        }
    }
}
