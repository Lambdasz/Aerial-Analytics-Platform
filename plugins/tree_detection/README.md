# Tree Detection & Counting (Module 7)

An Aerial Analytics Platform analytics plugin that detects tree crowns in RGB drone imagery,
filters the results by confidence, maps each tree to WGS84 coordinates, and then counts the trees
and computes their density.

- **Plugin ID:** `tree-detection-counting`
- **Category:** `tree_detection`
- **Runtime:** Python >= 3.10
- **Inter-module contract:** [CONTRACT.md](CONTRACT.md) (read this if you work on Module 2, 3, 9, 10, or 11)

> **Status:** `deepforest` (pre-trained RetinaNet for RGB tree crowns) is the default and primary
> detector. It works out of the box with released weights and accepts an optional fine-tuned
> checkpoint via `model_path` (see [training/](training/README.md)). `stub` remains available for
> offline pipeline tests and emits a `warning` status. Each run produces an annotated
> `detection_overlay.png` image (with WGS84 `bounds`), `tree_points.geojson`, and
> `plugin_output.json`. Module defaults and overlay styling live in `config.yaml`.

## Structure

```text
plugins/tree_detection/
├── plugin.yaml              # Unified contract (metadata, runtime, parameters, inputs, outputs, examples)
├── config.yaml              # Module 7 detection & overlay defaults
├── main.py                  # CLI entrypoint (YAML I/O layer / impure shell)
├── requirements.txt
├── CONTRACT.md              # Module 7 contract document for other modules
├── treedet/                 # Core logic (pure functions + PNG overlay renderer)
├── training/                # Fetch UAV-VisLoc, label, fine-tune deepforest
└── tests/                   # Unit & end-to-end tests (unittest)
```

## Setup

Create the plugin virtual environment at `plugins/tree_detection/.venv` so Module 2's
Plugin Manager auto-detects it even when Python is not on `PATH` (`.venv` is ignored by
both `.gitignore` and `.prettierignore`):

```powershell
py -3.10 -m venv plugins\tree_detection\.venv
& plugins\tree_detection\.venv\Scripts\Activate.ps1
pip install -r plugins\tree_detection\requirements.txt
```

On Linux/macOS:
`python3.10 -m venv plugins/tree_detection/.venv && source plugins/tree_detection/.venv/bin/activate && pip install -r plugins/tree_detection/requirements.txt`.

## Running

```bash
# Healthcheck (called by Module 2 before showing the plugin as active)
python plugins/tree_detection/main.py --healthcheck

# Analysis (YAML payload in -> YAML result + PNG overlay + GeoJSON out)
python plugins/tree_detection/main.py --input <payload.yaml> --output <result.yaml>
```

The sample payload in `plugin.yaml` (`examples.payload`) holds a placeholder image path
(`/absolute/path/...`), so running it as-is yields `status: "failure"` with `Image not found`,
demonstrating clean error isolation without crashing the host.

## Detectors

| `detector`   | Requires                                           | When to use                                               |
| :----------- | :------------------------------------------------- | :-------------------------------------------------------- |
| `deepforest` | `deepforest` (brings `torch`); optional `.pt` file | default; pre-trained RGB tree-crown detection (RetinaNet) |
| `stub`       | -                                                  | offline pipeline testing without loading model weights    |

`--healthcheck` checks `torch` and `deepforest` via `importlib.util.find_spec` (keeping healthcheck
well under Module 2's 10-second timeout).

`deepforest` rescales the photo toward its 10 cm/px training resolution using `gsd_m` from metadata
(or `gsd_cm` parameter fallback), with multi-scale CLAHE + flip TTA and canopy plausibility filtering.

## Tests

```bash
cd plugins/tree_detection
python -m unittest discover -s tests -v
```

The suite covers all eight features, DeepForest scaling/filtering contracts, overlay rendering,
YAML config loading, training utilities, and M9/M10 connectors, including edge cases:
zero detections (`0`, not an error), threshold out of range (Pydantic `ValidationError`),
zero area (`ZeroAreaError`), invalid GeoJSON (`InvalidGeometryError`), missing image
(`PluginExecutionError`), and unsupported format (`UnsupportedFormatError`).

## Contract validation

`plugin.yaml` conforms to `schemas/plugin.schema.yaml`, and runtime `--input`/`--output` files
conform to `schemas/execution_payload.schema.yaml` and `schemas/execution_result.schema.yaml`
(validated by Module 2 in `cargo test --manifest-path src-tauri/Cargo.toml`).

## Design (functional programming)

- **Pure core, impure shell.** Business logic in `treedet/` is pure and deterministic. File I/O,
  clock reads, progress stdout, and process exit codes stay isolated in `main.py` (and image reads
  in `detect_trees` / `render_detection_overlay`).
- **Immutable data.** All Pydantic models use `frozen=True`, sequences are `tuple`s, and updates
  return new copies via `model_copy(update=...)`.
- **Higher-order functions & `functools`.** Deduplication uses `functools.reduce` folds; M9/M10
  connectors use `map`, `functools.partial`, and `functools.singledispatch`; model loading uses
  `functools.lru_cache` memoization; multi-scale TTA streams boxes lazily via a generator (`yield from`).
- **Time as a parameter.** `count_trees` and `analyze` take `counted_at` from the caller so results
  are reproducible and easy to test.
- **Detectors as functions.** A detector is a plain `(image_path, model_config) -> Sequence[RawBox]`
  callable injected via a registry, so tests pass fake functions without loading weights.
- **Isolated errors.** Every `PluginExecutionError` subclass is caught in `main.py` and written as
  a `failure` YAML result so a failing plugin never crashes the core app.
