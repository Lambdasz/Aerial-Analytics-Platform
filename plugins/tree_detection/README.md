# Tree Detection and Counting

An Aerial Analytics Platform plugin that detects tree crowns in RGB drone imagery, filters them by
confidence, maps each tree to WGS84 coordinates, and counts the trees and computes their density.

- **Plugin ID:** `tree-detection-counting`
- **Category:** `tree_detection`
- **Runtime:** Rust binary (`bin/main`); DeepForest runs through ONNX Runtime, no Python needed
- **Inter-module contract:** [CONTRACT.md](CONTRACT.md) (read this if you work on Module 2, 3, 9, 10, or 11)

## Install

1. Build and pack the plugin from the repository root: `npm run plugins:build && npm run plugins:pack`.
2. Open the **Plugin Manager** in the app and install
   `plugins/dist/tree-detection-counting-1.4.0-<os>-<arch>.zip`.
3. Confirm the model download when the Plugin Manager asks for it.

The plugin is written in Rust: payload parsing, image preprocessing, canopy filtering,
deduplication, georeferencing, counting, density, the PNG overlay and the result files. The
DeepForest RetinaNet runs inside the binary through ONNX Runtime (the `ort` crate, `onnx` cargo
feature, as in Module 8), from a model exported once by
[`training/export_onnx.py`](training/export_onnx.py). Python is only needed to train or export a
model, never to run the plugin. A build without the `onnx` feature still runs the `stub` detector.

## Structure

```text
plugins/tree_detection/
├── plugin.yaml                  # Unified contract (metadata, runtime, parameters, inputs, outputs, examples)
├── config.yaml                  # Overlay style (colours in RGB)
├── Cargo.toml
├── src/                         # The plugin (Rust)
│   ├── main.rs                  # CLI: --healthcheck | --input <payload> --output <result>
│   ├── shell.rs                 # Impure shell: files, clock, progress, exit codes
│   ├── onnx.rs                  # Loads and runs the ONNX model (`onnx` feature)
│   ├── deepforest.rs            # DeepForest's tiling and box merging around the model (pure)
│   └── …                        # Pure modules, one per concern (see src/lib.rs)
├── training/                    # Fetch UAV-VisLoc, label, fine-tune and export DeepForest (Python, offline)
└── tests/                       # Python tests for training/
```

## Setup

`npm run plugins:build` builds the binary with the `onnx` feature (listed in `Cargo.toml` under
`[package.metadata.aap] release-features`) and copies it to `bin/main`, where `plugin.yaml` points.
By hand:

```bash
cargo build --release --features onnx --manifest-path plugins/tree_detection/Cargo.toml
mkdir -p plugins/tree_detection/bin
cp plugins/tree_detection/target/release/main plugins/tree_detection/bin/main
```

The build downloads ONNX Runtime once and links it into the binary, so the plugin needs no Python,
PyTorch or system ONNX Runtime at run time.

The model is not shipped with the plugin. `plugin.yaml` lists it under `assets:`
(`models/deepforest-tree.onnx`, the `weecology/deepforest-tree` RetinaNet exported to ONNX, about
129 MB, pinned by URL, SHA-256 and size). Download it once from the Plugin Manager: the app keeps
it in `<app-data-dir>/plugin_assets/tree-detection-counting/` and passes that folder to every run
in `AAP_PLUGIN_ASSETS_DIR`, so reinstalling or rebuilding the plugin keeps it, and runs never reach
the network. Outside the app (CLI, source checkout), put the file at
`plugins/tree_detection/models/deepforest-tree.onnx` (gitignored), or set `AAP_PLUGIN_ASSETS_DIR`
to a folder that holds `models/deepforest-tree.onnx`. Where the file is looked up is in
[`src/assets.rs`](src/assets.rs). To make the file yourself, see
[Exporting the model](training/README.md#5-export-to-onnx).

## Running

```bash
# Healthcheck (Module 2 calls this before showing the plugin as active)
plugins/tree_detection/bin/main --healthcheck

# Analysis (YAML payload in -> YAML result + PNG overlay + GeoJSON out)
plugins/tree_detection/bin/main --input <payload.yaml> --output <result.yaml>
```

The healthcheck reports `healthy` when `plugin.yaml` and `config.yaml` are usable, the binary was
built with the `onnx` feature (`onnx_runtime_enabled`) and the model is downloaded (`model_found`,
at `model_path`). Either one missing makes the plugin `unhealthy`.

A failing run (missing image, broken GeoJSON, model not downloaded, and so on) still writes
`result.yaml` with `status: failure` and the reason in `error`, then exits with code 1.

## Detectors

| `detector`   | Requires                                                              | When to use                                               |
| :----------- | :-------------------------------------------------------------------- | :-------------------------------------------------------- |
| `deepforest` | `onnx` build, downloaded model (`assets:`); optional own `.onnx` file | default; pre-trained RGB tree-crown detection (RetinaNet) |
| `stub`       | -                                                                     | pipeline checks without the model; reports a `warning`    |

`deepforest` rescales the photo toward the model's 10 cm/px training resolution (from `gsd_m` in
the metadata, or the `gsd_cm` parameter), enhances contrast (CLAHE), and runs a four-level scale
pyramid with flipped views. Model boxes are mapped back to the photo, checked against the original
pixels (rejecting roofs, grass, bare soil and shadows), and deduplicated.

A fine-tuned model goes in `model_path` as an absolute path to an `.onnx` file: train it with
`training/train_deepforest.py`, then export it with `training/export_onnx.py --checkpoint`.

### Inference

