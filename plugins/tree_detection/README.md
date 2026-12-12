# Tree Detection & Counting (Module 7)

An Aerial Analytics Platform plugin that detects tree crowns in RGB drone imagery, filters them by
confidence, maps each tree to WGS84 coordinates, and counts the trees and computes their density.

- **Plugin ID:** `tree-detection-counting`
- **Category:** `tree_detection`
- **Runtime:** Rust binary (`bin/main`); DeepForest inference runs through a Python bridge
- **Inter-module contract:** [CONTRACT.md](CONTRACT.md) (read this if you work on Module 2, 3, 9, 10, or 11)

The plugin is written in Rust: payload parsing, image preprocessing, canopy filtering,
deduplication, georeferencing, counting, density, the PNG overlay and the result files. Python runs
in one place only, [`bridge/deepforest_bridge.py`](bridge/deepforest_bridge.py), because the
DeepForest RetinaNet model exists only for PyTorch. Without the bridge's packages the `stub`
detector still runs.

## Structure

```text
plugins/tree_detection/
├── plugin.yaml                  # Unified contract (metadata, runtime, parameters, inputs, outputs, examples)
├── config.yaml                  # Overlay style (colours in RGB)
├── Cargo.toml
├── src/                         # The plugin (Rust)
│   ├── main.rs                  # CLI: --healthcheck | --input <payload> --output <result>
│   ├── shell.rs                 # Impure shell: files, clock, progress, exit codes
│   ├── bridge.rs                # Runs bridge/deepforest_bridge.py (the only Python call)
│   └── …                        # Pure modules, one per concern (see src/lib.rs)
├── bridge/deepforest_bridge.py  # DeepForest inference, nothing else
├── requirements.txt             # Python packages for the bridge
├── training/                    # Fetch UAV-VisLoc, label, fine-tune DeepForest (Python, offline)
└── tests/                       # Python tests for training/
```

## Setup

Build the binary and copy it to `bin/` (gitignored), where `plugin.yaml` points:

```powershell
cargo build --release --manifest-path plugins\tree_detection\Cargo.toml
New-Item -ItemType Directory -Force plugins\tree_detection\bin
Copy-Item plugins\tree_detection\target\release\main.exe plugins\tree_detection\bin\main.exe
```

On Linux/macOS copy `target/release/main` to `bin/main`.

For the `deepforest` detector, create the bridge's virtual environment at
`plugins/tree_detection/.venv`. The binary uses it automatically and otherwise falls back to
`python` (Windows) or `python3` on `PATH`:

```powershell
py -3.10 -m venv plugins\tree_detection\.venv
& plugins\tree_detection\.venv\Scripts\Activate.ps1
pip install -r plugins\tree_detection\requirements.txt
```

The model weights are not shipped with the plugin. `plugin.yaml` lists them under `assets:` (the
DeepForest tree-crown model, about 129 MB, and the ResNet-50 backbone torchvision loads while
building it, about 103 MB, each pinned by URL, SHA-256 and size). Download them once from the
Plugin Manager: the app keeps them in `<app-data-dir>/plugin_assets/tree-detection-counting/` and
passes that folder to every run in `AAP_PLUGIN_ASSETS_DIR`, so reinstalling or rebuilding the plugin
keeps them, and runs never reach the network. Outside the app (CLI, source checkout), put the same
files under `plugins/tree_detection/models/` (gitignored) at the `path` each asset names, or set
`AAP_PLUGIN_ASSETS_DIR` to a folder that holds them. Where the files are looked up is in
[`src/assets.rs`](src/assets.rs).

## Running

```bash
# Healthcheck (Module 2 calls this before showing the plugin as active)
plugins/tree_detection/bin/main --healthcheck

# Analysis (YAML payload in -> YAML result + PNG overlay + GeoJSON out)
plugins/tree_detection/bin/main --input <payload.yaml> --output <result.yaml>
```

The healthcheck reports `healthy` when `plugin.yaml` and `config.yaml` are usable, and lists under
`python_bridge` which interpreter it found and whether `numpy`, `torch` and `deepforest` are
installed (`deepforest_ready`) and whether the weights are downloaded (`weights_ready`, with the
missing files in `weights_missing`). Either one missing makes the plugin `unhealthy`.

A failing run (missing image, broken GeoJSON, DeepForest not installed, and so on) still writes
`result.yaml` with `status: failure` and the reason in `error`, then exits with code 1.

## Detectors

| `detector`   | Requires                                                             | When to use                                               |
| :----------- | :------------------------------------------------------------------- | :-------------------------------------------------------- |
| `deepforest` | bridge packages, downloaded weights (`assets:`); optional `.pt` file | default; pre-trained RGB tree-crown detection (RetinaNet) |
| `stub`       | -                                                                    | pipeline checks without the model; reports a `warning`    |

`deepforest` rescales the photo toward the model's 10 cm/px training resolution (from `gsd_m` in
the metadata, or the `gsd_cm` parameter), enhances contrast (CLAHE), and runs a four-level scale
pyramid with flipped views. Model boxes are mapped back to the photo, checked against the original
pixels (rejecting roofs, grass, bare soil and shadows), and deduplicated.

### Bridge protocol

Rust writes each view as raw RGB8 into a temporary folder, sends the list as JSON on the script's
stdin, and reads one JSON line of boxes per view from its stdout. The script's stderr (model logs)
passes through. The script is a child of the plugin process, so Module 2's timeout covers it.
The exact format is in the docstring of `bridge/deepforest_bridge.py`.

## Tests

```bash
cargo test --manifest-path plugins/tree_detection/Cargo.toml   # plugin (no Python needed)
cd plugins/tree_detection && python -m unittest discover -s tests -v   # training tools
```

The Rust tests cover all eight features, payload validation, the augmentation plan and box mapping,
canopy checks, CLAHE, the overlay, the M9/M10 connectors, and end-to-end runs of the CLI (stub
success, corrupt payload, missing image). Detection is tested with a fake model function, so no
Python is needed.

## Contract validation

`plugin.yaml` conforms to `schemas/plugin.schema.yaml`, and the runtime `--input`/`--output` files
conform to `schemas/execution_payload.schema.yaml` and `schemas/execution_result.schema.yaml`
(validated by Module 2 in `cargo test --manifest-path src-tauri/Cargo.toml`).

## Design (functional programming)

- **Pure core, impure shell.** Every module except `shell` and `bridge` is pure: values in, values
  out, no files, no clock. `shell` reads and writes files, emits progress and picks the exit code.
- **The model is a function argument.** `detect_trees` takes `predict` (views in, boxes out); the
  shell passes the Python bridge, tests pass a closure. No mocks, no globals.
- **Immutable values.** Domain types are plain data; functions return new values. Where a fold
  accumulates (deduplication) or a renderer paints, it owns the value it changes and returns it.
- **Composition.** Deduplication is two folds; the overlay is a pipeline of canvas steps
  (`with_aoi` → `tinted` → `with_boxes` → `with_summary`); `analyze` composes Features 2–6 and 8.
- **Time as a parameter.** `analyze` takes the timestamp from the caller, so results are
  reproducible in tests.
- **Errors as values.** Every failure is a `PluginError` in a `Result`; the shell turns it into a
  `failure` result file instead of crashing the host.
