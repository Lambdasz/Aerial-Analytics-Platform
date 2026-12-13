# Module 8 — RGB Land-Cover Classification Plugin (DeepLabV3+)

This plugin classifies visible land-cover types from standard RGB aerial imagery using a DeepLabV3+ semantic-segmentation model supporting `resnet101` and `xception` encoders.

## Model requirement

The repository does not contain trained weights or a labelled aerial dataset. Put trained weights at the path given by `weights_path` (default: `models/deeplabv3plus_resnet101.pt`). The plugin never pretends that an untrained model is production-ready: inference exits with a structured failure when weights are missing.

## Contract

```bash
python main.py --healthcheck
python main.py --input payload.yaml --output result.yaml
python main.py --validate-parameters '{"backbone":"resnet101"}'
```

Outputs are `result.yaml`, `mask.png`, `boundary.geojson`, `class_statistics.json`, and (when `plots_json` is provided) `plot_analysis.json` in `output_dir`. The payload and result follow the platform's Module 2 execution contract.

The plugin emits `PROGRESS:{json}` lines for the Module 2 supervisor. Standard class metrics remain fixed so the declared `plugin.yaml` `outputs` contract is stable; custom classes are returned in `class_statistics.json`.

## Features

- **Georeference**: `image_bounds` parameter, else WGS84 `metadata.georeference`, else the app's `target.metadata.bounds` (Module 1's footprint, skipped when `gsd_m_per_px` is set), else the GPS point plus GSD. Footprint, AOI rasterization and `image_bounds` parsing come from the shared `aap-geo` crate (`crates/aap-geo`).
- **Auto-GSD resolution**: Uses explicit `gsd_m_per_px` when provided; otherwise the app's per-image `target.metadata.gsd_m` (computed once by Module 1 at import); otherwise estimates GSD from WGS84 `target.metadata.georeference.bounds` and image resolution, from camera optics metadata (`relative_altitude` or `altitude`, `sensor_width_mm`, `focal_length_mm`), or from altitude with an assumed 60° horizontal field of view (the same assumption as the other RGB plugins; the legacy Python `core/scale.py` still assumes 78.8°).
- **AOI masking**: Supports GeoJSON `Polygon`, `MultiPolygon` (including holes), and `geojson_bbox` in either pixel coordinates or WGS84 `[longitude, latitude]` when `target.metadata.georeference` is provided.
- **Contour boundary vectorization**: Traces exact class contour polygons (with holes) into `boundary.geojson` (pixel coordinates by default, or transformed to `WGS84`/`EPSG:4326` when georeferenced).
- **Plot-based land-cover analysis**: Pass a GeoJSON `FeatureCollection` or list of named plot polygons via `plots_json` to compute per-plot class composition, dominant class, and cross-plot comparison (`min_pct`, `max_pct`, `mean_pct`, `range_pct`, and rankings) in `plot_analysis.json`.

## Backbones

- `resnet101`: torchvision ResNet-101 encoder.
- `xception`: timm Xception encoder (`timm:xception41` by default).

Both require trained DeepLabV3+ weights matching the selected backbone and five output classes.