The exported graph takes one RGB image (`[1, 3, H, W]`, pixels / 255, any size) and returns
`boxes` and `scores`; DeepForest's own steps inside `model.forward` (ImageNet normalisation, resize
to an 800 px short side, anchor decoding, score threshold 0.1, NMS at 0.05, at most 100 boxes) are
part of the graph. What DeepForest 2.1 does around it is reproduced in
[`src/deepforest.rs`](src/deepforest.rs): tiled views are cut into 400 px windows with 40 % overlap
(the `slidingwindow` grid), window boxes are moved back to the view and truncated to whole pixels,
then merged with NMS at IoU 0.15; whole-frame views are one pass. On drone photos the counts and
boxes match the earlier PyTorch bridge (same tree count, boxes within 0.002 px).

## Tests

```bash
cargo test --manifest-path plugins/tree_detection/Cargo.toml --features onnx   # plugin (no Python needed)
cd plugins/tree_detection && python -m unittest discover -s tests -v   # training tools
```

The Rust tests cover all eight features, payload validation, the augmentation plan and box mapping,
canopy checks, CLAHE, the overlay, the M9/M10 connectors, and end-to-end runs of the CLI (stub
success, corrupt payload, missing image). Detection and tiling are tested with a fake model
function, so the tests need neither the model file nor ONNX Runtime.

## Contract validation

`plugin.yaml` conforms to `schemas/plugin.schema.yaml`, and the runtime `--input`/`--output` files
conform to `schemas/execution_payload.schema.yaml` and `schemas/execution_result.schema.yaml`
(validated by Module 2 in `cargo test --manifest-path src-tauri/Cargo.toml`).

## Design (functional programming)

- **Pure core, impure shell.** Every module except `shell` and `onnx` is pure: values in, values
  out, no files, no clock. `shell` reads and writes files, emits progress and picks the exit code.
- **The model is a function argument.** `detect_trees` takes `predict` (views in, boxes out); the
  shell passes the ONNX model, tests pass a closure. No mocks, no globals.
- **Immutable values.** Domain types are plain data; functions return new values. Where a fold
  accumulates (deduplication) or a renderer paints, it owns the value it changes and returns it.
- **Composition.** Deduplication is two folds; the overlay is a pipeline of canvas steps
  (`with_aoi` → `tinted` → `with_boxes` → `with_summary`); `analyze` composes Features 2–6 and 8.
- **Time as a parameter.** `analyze` takes the timestamp from the caller, so results are
  reproducible in tests.
- **Errors as values.** Every failure is a `PluginError` in a `Result`; the shell turns it into a
  `failure` result file instead of crashing the host.
- **Functional concurrency (Rayon).** CIE L\*a\*b\* conversion, 8×8 CLAHE histogram/interpolation,
  canopy plausibility filtering, and overlay blending run in parallel via `rayon::prelude::*`.

## Academic & Model References

Every mathematical formula, image transform, geospatial projection, detection post-processing step,
and the pretrained model in `src/` is cited inline (`// Ref:`) and archived as open-access PDFs in
`plugins/tree_detection/references/`:

1. **Weinstein et al. (2020)** _(Model origin)_ — _DeepForest: A Python package for RGB deep
   learning tree crown delineation_, Methods in Ecology and Evolution, 11(12), 1743–1751,
   https://doi.org/10.1111/2041-210X.13472 (`onnx.rs` — `weecology/deepforest-tree` RetinaNet
   ResNet-50 FPN, MIT License, https://huggingface.co/weecology/deepforest-tree).
2. **Liu et al. (2022)** — _Accuracy Assessment of a UAV Direct Georeferencing Method and Impact of
   the Configuration of Ground Control Points_, Drones, 6(2), 30,
   https://doi.org/10.3390/drones6020030 (`payload.rs` optical GSD, `location.rs` WGS84
   georeferencing & crown ground area, `geometry.rs` equirectangular Shoelace area, `analysis.rs`
   image footprint).
3. **Gan, Wang, & Iio (2023)** — _Tree Crown Detection and Delineation in a Temperate Deciduous
   Forest from UAV RGB Imagery Using Deep Learning Approaches: Effects of Spatial Resolution and
   Species Characteristics_, Remote Sensing, 15(3), 778, https://doi.org/10.3390/rs15030778
   (`views.rs` 10 cm/px GSD rescaling, `deepforest.rs` 400 px sliding windows & mosaic NMS,
   `canopy.rs` Laplacian texture, `detection.rs` minimum crown size & IoU NMS, `analysis.rs`
   confidence thresholding, counting & stand tree density).
4. **Zheng et al. (2023)** — _A Review of Individual Tree Crown Detection and Delineation from
   Optical Remote Sensing Images_, arXiv:2310.13481, https://arxiv.org/abs/2310.13481
   (`views.rs` multi-scale pyramid, `detection.rs` IoU & fragment containment suppression,
   `canopy.rs` crown aspect-ratio plausibility, `review.rs` human-in-the-loop Detection Review).
5. **Pugh et al. (2024)** — _Yield prediction in a peanut breeding program using remote sensing
   data and machine learning algorithms_, Frontiers in Plant Science, 15, 1339864,
   https://doi.org/10.3389/fpls.2024.1339864 (`imaging.rs` sRGB ↔ CIE L\*a\*b\* D65 & CLAHE
   illumination normalization, `canopy.rs` ExG / HSV foliage & BT.601 luminance, `overlay.rs`
   leafy vs dry crown classification).
6. **arXiv:2503.14273 (2025)** — _Manual Labelling Artificially Inflates Deep Learning-Based
   Segmentation Performance on RGB Images of Closed Canopy: Validation Using TLS_,
   https://arxiv.org/abs/2503.14273 (RGB closed-canopy limitations & human-in-the-loop review).
