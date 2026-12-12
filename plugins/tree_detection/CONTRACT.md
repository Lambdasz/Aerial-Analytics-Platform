# Module 7 Contract: Tree Detection & Counting

> For: the Module 2 (Plugin Manager), 3 (Map Explorer), 9 (Area & Plot), 10 (Temporal), and 11 (Dashboard) teams.
> Status: **v1.1.0**. A Rust binary plugin; `deepforest` (pre-trained RetinaNet, run through a
> Python bridge) is the primary detector, with `stub` available for offline pipeline checks. Field
> names and defaults in this document match `plugin.yaml` and the code exactly.

This document describes what Module 7 **accepts** and **produces**. Other modules do not need to
read Module 7's code to use it.

## 1. How Module 7 is called

Module 7 does not expose functions that the core or React call directly. The plugin is run by
Module 2 as a **separate process** (`runtime.type: binary`, like Modules 4–6):

```text
bin/main --healthcheck                                  → exit 0 healthy / 1 unhealthy
bin/main --input <payload.yaml> --output <result.yaml>  → exit 0 finished / 1 failed
```

For the `deepforest` detector the binary starts `bridge/deepforest_bridge.py` as its own child
process for model inference only. Module 2 sees one plugin process; its timeout covers both.

Runtime execution exchange uses YAML files validated against the schemas in `schemas/`:

```text
M1 (image+metadata) ──┐
M3 (AOI) ─────────────┼─► M2 builds payload.yaml ─► Module 7 ─► result.yaml
                      │                                     ├─► <id>_detection_overlay.png
                      │                                     ├─► <id>_tree_points.geojson
                      │                                     └─► <id>_plugin_output.json
                      └──────────────── M3 / M9 / M10 / M11 read the results through M2
```

If the plugin fails (missing image, broken GeoJSON, and so on), it **still** writes
`result.yaml` with `status: "failure"` and a message in `error`, then exits with code 1.

## 2. Input (from Modules 1, 2, and 3)

Follows `schemas/execution_payload.schema.yaml`. Fields used by Module 7:

| Payload field                         | Required | Source    | Used for                                                                 |
| :------------------------------------ | :------: | :-------- | :----------------------------------------------------------------------- |
| `execution_id`                        |   yes    | M2        | artifact file names & the result's `execution_id`                        |
| `session_id`                          |    no    | M1/M2     | `project_id` in the result metadata                                      |
| `output_dir`                          |   yes    | M2        | folder the artifacts are written to                                      |
| `target.image_path`                   |   yes    | M1        | RGB image (`.jpg` `.jpeg` `.png` `.tif` `.tiff`)                         |
| `target.metadata.gps` `{lat, lon}`    | **yes**  | M1        | image center position (WGS84)                                            |
| `target.metadata.resolution` `[w, h]` | **yes**  | M1        | image size in pixels                                                     |
| `target.metadata.gsd_m`               |   no\*   | M1        | meters per pixel                                                         |
| `target.metadata.rotation_deg`        |    no    | M1        | clockwise rotation from north to the image's top edge, default `0`       |
| `target.metadata.image_id`            |    no    | M1        | image id; default: file name without extension                           |
| `aoi.geometry`                        |    no    | M3        | WGS84 GeoJSON `Polygon`/`MultiPolygon`; only trees inside it are counted |
| `parameters.*`                        |   yes    | M2 (form) | see the parameter table below                                            |

\* If `gsd_m` is missing, Module 7 estimates it from `relative_altitude` / `altitude` (for valid drone AGL `<= 400 m`) and `resolution`, falling back to `parameters.gsd_cm` (default `2.0` cm/px).

**Parameters** (`plugin.yaml` `parameters`, rendered by Module 2 as a form):

