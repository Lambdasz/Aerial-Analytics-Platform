# RGB Vegetation Condition Analysis

Pure Functional Rust plugin (`vegetation-condition-analysis`) for the **Aerial Analytics
Platform**. Evaluates visible vegetation condition from standard drone RGB imagery (no NIR/multispectral sensor required), directly integrated with **Module 4 (`rgb-vegetation-detection` / `rgb_vegetation`)** and compliant with the unified **`plugin.yaml`** contract of Module 2.

## Install

1. Build and pack the plugin from the repository root: `npm run plugins:build && npm run plugins:pack`.
2. Open the **Plugin Manager** in the app and install
   `plugins/dist/vegetation-condition-analysis-1.2.1-<os>-<arch>.zip`.
3. Run the health check before the first analysis.

## Architecture (MVC + Domain + Utils, Functional Core / Imperative Shell)

- `src/models/` — Immutable constants, `PluginError` (`thiserror`), domain value objects (`NormalizedRgb`, `BinaryMask`, `ConditionClass`), spatial types, and zero-derive borrow-context wrappers + pure `.fold()` accumulators (`VariAccumulator`, `SpectralMean/VarianceAccumulator`, `ConditionAccumulator`, `PlotAccumulator`).
- `src/utils/` — Shared pure math (`round6`, `safe_percentage`, `sortable_f64_key`), `RGB <-> HSL` / spectral pixel formulas (`VARI`, `RBVI`, `ExG`), and YAML/JSON parameter parsers.
- `src/domain/` — Pure functional algorithms (M6.0–M6.7): Module 4 `rgb_vegetation` adapter (`auto`, `module4`, `file`), continuous VARI grid, RGB/HSL canopy statistics, 3-tier classification, chlorosis/yellowing, necrosis/browning, GSD via Module 4, bounds in the shared order (`image_bounds`, AOI, `metadata.bounds`, GPS + GSD) and ray-casting from the shared `aap-geo` crate (`crates/aap-geo`), zonation grid, plot ranking, and end-to-end `analyze_vegetation_scene`.
- `src/views/` — Pure presentation projections without disk I/O: YAML `result` & `PROGRESS:` formatters, GeoJSON `FeatureCollection` builders, RGBA mask/map projectors, and 2×3 comparative PNG renderer.
- `src/controllers/` — CLI argument parsing (`cli_controller`), Module 2 YAML execution + stdout progress streaming (`plugin_controller`), and thin filesystem I/O boundary (`io_adapter`).
- `tests/` — Dedicated unit & YAML contract integration tests outside `src/` (`0 mut`, arity `<= 2`).

## Files

| Path                    | Purpose                                                                                                                                                                                                                                                        |
| :---------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `plugin.yaml`           | Unified Module 2 contract: identity, runtime (`bin/main`), `--healthcheck`, parameters (`auto`/`module4`/`file`), 22 metrics, 5 artifacts                                                                                                                      |
| `Cargo.toml`            | Rust crate linking `../rgb-vegetation-detection`, `image`, `serde`, `serde_yaml`, `serde_json`, `thiserror`                                                                                                                                                    |
| `clippy.toml`           | Enforces fixed parameter arity (`too-many-arguments-threshold = 2`)                                                                                                                                                                                            |
| `rustfmt.toml`          | Rust formatting rules (`edition = "2021"`, `max_width = 100`)                                                                                                                                                                                                  |
| `src/`                  | MVC Pure Functional library + binaries (`main`, `experiment`)                                                                                                                                                                                                  |
| `src/contract_check.rs` | Pure input checks shared by the RGB plugins (identical copy in each): payload parameters against the embedded `plugin.yaml`, and rejection of JPEGs whose picture is incomplete (Module 6 loads images through Module 4's `load_image`, which runs that check) |
| `tests/`                | Standalone unit and YAML contract integration test suite                                                                                                                                                                                                       |

## Build

```bash
npm run plugins:build
```

The script builds every plugin and copies each binary to the path in its `plugin.yaml`
(`runtime.entrypoint`). To build this crate by hand, run from the repository root:

```bash
cargo build --release --manifest-path plugins/vegetation_condition_analysis/Cargo.toml
mkdir -p plugins/vegetation_condition_analysis/bin
cp plugins/vegetation_condition_analysis/target/release/main plugins/vegetation_condition_analysis/bin/
```

## CLI Usage

```powershell
# Module 2 healthcheck & execution mode (YAML payload -> YAML result)
.\plugins\vegetation_condition_analysis\bin\main.exe --healthcheck
.\plugins\vegetation_condition_analysis\bin\main.exe --input payload.yaml --output result.yaml

# Optional batch experiment runner (2x3 panels, RGBA masks, & summary CSV)
cargo run --release --manifest-path plugins/vegetation_condition_analysis/Cargo.toml --bin experiment -- --images ..\Module-6-Experiment\assets --out "$env:TEMP\m6_out"
```

## Verification & Tests

```powershell
cargo fmt --manifest-path plugins/vegetation_condition_analysis/Cargo.toml --check
cargo clippy --manifest-path plugins/vegetation_condition_analysis/Cargo.toml --all-targets -- -D warnings -D clippy::too_many_arguments
cargo test --manifest-path plugins/vegetation_condition_analysis/Cargo.toml
```
