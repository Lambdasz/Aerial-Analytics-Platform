# Plugin Specification Reference

This directory contains the canonical starter template for analytical plugins in the **Aerial Analytics Platform**.

The template returns sample metrics, so its `plugin.yaml` carries the `demo` tag and the app discovers it **disabled**. Remove that tag from your own plugin's `metadata.tags`, or it will start disabled too.

Each plugin declares its identity, runtime configuration, UI parameters, input requirements, output specification, and optional example fixtures in a single unified **`plugin.yaml`** contract:

```text
plugins/<your_plugin>/
├── plugin.yaml            # Unified contract: metadata, runtime, parameters, inputs, outputs, execution, examples
├── main.py                # Plugin Python entrypoint script
├── requirements.txt       # Python dependencies (includes pyyaml>=6.0)
└── README.md              # Plugin documentation
```

---

## Validating Your Manifest & Execution I/O

All plugin manifests and execution payloads/results must conform to their corresponding platform schemas in [`schemas/`](../../schemas/). Validation can be run using [`check-jsonschema`](https://check-jsonschema.readthedocs.io/) (which supports YAML schemas and YAML instances when `pyyaml` is available).

---

### 1. Installation

#### On Linux (Ubuntu / Debian)

**Recommended (via `pipx` to avoid PATH conflicts):**

```bash
# 1. Install pipx if not already installed:
sudo apt install pipx

# 2. Install check-jsonschema globally:
pipx install check-jsonschema

# 3. Ensure ~/.local/bin is added to your PATH:
pipx ensurepath
source ~/.bashrc
```

**Alternative (via `pip` / Conda):**

```bash
pip install check-jsonschema
```

---

#### On Windows (PowerShell / Command Prompt)

**Recommended (via `pip`):**

```powershell
pip install check-jsonschema
```

**Alternative (via `pipx`):**

```powershell
pip install pipx
pipx install check-jsonschema
pipx ensurepath
```

> **Note for Windows:** If `check-jsonschema` is not recognized after installing with pip, you can invoke it directly through Python:
>
> ```powershell
> python -m check_jsonschema --schemafile schemas\plugin.schema.yaml plugins\<your_plugin>\plugin.yaml
> ```

---

### 2. Running Validation

Run validation from the root of the repository:

#### Linux / macOS:

```bash
# 1. Validate unified plugin manifest:
check-jsonschema --schemafile schemas/plugin.schema.yaml plugins/<your_plugin>/plugin.yaml

# 2. Validate execution payload and result YAML files:
check-jsonschema --schemafile schemas/execution_payload.schema.yaml /tmp/payload.yaml
check-jsonschema --schemafile schemas/execution_result.schema.yaml /tmp/result.yaml
```

#### Windows (PowerShell):

```powershell
# 1. Validate unified plugin manifest:
check-jsonschema --schemafile schemas\plugin.schema.yaml plugins\<your_plugin>\plugin.yaml

# 2. Validate execution payload and result YAML files:
check-jsonschema --schemafile schemas\execution_payload.schema.yaml C:\Temp\payload.yaml
check-jsonschema --schemafile schemas\execution_result.schema.yaml C:\Temp\result.yaml
```

---

### 3. Understanding Output

- **Success:**

  ```text
  ok -- validation done
  ```

  _(Exits with status code `0`)_

- **Failure:**
  ```text
  Schema validation errors were encountered.
    plugins/my_plugin/plugin.yaml::$: 'runtime' is a required property
  ```
  _(Exits with status code `1` and details the exact key, expected format, or missing property)_

---

## Field Reference (Unified `plugin.yaml` & Execution I/O)

### Unified Contract: `plugin.yaml`

Schema URI: `https://aerial-analytics.local/schemas/plugin.v1.yaml`

#### Root Fields

| Field              | Type     | Required | Allowed / Example Values                                | Description                                         |
| :----------------- | :------- | :------- | :------------------------------------------------------ | :-------------------------------------------------- |
| `$schema`          | `string` | No       | `https://aerial-analytics.local/schemas/plugin.v1.yaml` | Schema URI for editor autocompletion.               |
| `manifest_version` | `number` | **Yes**  | `1`                                                     | Manifest specification version.                     |
| `metadata`         | `object` | **Yes**  | See below                                               | Plugin identity and display metadata.               |
| `runtime`          | `object` | **Yes**  | See below                                               | Runtime engine, entrypoint, and healthcheck config. |
| `parameters`       | `array`  | **Yes**  | List of parameter definitions                           | Dynamic UI parameter controls (Blueprint.js forms). |
| `inputs`           | `object` | **Yes**  | See below                                               | Input MIME types, metadata, and AOI capabilities.   |
| `outputs`          | `object` | **Yes**  | See below                                               | Output metrics, raster/vector artifacts, and hints. |
| `execution`        | `object` | No       | See below                                               | Timeout, concurrency, and GPU preferences.          |
| `examples`         | `object` | No       | `{ payload, result }`                                   | Sample payload and result fixtures for testing.     |

#### `metadata`

| Field              | Type       | Required | Allowed / Example Values                                                                                                                    | Description                          |
| :----------------- | :--------- | :------- | :------------------------------------------------------------------------------------------------------------------------------------------ | :----------------------------------- |
| `id`               | `string`   | **Yes**  | Pattern: `^[a-z0-9-_]+$` (e.g., `rgb-vegetation-exg`)                                                                                       | Unique plugin slug.                  |
| `name`             | `string`   | **Yes**  | e.g., `Tree Detection & Counting`                                                                                                           | Display name in UI.                  |
| `version`          | `string`   | **Yes**  | SemVer (e.g., `1.0.0`)                                                                                                                      | Version of the plugin.               |
| `author`           | `string`   | No       | e.g., `PBL Team 2026`                                                                                                                       | Author or team name.                 |
| `license`          | `string`   | No       | `"MIT"`, `"Apache-2.0"`, `"GPL-3.0"`, `"BSD-3-Clause"`, `"Proprietary"`                                                                     | Software license.                    |
| `description`      | `string`   | **Yes**  | e.g., `"Extracts vegetation masks using RGB Excess Green index."`                                                                           | Summary of capability.               |
| `category`         | `string`   | No       | `"vegetation"`, `"tree_detection"`, `"tree_counting"`, `"land_cover"`, `"temporal"`, `"elevation"`, `"analytics"`, `"utility"`, `"general"` | Domain category.                     |
| `tags`             | `string[]` | No       | `["rgb", "vegetation", "indices"]`                                                                                                          | Search and filtering keywords.       |
| `min_core_version` | `string`   | No       | e.g., `"0.1.0"`                                                                                                                             | Minimum compatible platform version. |

#### `runtime`

| Field                | Type             | Required  | Allowed / Example Values         | Description                        |
| :------------------- | :--------------- | :-------- | :------------------------------- | :--------------------------------- |
| `type`               | `string`         | **Yes**   | `"python"`, `"binary"`, `"wasm"` | Runtime execution engine.          |
| `min_python_version` | `string`         | If Python | e.g., `"3.10"`                   | Minimum Python version required.   |
| `entrypoint`         | `string`         | **Yes**   | e.g., `"main.py"`                | Path relative to plugin directory. |
| `dependencies_file`  | `string \| null` | No        | e.g., `"requirements.txt"`       | Python dependencies file.          |
| `healthcheck_flag`   | `string`         | No        | e.g., `"--healthcheck"`          | CLI argument to verify setup.      |

#### `execution`

| Field                     | Type             | Required | Allowed Values                        | Description                         |
| :------------------------ | :--------------- | :------- | :------------------------------------ | :---------------------------------- |
| `timeout_seconds`         | `number`         | No       | e.g., `120` (default `60`)            | Max seconds before killing process. |
| `provides_output_dir_arg` | `boolean`        | No       | `true` (default), `false`             | Whether host supplies `output_dir`. |
| `concurrency`             | `string`         | No       | `"sequential"`, `"parallel"`          | Concurrency scheduling model.       |
| `gpu.support`             | `string`         | No       | `"none"`, `"optional"`, `"required"`  | Hardware acceleration preference.   |
| `gpu.driver`              | `string \| null` | No       | `"cuda"`, `"rocm"`, `"metal"`, `null` | Target GPU driver.                  |

#### `parameters[]`

| Field                  | Type       | Required  | Allowed Values                                  | Description                           |
| :--------------------- | :--------- | :-------- | :---------------------------------------------- | :------------------------------------ |
| `name`                 | `string`   | **Yes**   | Pattern: `^[a-z0-9_]+$` (e.g., `threshold`)     | Variable key in payload `parameters`. |
| `label`                | `string`   | **Yes**   | e.g., `Index Threshold`                         | Form label in UI.                     |
| `type`                 | `string`   | **Yes**   | `"select"`, `"number"`, `"boolean"`, `"string"` | Blueprint.js form control type.       |
| `options`              | `string[]` | If select | e.g., `["ExG", "VARI"]`                         | Dropdown choices.                     |
| `default`              | `any`      | **Yes**   | Value matching `type`                           | Initial default value.                |
| `min` / `max` / `step` | `number`   | If number | Numerical bounds and step                       | Slider / spinner constraints.         |
| `description`          | `string`   | No        | Help text / tooltip                             | Explains what the parameter controls. |

#### `inputs`

| Field                  | Type             | Required | Allowed Values                                                                                | Description                        |
| :--------------------- | :--------------- | :------- | :-------------------------------------------------------------------------------------------- | :--------------------------------- |
| `granularity`          | `string`         | **Yes**  | `"single_image"`, `"image_pair"`, `"batch"`, `"session"`, `"flight_session"`, `"multi_image"` | Analysis scope per run.            |
| `supported_mime_types` | `string[]`       | **Yes**  | `"image/jpeg"`, `"image/png"`, `"image/tiff"`, `"application/x-geotiff"`                      | Supported image formats.           |
| `requires_metadata`    | `string[]`       | No       | Subset of `["resolution", "gps", "altitude", "timestamp", "camera_model"]`                    | Mandatory image metadata.          |
| `optional_metadata`    | `string[]`       | No       | Subset of `["resolution", "gps", "altitude", "timestamp", "camera_model"]`                    | Optional image metadata.           |
| `supports_aoi`         | `boolean`        | No       | `true`, `false`                                                                               | Whether AOI clipping is supported. |
| `aoi_format`           | `string \| null` | If AOI   | `"geojson_polygon"`, `"geojson_bbox"`, `"pixel_bbox"`, `"binary_mask"`                        | Geometry format for AOI.           |

#### `outputs.metrics[]`

| Field         | Type     | Required | Allowed Values                                            | Description                    |
| :------------ | :------- | :------- | :-------------------------------------------------------- | :----------------------------- |
| `key`         | `string` | **Yes**  | Pattern: `^[a-z0-9_]+$` (e.g., `vegetation_coverage_pct`) | Key in output `metrics`.       |
| `label`       | `string` | **Yes**  | e.g., `Vegetation Coverage`                               | Card label in Dashboard.       |
| `type`        | `string` | **Yes**  | `"float"`, `"integer"`, `"string"`, `"boolean"`           | Metric data type.              |
| `unit`        | `string` | No       | `"%"`, `"px"`, `"items"`, `"m²"`, `"ha"`                  | Unit displayed next to number. |
| `description` | `string` | No       | Explanatory note                                          | Tooltip explanation.           |

#### `outputs.artifacts[]`

| Field                        | Type      | Required | Allowed Values                                                                                                                                               | Description                    |
| :--------------------------- | :-------- | :------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------- |
| `key`                        | `string`  | **Yes**  | Pattern: `^[a-z0-9_]+$` (e.g., `mask_raster`)                                                                                                                | Key in output `artifacts`.     |
| `label`                      | `string`  | **Yes**  | e.g., `Vegetation Mask`                                                                                                                                      | Layer title in Map Explorer.   |
| `type`                       | `string`  | **Yes**  | `"raster"`, `"vector"`, `"table"`, `"document"`                                                                                                              | Artifact category.             |
| `format`                     | `string`  | **Yes**  | `"image/png"`, `"image/tiff"`, `"application/geo+json"`, `"text/csv"`, `"application/json"`                                                                  | File format MIME.              |
| `coordinate_system`          | `string`  | No       | `"pixel"`, `"crs"`                                                                                                                                           | Image plane vs real-world CRS. |
| `optional`                   | `boolean` | No       | `true`, `false`                                                                                                                                              | If artifact is optional.       |
| `layer_hint.layer_type`      | `string`  | No       | `"raster_overlay"`, `"polygon_boundary"` (outline), `"vector_overlay"` (filled, palette-coloured polygons), `"point_marker"`, `"point_markers"`, `"heatmap"` | Visualization mode.            |
| `layer_hint.default_opacity` | `number`  | No       | `0.0` - `1.0` (e.g., `0.6`)                                                                                                                                  | Initial overlay opacity.       |
| `layer_hint.color_palette`   | `string`  | No       | `"Greens"`, `"Reds"`, `"Blues"`, `"Viridis"`, `"Jet"`                                                                                                        | Raster colormap.               |
| `layer_hint.stroke_color`    | `string`  | No       | Hex color code (e.g., `"#2185d0"`)                                                                                                                           | Vector outline color.          |
| `layer_hint.fill_opacity`    | `number`  | No       | `0.0` - `1.0` (e.g., `0.2`)                                                                                                                                  | Vector fill opacity.           |

---

### Execution Input: `payload.yaml` (and `examples.payload`)

Schema URI: `https://aerial-analytics.local/schemas/execution_payload.v1.yaml`

This YAML file models the payload delivered by the platform supervisor into the plugin's execution runner.

| Field                 | Type     | Required | Allowed Values                                           | Description                                                                |
| :-------------------- | :------- | :------- | :------------------------------------------------------- | :------------------------------------------------------------------------- |
| `execution_id`        | `string` | **Yes**  | e.g., `"exec_20260914_001"`                              | Unique analysis execution ID.                                              |
| `session_id`          | `string` | No       | e.g., `"session_20260914_01"`                            | Parent flight session / project ID.                                        |
| `output_dir`          | `string` | **Yes**  | Absolute path to folder                                  | Sandboxed directory where artifacts must be written.                       |
| `target.granularity`  | `string` | **Yes**  | `"single_image"`, `"image_pair"`, `"batch"`, `"session"` | Granularity matching `plugin.yaml` `inputs`.                               |
| `target.image_path`   | `string` | **Yes**  | Absolute filesystem path                                 | Path to source aerial RGB image.                                           |
| `target.mime_type`    | `string` | **Yes**  | `"image/jpeg"`, `"image/png"`, `"image/tiff"`            | MIME type of source image.                                                 |
| `target.metadata.gps` | `object` | No       | `{lat: number, lon: number}`                             | Decoded GPS coordinates in WGS84 decimal degrees.                          |
| `aoi`                 | `object` | No       | RFC 7946 GeoJSON Object                                  | Optional user-selected bounding geometry.                                  |
| `parameters`          | `object` | **Yes**  | Key-value dictionary                                     | Values configured by the user corresponding to `plugin.yaml` `parameters`. |

---

### Execution Output: `result.yaml` (and `examples.result`)

Schema URI: `https://aerial-analytics.local/schemas/execution_result.v1.yaml`

This YAML file models the structured response written by the plugin upon execution completion.

| Field                       | Type             | Required | Allowed Values                                                                              | Description                                                               |
| :-------------------------- | :--------------- | :------- | :------------------------------------------------------------------------------------------ | :------------------------------------------------------------------------ |
| `execution_id`              | `string`         | **Yes**  | Matching `execution_id`                                                                     | Confirms output corresponds to request.                                   |
| `status`                    | `string`         | **Yes**  | `"success"`, `"failure"`, `"warning"`                                                       | Exit status. Failure must not crash host.                                 |
| `execution_time_ms`         | `number`         | **Yes**  | Integer $\ge 0$                                                                             | Processing duration measured in milliseconds.                             |
| `metrics`                   | `object`         | **Yes**  | Key-value dictionary matching `plugin.yaml` `outputs.metrics`                               | Computed scalar metrics for dashboard and reporting.                      |
| `artifacts.<key>.file_path` | `string`         | **Yes**  | Absolute filesystem path                                                                    | Location of generated raster mask, GeoJSON, or CSV file.                  |
| `artifacts.<key>.format`    | `string`         | **Yes**  | `"image/png"`, `"image/tiff"`, `"application/geo+json"`, `"text/csv"`, `"application/json"` | File format MIME type.                                                    |
| `artifacts.<key>.bounds`    | `number[]`       | No       | `[min_lon, min_lat, max_lon, max_lat]`                                                      | Georeferenced bounding box (RFC 7946) for Map Explorer raster projection. |
| `error`                     | `string \| null` | No       | Diagnostic error string or `null`                                                           | Diagnostic details if status is `failure` or `warning`.                   |

---

## Python Entrypoint Implementation (`main.py`)

The platform invokes your analytical plugin as an isolated child subprocess. The entrypoint script (`main.py`) MUST implement two standard operating modes exposed via CLI flags:

```text
Host / Tauri Supervisor
  │
  ├─ Discovery / Pre-flight ──────> python main.py --healthcheck
  │                                   └─> Exits 0: environment ready
  │                                   └─> Exits 1: missing deps / GPU / weights
  │
  └─ Analytical Job Run ──────────> python main.py --input <payload.yaml> --output <result.yaml>
                                      └─> Ingests image & parameters
                                      └─> Writes artifacts into output_dir
                                      └─> Emits structured result.yaml
```

---

### 1. The Healthcheck Mode (`--healthcheck`)

Before scheduling analysis workloads or displaying plugins as active in the Extension Manager UI, the platform supervisor executes:

```bash
python main.py --healthcheck
```

#### Why Healthcheck Must Be Customized:

The template's default `handle_healthcheck()` is a foundation that **MUST be tailored to your plugin's specific requirements**:

- **Do Not Use a Static Dummy**: A hardcoded status prevents the platform from detecting missing packages, wrong Python environments, or missing model files before running heavy processing jobs.
- **Dynamic Identity**: The template dynamically reads `id` and `version` from `plugin.yaml`. When you change `metadata.id` or `metadata.version`, the healthcheck reflects this automatically.
- **Dependency Verification**: In `check_dependencies()`, list all required third-party Python modules (e.g., `["yaml", "numpy", "cv2", "rasterio", "torch"]`). The script attempts to import each one.
- **Hardware Acceleration Check**: If your plugin requires CUDA/ROCm (declared in `plugin.yaml` under `execution.gpu.support`), check device availability (e.g., `torch.cuda.is_available()`).
- **Model Weights Verification**: If your plugin relies on deep learning model weights (`.onnx`, `.pt`), verify that the model files exist on disk and are readable.

#### Expected Healthcheck Output:

- **Healthy (Status Code `0`):**
  Write JSON to `stdout` and exit with code `0`:

  ```json
  {
    "status": "healthy",
    "plugin_id": "rgb-vegetation-exg",
    "version": "1.0.0",
    "python_version": "3.11.8",
    "dependencies": {
      "yaml": "available",
      "numpy": "available",
      "cv2": "available"
    }
  }
  ```

- **Unhealthy (Status Code `1`):**
  Write diagnostic JSON to `stderr` and exit with code `1`:
  ```json
  {
    "status": "unhealthy",
    "plugin_id": "rgb-vegetation-exg",
    "version": "1.0.0",
    "python_version": "3.11.8",
    "dependencies": {
      "torch": "missing: No module named 'torch'"
    },
    "error": "One or more required dependencies failed to import. Run pip install -r requirements.txt"
  }
  ```

---

### 2. The Analysis Mode (`--input` and `--output`)

When a user requests analysis in the platform UI, the supervisor delivers an input payload YAML file and expects a structured result YAML file:

```bash
python main.py --input <path/to/payload.yaml> --output <path/to/result.yaml>
```

#### Step-by-Step Implementation Workflow:

1. **Parse Input Payload**:
   - Load `--input` with `yaml.safe_load`.
   - Extract `target.image_path` (absolute path to the source drone image).
   - Extract `parameters` (user-configured values matching `plugin.yaml` `parameters`).
   - Extract `output_dir` (the sandboxed workspace directory for output files).
   - If present, extract `aoi.geometry` (GeoJSON polygon coordinates for spatial clipping).

2. **Process Imagery & AOI**:
   - Read image with your preferred analytical library (OpenCV, Pillow, Rasterio).
   - If an AOI polygon is provided, convert coordinates to pixel space or spatial mask and clip analysis.
   - Run classification, segmentation, or feature detection.

3. **Generate Artifact Files in `output_dir`**:
   - Save raster masks as PNG or GeoTIFF (e.g., `f"{exec_id}_mask.png"`).
   - Save vector detections/boundaries as RFC 7946 GeoJSON (e.g., `f"{exec_id}_features.geojson"`).
   - Compute georeferenced bounding box `[min_lon, min_lat, max_lon, max_lat]` for map layer projection.

4. **Construct and Write `result.yaml`**:
   - `status`: Set to `"success"`.
   - `metrics`: Populate scalar values matching the keys declared in `plugin.yaml` `outputs.metrics`.
   - `artifacts`: Populate descriptors matching the keys declared in `plugin.yaml` `outputs.artifacts`.
   - Write YAML via `yaml.safe_dump(result, f, sort_keys=False)` to the path given by `--output` and exit with status code `0`.

5. **Fault Isolation & Error Safety**:
   > [!CAUTION]
   > A failing plugin **MUST NEVER crash unhandled**. Wrap the analysis pipeline in a `try...except Exception` block. If an error occurs (e.g., corrupted image, out of memory, invalid parameters), catch it, write a YAML result with `"status": "failure"` and diagnostic `"error": str(exc)` to the `--output` path, and exit with status code `1`.

---

### 3. Testing Your Plugin Locally

Run these terminal commands from the workspace root to verify your implementation before deploying:

```bash
# 1. Test healthcheck (verify environment & dependencies)
python plugins/template/main.py --healthcheck

# 2. Extract examples.payload from plugin.yaml and run analysis execution
python -c "import yaml; d = yaml.safe_load(open('plugins/template/plugin.yaml')); yaml.safe_dump(d['examples']['payload'], open('/tmp/payload.yaml', 'w'), sort_keys=False)"
python plugins/template/main.py \
  --input /tmp/payload.yaml \
  --output /tmp/test_result.yaml

# 3. Validate generated output against schema
check-jsonschema --schemafile schemas/execution_result.schema.yaml /tmp/test_result.yaml
```