| `name`                 | Type       | Default      | Description                                                   |
| :--------------------- | :--------- | :----------- | :------------------------------------------------------------ |
| `confidence_threshold` | number 0–1 | `0.20`       | detections below this value are discarded                     |
| `density_unit`         | select     | `per_ha`     | `per_ha` or `per_m2`                                          |
| `detector`             | select     | `deepforest` | `deepforest` (primary) or `stub` (offline pipeline tests)     |
| `model_path`           | string     | `""`         | optional fine-tuned DeepForest `.pt` checkpoint               |
| `iou_threshold`        | number 0–1 | `0.35`       | overlap limit for cross-tile deduplication                    |
| `gsd_cm`               | number     | `2.0`        | fallback when neither `gsd_m` nor valid drone altitude exists |
| `device`               | select     | `auto`       | execution device preference: `auto`, `cuda`, or `cpu`         |

`deepforest` uses the released model when `model_path` is empty, or a checkpoint produced by
`training/train_deepforest.py` when it is set. It downscales the photo by `gsd_cm / 10` (using
`target.metadata.gsd_m` when provided) to match its 10 cm/px training resolution on 400 px patches.

## 3. Output

### 3.1 `execution_result` (`result.yaml`, read by Module 2, then passed on to other modules)

`status`: `success`, `warning` (finished but with notes, e.g. the `stub` detector), or `failure`.

**Metrics** (`metrics`):

| Key                      | Type    | Meaning                                                                       |
| :----------------------- | :------ | :---------------------------------------------------------------------------- |
| `tree_count`             | integer | number of trees after the confidence filter, **inside the AOI** if one is set |
| `avg_confidence`         | float   | mean confidence of the counted trees (0–1)                                    |
| `removed_low_confidence` | integer | detections discarded for being below the threshold                            |
| `trees_outside_aoi`      | integer | detections outside the AOI (`0` without an AOI)                               |
| `analysis_area_m2`       | float   | AOI area, or the image footprint area without an AOI                          |
| `tree_density`           | float   | `tree_count / analysis_area_m2` in `tree_density_unit`                        |
| `tree_density_unit`      | string  | `per_ha` or `per_m2`                                                          |
| `execution_status`       | string  | `success` or `warning` (mirrored from `status` for DB-only readers)           |
| `model_name`             | string  | detector backend used (`deepforest` or `stub`)                                |
| `confidence_threshold`   | float   | confidence threshold applied during filtering (0–1)                           |
| `execution_device`       | string  | actual compute device used (`cuda` or `cpu`)                                  |
| `device_name`            | string  | reported GPU model name (e.g., `NVIDIA GeForce RTX 2050`) or `CPU`            |
| `mixed_precision`        | boolean | `true` when FP16 AMP ran on CUDA hardware, `false` otherwise                  |
| `model_cache_hit`        | boolean | `true` when weights loaded from persistent local cache without network access |
| `preprocess_time_ms`     | float   | measured preprocessing duration (ms)                                          |
| `model_load_time_ms`     | float   | measured model load / device transfer duration (ms, CUDA-synchronized)        |
| `inference_time_ms`      | float   | measured inference duration across all views (ms, CUDA-synchronized)          |
| `postprocess_time_ms`    | float   | measured postprocessing, density, and overlay rendering duration (ms)         |

**Artifacts** (`artifacts`):

| Key                 | Format                 | Contents                                                                            |
| :------------------ | :--------------------- | :---------------------------------------------------------------------------------- |
| `detection_overlay` | `image/png`            | annotated RGB image with crown boxes, confidence scores, and AOI (+ WGS84 `bounds`) |
| `tree_points`       | `application/geo+json` | one point per tree (see 3.2)                                                        |
| `plugin_output`     | `application/json`     | the full `PluginOutput` result (see 3.3)                                            |

### 3.2 `tree_points`: GeoJSON FeatureCollection

One `Feature` per counted tree. Coordinates are `[longitude, latitude]` in EPSG:4326 (RFC 7946).

```json
{
  "type": "FeatureCollection",
  "features": [
    {
      "type": "Feature",
      "id": "DJI_0042-deepforest-0001",
      "geometry": { "type": "Point", "coordinates": [116.8535, -1.2445] },
      "properties": {
        "detection_id": "DJI_0042-deepforest-0001",
        "confidence": 0.93,
        "area_m2": 18.4,
        "bbox_px": [1990.0, 1490.0, 2010.0, 1510.0]
      }
    }
  ]
}
```

- `detection_id` has the format `{image_id}-{model_name}-{4-digit number}`. Detections added
  manually through Detection Review start with `manual-`.
