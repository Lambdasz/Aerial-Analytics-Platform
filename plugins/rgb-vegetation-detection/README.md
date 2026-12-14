# RGB Vegetation Detection

Plugin for the Aerial Analytics Platform, written in Rust in a functional style (pure calculation
functions, `Result`-based errors, side effects only at the I/O edges). It follows the plugin
contract in `plugins/template` and supports the ExG / ExR / VARI vegetation indices.

## Install

1. Build and pack the plugin from the repository root: `npm run plugins:build && npm run plugins:pack`.
2. Open the **Plugin Manager** in the app and install
   `plugins/dist/rgb-vegetation-detection-1.2.1-<os>-<arch>.zip`.
3. Run the health check in the Plugin Manager before the first analysis.

## Structure and analysis flow

| File                                    | Responsibility                                                                                                                                                                                                                                                                                      |
| --------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `plugin.yaml`                           | Plugin contract with Module 2, plus sample payload and result.                                                                                                                                                                                                                                      |
| `src/main.rs` and `src/cli.rs`          | Read the CLI flags and pass `--input` and `--output` to the controller.                                                                                                                                                                                                                             |
| `src/controller.rs`                     | Read the payload, call the calculation and I/O functions, write the YAML result.                                                                                                                                                                                                                    |
| `src/payload.rs`                        | Read parameters and metadata from the payload. The bounds order is `image_bounds`, AOI, `metadata.bounds` (the app footprint), then GPS and GSD; the geometry comes from the shared `aap-geo` crate (`crates/aap-geo`). GSD comes from `metadata.gsd_m` (computed by Module 1), else from altitude. |
| `src/domain/analysis.rs`                | Compute the ExG, ExR or VARI index, threshold it into a mask, compute statistics and build the overlay.                                                                                                                                                                                             |
| `src/domain/geometry.rs`                | Compute the polygon bounds, or the photo bounds, from GPS and GSD.                                                                                                                                                                                                                                  |
| `src/io/image_io.rs`                    | Open a JPEG, PNG or TIFF and save the mask and overlay as PNG.                                                                                                                                                                                                                                      |
| `src/contract_check.rs`                 | Pure input checks copied identically into each RGB plugin: payload parameters against the embedded `plugin.yaml`, and rejection of JPEGs whose picture is incomplete. Called by `payload.rs` and `io/image_io.rs`.                                                                                  |
| `src/domain/models.rs` and `src/lib.rs` | Define the image, statistics and error types, then export the functions both binaries use.                                                                                                                                                                                                          |
| `src/io/health.rs`                      | Read the plugin identity and build the `--healthcheck` response.                                                                                                                                                                                                                                    |
| `src/bin/experiment.rs`                 | Test the mask over one folder of images with the same `detect_vegetation` the controller uses.                                                                                                                                                                                                      |

```text
main(--input, --output) → run_analysis → AnalysisRequest → load_image
  → detect_vegetation → count_green_pixels / analyze_green_pixels
  → generate_mask_artifact / visualize_detection / save_rgb_artifact
  → bounds → result.yaml
```

- **Input and output.** `run_analysis` takes the payload and result paths. `detect_vegetation` takes
  `&RgbArray`, the method name and a threshold, then returns `Result<Vec<u8>>`. The mask holds `0/1`
  during analysis and is written as a PNG with `0/255`. The `green_coverage` metric is the number of
  vegetation pixels. Green statistics cover the whole image.
- **Borrowing and lifetime.** `AnalysisRequest<'a>` borrows data from the controller's
  `serde_json::Value`. Rust keeps the request alive while that JSON is alive. The analysis reads the
  image and the mask through `&RgbArray` and `&[u8]`. When the experiment reads a PNG mask,
  `into_raw()` moves the image buffer instead of copying it.
- **Pure functions, side effects and derives.** The calculation uses `map`, `fold` and `collect`
  without shared mutable state. File I/O lives in the controller, `image_io` and the manifest read.
  `#[derive]` sits on the types that need it. `Copy` keeps the small method enum cheap for workers.
- **Rayon.** The index, threshold, mask, overlay, pixel count and green-channel statistics use
  parallel iterators. Statistics are computed per block and merged in image order, so results stay
  stable when the number of threads changes.

## Build

```bash
npm run plugins:build
```

The script builds every plugin and copies each binary to the path in its `plugin.yaml`
(`runtime.entrypoint`, usually `bin/main`). To build this crate by hand, run from the repository
root:

```bash
cargo build --release --manifest-path plugins/rgb-vegetation-detection/Cargo.toml
mkdir -p plugins/rgb-vegetation-detection/bin
cp plugins/rgb-vegetation-detection/target/release/main plugins/rgb-vegetation-detection/bin/
```

## Plugin contract

1. `./plugins/rgb-vegetation-detection/bin/main --healthcheck` prints healthy or unhealthy JSON and
   exits 0 or 1.
2. `./plugins/rgb-vegetation-detection/bin/main --input <payload.yaml> --output <result.yaml>` runs
   the analysis, prints a completion line to stdout, and writes the YAML result. On error it writes
   `status: "failure"` and exits 1.

## Test locally

Run from the repository root:

```bash
cargo test --manifest-path plugins/rgb-vegetation-detection/Cargo.toml

./plugins/rgb-vegetation-detection/bin/main --healthcheck

./plugins/rgb-vegetation-detection/bin/main \
  --input /tmp/payload.yaml \
  --output /tmp/test_result.yaml
```
