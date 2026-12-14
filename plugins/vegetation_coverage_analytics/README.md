# Vegetation Coverage Analytics

Plugin for the Aerial Analytics Platform. Given a vegetation mask — either
derived from the input image with an RGB index (like the Module 4 plugin) or
read from a mask file the Module 4 run produced — it quantifies how much of the
area is covered by vegetation, classifies that coverage, splits the image into a
zonation grid, and compares coverage between plots.

Written in Rust with pure calculation functions and `Result`-based errors; I/O
is confined to the file-reading and artifact-writing edges.

## Install

1. Build and pack the plugin from the repository root: `npm run plugins:build && npm run plugins:pack`.
2. Open the **Plugin Manager** in the app and install
   `plugins/dist/vegetation-coverage-analytics-1.2.3-<os>-<arch>.zip`.
3. Run the health check before the first analysis.

## Files

| File                    | Purpose                                                                                                                                                                         |
| :---------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `plugin.yaml`           | Unified contract: plugin identity, binary runtime (`bin/main`), timeout, parameters, input rules, metrics/artifacts, and sample payload/result fixtures                         |
| `Cargo.toml`            | Rust package (binary `main`)                                                                                                                                                    |
| `src/lib.rs`            | Pure pipeline (index, threshold, coverage, zonation, plots, GeoJSON) plus I/O edges                                                                                             |
| `src/contract_check.rs` | Pure input checks shared by the RGB plugins (identical copy in each): payload parameters against the embedded `plugin.yaml`, and rejection of JPEGs whose picture is incomplete |
| `src/main.rs`           | Entrypoint (`--healthcheck`, `--input`/`--output`)                                                                                                                              |

## Build

```bash
npm run plugins:build
```

The script builds every plugin and copies each binary to the path in its `plugin.yaml`
(`runtime.entrypoint`). To build this crate by hand, run from the repository root:

```bash
cargo build --release --manifest-path plugins/vegetation_coverage_analytics/Cargo.toml
mkdir -p plugins/vegetation_coverage_analytics/bin
cp plugins/vegetation_coverage_analytics/target/release/main plugins/vegetation_coverage_analytics/bin/
```

## Plugin contract

1. `./plugins/vegetation_coverage_analytics/bin/main --healthcheck` prints a healthy JSON and exits 0.
2. `./plugins/vegetation_coverage_analytics/bin/main --input <payload.yaml> --output <result.yaml>` runs the analysis, prints a completion line, and writes the YAML result file. On error it writes `status: "failure"` and exits 1.

## Pipeline

1. **Mask acquisition** — `mask_source = "auto"` (default) computes ExG/ExR/VARI and thresholds it (threshold defaults per index); `mask_source = "file"` reads a Module 4 vegetation mask PNG (`mask_path`), white pixels = vegetation. When `mask_source` is omitted, `"file"` is selected if `mask_path` is provided, otherwise `"auto"`.
2. **Georeferencing** — GSD comes from the `gsd_m` parameter, else the app's per-image `target.metadata.gsd_m` (computed once by Module 1 at import). Image bounds follow the order every plugin shares (`aap_geo::resolve_photo_bounds` in `crates/aap-geo`): the `image_bounds` parameter, the AOI, the app's `target.metadata.bounds` (Module 1's footprint, skipped when a `gsd_m` parameter changes the scale), else the GPS point plus GSD. Without a GSD the run still reports percentages, with a `warning` status and no area metrics.
3. **Coverage** — counts vegetation pixels over the whole mask, or only inside the AOI.
4. **Classification** — `low` when coverage is at or below `low_threshold`, `medium` up to `medium_threshold`, otherwise `high`.
5. **Zonation** — `grid_size × grid_size` cells with integer boundaries (`grid_size = 0` defaults to `1×1` when an AOI is supplied and `4×4` for whole photos), written as a GeoJSON polygon layer with per-cell coverage, ground area (`m²`), and class; when an AOI is supplied, empty cells are omitted and intersecting cells are clipped to the AOI polygon.
6. **Plots** — each `plots` entry (`{"plot_id": "...", "polygon": [[lon, lat], ...]}`) is rasterized by pixel center with a ray-casting test, and coverage/area/class are reported per plot; `compare_plots` then returns the average, the highest and lowest plot, and a full ranking.
7. **Artifacts** — `coverage_zonation` (GeoJSON), `plot_coverage` (GeoJSON, when plots are supplied) and `vegetation_mask` (RGBA PNG echo of the mask used, transparent outside the AOI when supplied), each with georeferenced bounds when available.

## Tests

```bash
cargo test --manifest-path plugins/vegetation_coverage_analytics/Cargo.toml
```

## Documentation (Rustdoc)

Generate and open the Module 5 crate documentation locally:

```bash
cargo doc --manifest-path plugins/vegetation_coverage_analytics/Cargo.toml --no-deps --document-private-items --open
```

- `--no-deps` skips external dependency crates for faster builds.
- `--document-private-items` includes private helpers, structs, and internal details alongside the public API.
- Output is written to `plugins/vegetation_coverage_analytics/target/doc/vegetation_coverage/index.html`.

## References

- **Excess Green (ExG)**: Woebbecke, D. M., Meyer, G. E., Von Bargen, K., & Mortensen, D. A. (1995). Color indices for weed identification under various soil, residue, and lighting conditions. _Transactions of the ASAE_, 38(1), 259–269.
- **Excess Red (ExR)**: Meyer, G. E., Hindman, T. W., & Laksmi, K. (1998). Machine vision detection parameters for plant species identification. _Precision Agriculture and Biological Quality_ (Proc. SPIE 3543); Meyer, G. E., & Neto, J. C. (2008). Verification of color vegetation indices for automated crop imaging applications. _Computers and Electronics in Agriculture_, 63(2), 282–293.
- **Visible Atmospherically Resistant Index (VARI)**: Gitelson, A. A., Kaufman, Y. J., Stark, R., & Rundquist, D. (2002). Novel algorithms for remote estimation of vegetation fraction. _Remote Sensing of Environment_, 80(1), 76–87.
- **Polygon Clipping**: Sutherland, I. E., & Hodgman, G. W. (1974). Reentrant polygon clipping. _Communications of the ACM_, 17(1), 32–42.
- **Geospatial Frame (WGS 84 / Equirectangular)**: NIMA Technical Report TR8350.2 (_Department of Defense World Geodetic System 1984_); Snyder, J. P. (1987). _Map Projections — A Working Manual_ (USGS Professional Paper 1395).