- `area_m2` is the estimated crown box area (`bbox pixel area × gsd_m²`).
- `bbox_px` = `[x_min, y_min, x_max, y_max]` in original image pixels, used to draw boxes over
  the photo.

### 3.3 `plugin_output`: full structure

Matches the `PluginOutput` type in `src/output.rs`:

```json
{
  "status": "success",
  "detections": [
    {
      "detection_id": "...",
      "bbox": { "x_min": 0, "y_min": 0, "x_max": 0, "y_max": 0 },
      "confidence": 0.93,
      "center": { "latitude": -1.2445, "longitude": 116.8535 },
      "area_m2": 18.4
    }
  ],
  "statistics": {
    "total_trees": 42,
    "avg_confidence": 0.81,
    "counted_at": "2026-09-21T09:15:00+00:00",
    "density_value": 5.03,
    "density_unit": "per_ha",
    "area_m2": 83470.2,
    "removed_low_confidence": 7,
    "threshold_used": 0.5,
    "plot_id": "aoi",
    "trees_outside_area": 5
  },
  "geojson": "<string containing the tree_points above>",
  "metadata": {
    "plugin_version": "1.0.0",
    "model_name": "deepforest",
    "model_version": null,
    "executed_at": "2026-09-21T09:15:00+00:00",
    "device": "cpu",
    "image_id": "DJI_0042",
    "project_id": "session_20260921_01",
    "processing_time_s": 2.1,
    "warnings": []
  }
}
```

`PluginOutput` statuses are mapped to the official schema: `success → success`, `partial → warning`, `failed → failure`.

## 4. Per consuming module

| Module                | What it uses                                                                                               | Notes                                                                                                                                                                                                                                                                                                                                        |
| :-------------------- | :--------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **M2** Plugin Manager | The CLI in section 1; `plugin.yaml`                                                                        | passes Module 2 unified `schemas/plugin.schema.yaml` discovery validation                                                                                                                                                                                                                                                                    |
| **M3** Map Explorer   | the `tree_points` artifact                                                                                 | layer_hint `point_marker`. The M3 example in `docs/examples/spatial-result.example.json` uses the `spatial_results` format; M3 only needs to turn each `Feature` into `{source, geometry, properties}` with `source = "tree-detection-counting"`. `height_est_m` is **not** available because a single RGB image gives no height information |
| **M9** Area & Plot    | `tree_points` or `plugin_output.detections[].center`                                                       | count per plot with point-in-polygon against M9's `Plot.rings`, or call `plot_summaries` with the full plot list. Alternative: M2 runs Module 7 with `aoi` = one plot, and `tree_count` = the trees in that plot                                                                                                                             |
| **M10** Temporal      | `tree_count`, `tree_density`, `analysis_area_m2`, `execution_status`, `model_name`, `confidence_threshold` | use one representative image per session with `execution_status == "success"` and matching `model_name` / `confidence_threshold`; compare `tree_density` when `analysis_area_m2` differs                                                                                                                                                     |
| **M11** Dashboard     | all `metrics` + `plugin_output.statistics`                                                                 | labels & units are available in `plugin.yaml` (`outputs`)                                                                                                                                                                                                                                                                                    |

## 5. Public functions inside the plugin

The `treedet` Rust library (`src/lib.rs`) exports the functions from the Module 7 progress report.
All of them are pure: `detect_trees` takes the model as its `predict` argument, so only the
shell (`src/shell.rs`) and the bridge (`src/bridge.rs`) do I/O.

| Feature                 | Function                                                                         |
| :---------------------- | :------------------------------------------------------------------------------- |
| 1 Tree Detection        | `detection::detect_trees(photo, image_id, settings, predict) -> DetectionOutput` |
| 2 Tree Counting         | `analysis::count_trees(trees) -> TreeCount`                                      |
| 3 Confidence Filtering  | `analysis::filter_by_confidence(detections, threshold) -> Filtered`              |
| 4 Tree Location Mapping | `location::locate(detection, georef)`, `location::tree_points_geojson(trees)`    |
| 5 Area-Based Counting   | `geometry::count_trees_in_area(tree_points, plot_boundary) -> AreaCount`         |
| 6 Tree Density          | `analysis::calculate_tree_density(tree_count, area_m2, unit) -> Density`         |
| 7 Detection Review      | `review::apply_review(detections, corrections) -> ReviewOutput`                  |
| 8 Plugin Output         | `output::build_plugin_output(...)`, `output::execution_result(...)`              |
| M9 connector            | `integration::plot_summaries(tree_points, plot_boundaries, unit)`                |
| M10 connector           | `integration::compare_plot_summaries(before, after)`                             |
| Artifact reader         | `integration::tree_points_of(tree_points_geojson)`                               |

