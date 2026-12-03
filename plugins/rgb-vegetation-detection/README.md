# RGB Vegetation Detection (Module 4)

Plugin for the Aerial Analytics Platform, written in Rust in a functional style
(pure calculation functions, `Result`-based errors, side effects only at the I/O edges).
It follows the Module 2 plugin contract (`plugins/template`, `plugins/mock_rust`) and
supports the ExG / ExR / VARI vegetation indices.

## Files

| File                    | Purpose                                                                                                                                                                               |
| :---------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `plugin.yaml`           | Unified contract: plugin identity, binary runtime (`bin/main`), timeout, parameters (`method`, `threshold_value`), input rules, metrics/artifacts, and sample payload/result fixtures |
| `Cargo.toml`            | Rust package (binaries `main` and `experiment`)                                                                                                                                       |
| `src/lib.rs`            | Core pipeline (index, threshold, stats, overlay, bounds, orchestrator)                                                                                                                |
| `src/contract_check.rs` | Pure input checks shared by the RGB plugins (identical copy in each): payload parameters against the embedded `plugin.yaml`, and rejection of truncated JPEGs                         |
| `src/main.rs`           | Entrypoint (`--healthcheck`, `--input`/`--output`)                                                                                                                                    |
| `src/bin/experiment.rs` | Mask experiment tool (outside the plugin contract)                                                                                                                                    |

## Building the Binary

### Linux / macOS

```bash
cargo build --release --manifest-path plugins/rgb-vegetation-detection/Cargo.toml
mkdir -p plugins/rgb-vegetation-detection/bin
cp plugins/rgb-vegetation-detection/target/release/main plugins/rgb-vegetation-detection/bin/
```

### Windows (PowerShell)

```powershell
cargo build --release --manifest-path plugins\rgb-vegetation-detection\Cargo.toml
if (!(Test-Path plugins\rgb-vegetation-detection\bin)) { New-Item -ItemType Directory -Path plugins\rgb-vegetation-detection\bin }
Copy-Item plugins\rgb-vegetation-detection\target\release\main.exe plugins\rgb-vegetation-detection\bin\
```

## Public functions (Module 2 interface)

1. `./plugins/rgb-vegetation-detection/bin/main --healthcheck` prints a healthy/unhealthy JSON and exits 0/1.
2. `./plugins/rgb-vegetation-detection/bin/main --input <payload.yaml> --output <result.yaml>` runs the analysis,
   prints a completion line to stdout, and writes the YAML result file. On error it writes `status: "failure"` and exits 1.

## Test locally

Run from the repository root:

```bash
cargo test --manifest-path plugins/rgb-vegetation-detection/Cargo.toml

./plugins/rgb-vegetation-detection/bin/main --healthcheck

./plugins/rgb-vegetation-detection/bin/main \
  --input /tmp/payload.yaml \
  --output /tmp/test_result.yaml
```