Differences from the progress report, with the reasons:

- Historical split contract fields (`input_schema`, `output_schema`, `config`) from the
  earlier report appendix are unified under `inputs`, `outputs`, and `parameters` in `plugin.yaml`.
- `analyze` takes the timestamp (`counted_at`) as an argument; reading the clock inside would make
  it impure.
- Pixel detections (`Detection`) and placed trees (`LocatedTree`, with `center` and `area_m2`) are
  separate types, because the detector only knows pixel positions.
- `image_id` and `project_id` are not in the official payload schema, so they are taken from
  `target.metadata.image_id` (or the file name) and `session_id`.
- The `partial`/`failed` statuses are mapped to `warning`/`failure` per the official result schema.

## 6. To be agreed

|  #  | Question                                                                                                                                                                             | With          | Module 7 proposal                                                                                                                                          |
| :-: | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------- |
|  1  | Can M1 fill `gsd_m`, `rotation_deg`, and `image_id` in `target.metadata`? GSD can be computed from relative altitude + focal length + sensor size; rotation from `gimbal_yaw_degree` | M1, M2        | yes, with field names exactly as in the input table                                                                                                        |
|  2  | Per-plot counting: aggregate points in M9, or have M2 run Module 7 per plot?                                                                                                         | M2, M9        | resolved per architecture diagram: M9 runs Module 7 per plot via M2 with `aoi` = plot boundary (`plot_summaries` remains available as an optional helper)  |
|  3  | Detection Review needs a place to store user corrections and a way to send them to the plugin. This needs a new Tauri command in the core                                            | M2            | M2 adds a command to save corrections; Module 7 receives the correction file path through a parameter                                                      |
|  4  | Who converts the GeoJSON to M3's `spatial_results` format?                                                                                                                           | M3            | M3 (the plugin keeps emitting standard GeoJSON)                                                                                                            |
|  5  | Which detection model to use?                                                                                                                                                        | lecturer/team | resolved: `deepforest` (pre-trained RetinaNet + optional fine-tuned checkpoint via `model_path`) is the primary detector; `stub` remains for offline tests |
|  6  | Should the plugin live in this repo (`plugins/tree_detection/`) or a separate repo? `CONTRIBUTING.md` says analytics plugins live in a separate repo                                 | team          | in this repo for now, following `plugins/mock`                                                                                                             |

## 7. Version history

| Version | Date       | Changes                                                                                                           |
| :------ | :--------- | :---------------------------------------------------------------------------------------------------------------- |
| 1.1.0   | 2026-12-03 | Rewritten in Rust (`runtime: binary`); Python only runs DeepForest inference via a bridge. Contract unchanged     |
| 1.0.0   | 2026-12-03 | Unified `plugin.yaml` contract, 4-scale DeepForest TTA, PNG overlay, altitude GSD estimation, FP refactor         |
| 0.5.0   | 2026-11-01 | `deepforest` detector (released model or a fine-tuned checkpoint via `model_path`)                                |
| 0.4.0   | 2026-10-21 | M9/M10 connectors (`plot_summaries`, `compare_plot_summaries`, `tree_points_of`); metrics and artifacts unchanged |
| 0.3.0   | 2026-10-21 | `deeplabv3plus` detector with `model_path`, `backbone`, `probability_threshold`                                   |
| 0.2.0   | 2026-10-18 | `opencv_watershed` becomes the default detector; manifest version bumped to 0.2.0                                 |
| 0.1.0   | 2026-09-21 | Initial draft: plugin skeleton, input/output contract, `stub` detector                                            |
