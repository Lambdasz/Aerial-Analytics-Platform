import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import numpy as np
import yaml

ROOT = Path(__file__).parents[1]
MAIN = ROOT / "main.py"
sys.path.insert(0, str(ROOT))
from main import (  # noqa: E402
    build_analysis_mask,
    build_boundary_geojson,
    georeference_boundary,
    calculate_metrics,
    parse_classes,
    report_progress,
)
from core.classify import (  # noqa: E402
    apply_confidence_threshold,
    default_model_config,
    load_checkpoint_state_dict,
    load_rgb,
)
from core.geo import aoi_pixel_mask
from core.models import FilteredMask
from core.payload import build_input_from_payload
from core.scale import resolve_gsd
from core.statistics import compute_class_statistics
from core.vector import generate_boundary_vector


class ContractTests(unittest.TestCase):
    def test_manifest_declares_deeplabv3plus_backbones(self):
        manifest = yaml.safe_load((ROOT / "plugin.yaml").read_text(encoding="utf-8"))
        model = json.loads((ROOT / "model.json").read_text(encoding="utf-8"))
        self.assertEqual(manifest["runtime"]["type"], "python")
        self.assertEqual(model["family"], "DeepLabV3+")
        self.assertEqual(
            model["supported_backbones"], ["resnet101", "xception"]
        )

    def test_healthcheck_returns_contract_json(self):
        proc = subprocess.run(
            [sys.executable, str(MAIN), "--healthcheck"],
            capture_output=True,
            text=True,
            check=False,
        )
        info = json.loads(proc.stdout)
        self.assertEqual(info["plugin_id"], "rgb-landcover-classification")
        self.assertIn(info["status"], {"healthy", "unhealthy"})
        self.assertIn("model_family", info["details"])

    def test_invalid_backbone_is_rejected_before_inference(self):
        proc = subprocess.run(
            [sys.executable, str(MAIN), "--validate-parameters", '{"backbone":"invalid"}'],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("backbone", proc.stderr)

    def test_custom_classes_must_match_model_class_count(self):
        classes = [{"id": index, "name": f"class_{index}", "color": "#112233"} for index in range(1, 6)]
        self.assertEqual(parse_classes(json.dumps(classes))[0]["id"], 1)
        with self.assertRaises(ValueError):
            parse_classes(json.dumps(classes[:4]))

        classes[0]["id"] = 10
        with self.assertRaises(ValueError):
            parse_classes(json.dumps(classes))

    def test_aoi_pixel_bbox_limits_analysis(self):
        mask = build_analysis_mask(
            {"type": "geojson_polygon", "geometry": {"type": "Polygon", "coordinates": [[[1, 1], [3, 1], [3, 3], [1, 3], [1, 1]]]}},
            4,
            4,
            {},
        )
        self.assertEqual(sum(sum(row) for row in mask), 4)

    def test_area_metrics_use_gsd_and_aoi(self):
        metrics = calculate_metrics([[1, 1], [2, 0]], 0.5, [[True, True], [True, False]])
        self.assertEqual(metrics["total_pixels_analyzed"], 3)
        self.assertEqual(metrics["vegetation_area_m2"], 0.5)
        self.assertEqual(metrics["bare_soil_area_m2"], 0.25)

    def test_custom_class_statistics_preserve_area_and_standard_keys(self):
        classes = [{"id": index, "name": f"custom_{index}", "color": "#112233"} for index in range(1, 6)]
        metrics = calculate_metrics([[1, 2]], 2.0, [[True, True]], classes)
        self.assertIsNone(metrics["vegetation_pct"])
        self.assertNotIn("custom_1_area_m2", metrics)

    def test_progress_protocol_is_json_and_monotonic(self):
        with tempfile.TemporaryFile(mode="w+") as stream:
            report_progress("job-1", 10, "loading", stream)
            report_progress("job-1", 90, "writing", stream)
            stream.seek(0)
            lines = stream.read().splitlines()
        events = [json.loads(line.removeprefix("PROGRESS:")) for line in lines]
        self.assertEqual([event["percent"] for event in events], [10, 90])
        self.assertEqual(events[0]["job_id"], "job-1")

    def test_boundary_artifact_uses_pixel_coordinates(self):
        boundary = build_boundary_geojson([[1, 0], [1, 2]], [{"id": 1, "name": "vegetation", "color": "#112233"}], [[True, True], [True, True]])
        self.assertEqual(boundary["coordinate_system"], "pixel")
        self.assertEqual(boundary["features"][0]["properties"]["class_name"], "vegetation")

    def test_boundary_is_transformed_to_wgs84_from_image_bounds(self):
        boundary = build_boundary_geojson(
            [[1, 0], [1, 2]],
            [{"id": 1, "name": "vegetation", "color": "#112233"}],
            [[True, True], [True, True]],
        )
        transformed = georeference_boundary(
            boundary, {"bounds": [100.0, -2.0, 102.0, 0.0], "crs": "EPSG:4326"}, 2, 2
        )
        self.assertEqual(transformed["coordinate_system"], "WGS84")
        self.assertEqual(transformed["features"][0]["geometry"]["coordinates"][0][0], [100.0, 0.0])

    def test_georeferenced_boundary_rejects_non_wgs84_crs(self):
        boundary = {"type": "FeatureCollection", "features": []}
        with self.assertRaises(ValueError):
            georeference_boundary(boundary, {"bounds": [0, 0, 1, 1], "crs": "EPSG:32750"}, 2, 2)

    def test_public_core_api_is_available_for_plugin_host(self):
        self.assertTrue(callable(load_rgb))
        self.assertTrue(callable(default_model_config))
        self.assertTrue(callable(aoi_pixel_mask))
        self.assertTrue(callable(resolve_gsd))
        self.assertTrue(callable(compute_class_statistics))
        self.assertTrue(callable(generate_boundary_vector))

    def test_public_confidence_api_preserves_mask_contract(self):
        result = apply_confidence_threshold(
            np.array([[1, 2], [0, 3]], dtype=np.uint8),
            np.array([[0.9, 0.1], [0.2, 0.8]], dtype=np.float32),
            0.5,
        )
        self.assertIsInstance(result, FilteredMask)
        self.assertEqual(result.class_mask.tolist(), [[1, 0], [0, 3]])

    def test_public_payload_adapter_reads_standard_payload(self):
        result = build_input_from_payload(
            {
                "execution_id": "job-1",
                "target": {"image_path": "image.jpg", "mime_type": "image/jpeg", "metadata": {"resolution": [2, 2]}},
                "parameters": {},
            },
            "runs/job-1",
        )
        self.assertEqual(result.execution_id, "job-1")
        self.assertEqual(result.image_path, "image.jpg")

    def test_checkpoint_loader_accepts_training_metadata_wrapper(self):
        state = {"layer.weight": object()}
        self.assertIs(load_checkpoint_state_dict({"state_dict": state, "backbone": "resnet101"}), state)
        self.assertIs(load_checkpoint_state_dict(state), state)

    def test_resolve_gsd_auto_from_wgs84_bounds_and_optics(self):
        # Explicit parameter wins
        s1 = resolve_gsd({"gsd_m_per_px": 0.25}, {"resolution": [100, 100]}, "img.jpg")
        self.assertEqual((s1.gsd_m_per_px, s1.source, s1.confidence), (0.25, "explicit_parameter", "measured"))

        # Auto from WGS84 georeference bounds (~0.001 deg over 100 px -> ~1.11 m/px near equator)
        meta_geo = {
            "resolution": [100, 100],
            "georeference": {"crs": "EPSG:4326", "bounds": [116.0, -1.001, 116.001, -1.0]},
        }
        s2 = resolve_gsd({"gsd_m_per_px": 0}, meta_geo, "img.jpg")
        self.assertEqual(s2.source, "raster_crs")
        self.assertEqual(s2.confidence, "estimated")
        self.assertAlmostEqual(s2.gsd_m_per_px, 1.109, delta=0.05)

        # Auto from camera optics metadata (Phantom 4 Pro @ 100m -> ~0.02741 m/px)
        meta_opt = {
            "resolution": [5472, 3648],
            "altitude": 100.0,
            "sensor_width_mm": 13.2,
            "focal_length_mm": 8.8,
        }
        s3 = resolve_gsd({}, meta_opt, "img.jpg")
        self.assertEqual(s3.source, "optics_metadata")
        self.assertAlmostEqual(s3.gsd_m_per_px, 0.027412, places=4)

        # Fallback when no scale info exists
        s4 = resolve_gsd({}, {}, "img.jpg")
        self.assertIsNone(s4.gsd_m_per_px)
        self.assertEqual(s4.source, "none")

    def test_aoi_supports_wgs84_multipolygon_holes_and_bbox(self):
        # WGS84 left-half AOI on 4x4 image
        metadata = {"georeference": {"crs": "EPSG:4326", "bounds": [100.0, -2.0, 104.0, 2.0]}}
        wgs84_aoi = {
            "type": "geojson_polygon",
            "geometry": {
                "type": "Polygon",
                "coordinates": [[[100.0, 2.0], [102.0, 2.0], [102.0, -2.0], [100.0, -2.0], [100.0, 2.0]]],
            },
        }
        mask = build_analysis_mask(wgs84_aoi, 4, 4, metadata)
        self.assertEqual(sum(sum(row) for row in mask), 8)
        self.assertTrue(all(row[0] and row[1] and not row[2] and not row[3] for row in mask))

        # Polygon with interior hole (4x4 outer minus 2x2 center hole = 12 pixels)
        hole_aoi = {
            "type": "geojson_polygon",
            "geometry": {
                "type": "Polygon",
                "coordinates": [
                    [[0, 0], [4, 0], [4, 4], [0, 4], [0, 0]],
                    [[1, 1], [3, 1], [3, 3], [1, 3], [1, 1]],
                ],
            },
        }
        hole_mask = build_analysis_mask(hole_aoi, 4, 4, {})
        self.assertEqual(sum(sum(row) for row in hole_mask), 12)

        # geojson_bbox
        bbox_mask = build_analysis_mask({"type": "geojson_bbox", "bbox": [1, 1, 3, 3]}, 4, 4, {})
        self.assertEqual(sum(sum(row) for row in bbox_mask), 4)

    def test_boundary_traces_exact_contours_islands_and_holes(self):
        classes = [{"id": 1, "name": "vegetation", "color": "#2E7D32"}]
        # L-shape: 3 pixels -> contour has 6 unique vertices + closing vertex = 7 points
        l_labels = [[1, 0], [1, 1]]
        l_boundary = build_boundary_geojson(l_labels, classes, [[True, True], [True, True]], gsd=2.0)
        self.assertEqual(len(l_boundary["features"]), 1)
        feat = l_boundary["features"][0]
        self.assertEqual(feat["properties"]["area_px"], 3)
        self.assertEqual(feat["properties"]["area_m2"], 12.0)
        self.assertEqual(len(feat["geometry"]["coordinates"][0]), 7)

        # Two disconnected patches -> 2 Polygon features
        islands = [[1, 0, 1], [0, 0, 0], [0, 0, 0]]
        island_boundary = build_boundary_geojson(islands, classes, [[True] * 3 for _ in range(3)])
        self.assertEqual(len(island_boundary["features"]), 2)

        # Donut shape (3x3 with center hole) -> 1 Polygon with outer ring + 1 hole ring, area_px == 8
        donut = [[1, 1, 1], [1, 0, 1], [1, 1, 1]]
        donut_boundary = build_boundary_geojson(donut, classes, [[True] * 3 for _ in range(3)])
        self.assertEqual(len(donut_boundary["features"]), 1)
        self.assertEqual(len(donut_boundary["features"][0]["geometry"]["coordinates"]), 2)
        self.assertEqual(donut_boundary["features"][0]["properties"]["area_px"], 8)

    def test_plot_based_landcover_analysis_and_comparison(self):
        from core.plots import analyze_plots, parse_plots
        from main import DEFAULT_CLASSES, validate_parameters

        # 4x4 scene: left half vegetation (1), right half bare_soil (2)
        labels = np.array(
            [
                [1, 1, 2, 2],
                [1, 1, 2, 2],
                [1, 1, 2, 2],
                [1, 1, 2, 2],
            ],
            dtype=np.uint8,
        )
        conf = np.full((4, 4), 0.9, dtype=np.float32)
        analysis_mask = np.ones((4, 4), dtype=bool)
        plots_fc = {
            "type": "FeatureCollection",
            "features": [
                {
                    "type": "Feature",
                    "id": "plot_west",
                    "properties": {"name": "West Plot"},
                    "geometry": {"type": "Polygon", "coordinates": [[[0, 0], [2, 0], [2, 4], [0, 4], [0, 0]]]},
                },
                {
                    "type": "Feature",
                    "id": "plot_east",
                    "properties": {"name": "East Plot"},
                    "geometry": {"type": "Polygon", "coordinates": [[[2, 0], [4, 0], [4, 4], [2, 4], [2, 0]]]},
                },
            ],
        }
        raw_plots = json.dumps(plots_fc)
        validate_parameters({"plots_json": raw_plots})
        plots = parse_plots(raw_plots)
        report = analyze_plots(labels, conf, analysis_mask, plots, DEFAULT_CLASSES, 0.5, 4, 4)

        self.assertEqual(report["plot_count"], 2)
        west = next(p for p in report["plots"] if p["plot_id"] == "plot_west")
        east = next(p for p in report["plots"] if p["plot_id"] == "plot_east")
        self.assertEqual(west["dominant_class"], "vegetation")
        self.assertEqual(west["total_area_m2"], 2.0)
        self.assertEqual(east["dominant_class"], "bare_soil")
        self.assertEqual(report["comparison"]["by_class"]["vegetation"]["highest_plot"], "plot_west")
        self.assertEqual(report["comparison"]["by_class"]["vegetation"]["lowest_plot"], "plot_east")
        self.assertEqual(report["comparison"]["by_class"]["vegetation"]["range_pct"], 100.0)

        with self.assertRaises(ValueError):
            validate_parameters({"plots_json": '{"type":"Invalid"}'})

    def test_outputs_and_parameters_contracts_include_plot_analysis(self):
        contract = yaml.safe_load((ROOT / "plugin.yaml").read_text(encoding="utf-8"))
        param_names = {p["name"] for p in contract["parameters"]}
        artifact_keys = {a["key"] for a in contract["outputs"]["artifacts"]}
        self.assertIn("plots_json", param_names)
        self.assertIn("tile_size", param_names)
        self.assertIn("tile_overlap", param_names)
        self.assertIn("grid_rows", param_names)
        self.assertIn("grid_cols", param_names)
        self.assertIn("plot_analysis", artifact_keys)

    def test_tiled_inference_and_checkpoint_preprocessing(self):
        import torch
        from core.classify import extract_checkpoint_preprocessing, predict_tiled_probabilities

        prep = extract_checkpoint_preprocessing(
            {"normalization": {"mean": [0.485, 0.456, 0.406], "std": [0.229, 0.224, 0.225], "scale": 255.0}, "input_size": 512}
        )
        self.assertEqual(prep["input_size"], 512)
        self.assertEqual(prep["mean"], [0.485, 0.456, 0.406])

        # Dummy pixel-wise model: predicts class 0 where green > red, class 1 otherwise
        class DummyModel(torch.nn.Module):
            def forward(self, x):
                r, g = x[:, 0:1], x[:, 1:2]
                return torch.cat([g - r, r - g, torch.zeros_like(r), torch.zeros_like(r), torch.zeros_like(r)], dim=1)

        rgb = np.zeros((100, 100, 3), dtype=np.uint8)
        rgb[:, :50] = [20, 200, 20]   # green left
        rgb[:, 50:] = [200, 20, 20]   # red right
        probs, tiles = predict_tiled_probabilities(DummyModel(), rgb, tile_size=64, tile_overlap=16, preprocessing={"scale": 255.0})
        self.assertEqual(probs.shape, (5, 100, 100))
        self.assertEqual(tiles, 4)
        preds = probs.argmax(axis=0)
        self.assertTrue((preds[:, :50] == 0).all())
        self.assertTrue((preds[:, 50:] == 1).all())

    def test_auto_grid_subarea_division(self):
        from core.plots import analyze_plots, build_grid_plots
        from main import DEFAULT_CLASSES

        plots = build_grid_plots(4, 4, 2, 2)
        self.assertEqual([p["plot_id"] for p in plots], ["grid_r1_c1", "grid_r1_c2", "grid_r2_c1", "grid_r2_c2"])
        labels = np.array([[1, 1, 2, 2], [1, 1, 2, 2], [3, 3, 4, 4], [3, 3, 4, 4]], dtype=np.uint8)
        report = analyze_plots(labels, None, np.ones((4, 4), dtype=bool), plots, DEFAULT_CLASSES, 1.0, 4, 4)
        self.assertEqual(report["plot_count"], 4)
        dom = {p["plot_id"]: p["dominant_class"] for p in report["plots"]}
        self.assertEqual(
            dom,
            {"grid_r1_c1": "vegetation", "grid_r1_c2": "bare_soil", "grid_r2_c1": "water", "grid_r2_c2": "built_up"},
        )

    def test_spectral_refinement_suppresses_false_water_and_recovers_roofs_and_soil(self):
        from core.classify import apply_spectral_refinement
        from main import DEFAULT_CLASSES

        # 2x2 pixels: green forest, red roof, warm tan soil, bright blue tin roof
        rgb = np.array(
            [
                [[55, 135, 50], [210, 95, 100]],
                [[180, 145, 95], [85, 165, 235]],
            ],
            dtype=np.uint8,
        )
        # Simulate a model falsely predicting water (index 2) everywhere
        probs = np.zeros((5, 2, 2), dtype=np.float32)
        probs[2] = 0.70
        probs[0] = 0.10
        probs[1] = 0.08
        probs[3] = 0.08
        probs[4] = 0.04
        refined = apply_spectral_refinement(probs, rgb, DEFAULT_CLASSES)
        preds = refined.argmax(axis=0) + 1  # 1=veg, 2=bare_soil, 3=water, 4=built_up
        self.assertEqual(preds[0, 0], 1)  # vegetation
        self.assertEqual(preds[0, 1], 4)  # red roof -> built_up
        self.assertEqual(preds[1, 0], 2)  # warm tan earth -> bare_soil
        self.assertEqual(preds[1, 1], 4)  # bright blue tin roof -> built_up

    def test_wgs84_georeference_fallback_from_gps_and_altitude(self):
        from core.geo import resolve_wgs84_georeference

        meta = {"gps": {"lat": -1.24, "lon": 116.85}, "altitude": 100.0, "resolution": [3000, 3000]}
        s = resolve_gsd({}, meta, "drone.jpg")
        self.assertEqual(s.source, "altitude_hfov")
        self.assertGreater(s.gsd_m_per_px, 0.03)

        geo = resolve_wgs84_georeference(meta, s.gsd_m_per_px, 3000, 3000)
        self.assertIsNotNone(geo)
        self.assertEqual(geo["crs"], "EPSG:4326")
        b = geo["bounds"]
        self.assertTrue(-180.0 <= b[0] < 116.85 < b[2] <= 180.0)
        self.assertTrue(-90.0 <= b[1] < -1.24 < b[3] <= 90.0)

        # No georeference and no GPS -> None (so pixel GeoJSON is not emitted to Map Explorer)
        self.assertIsNone(resolve_wgs84_georeference({}, None, 3000, 3000))

        # Explicit image_bounds override works even without GPS
        geo_ov = resolve_wgs84_georeference({}, None, 3000, 3000, image_bounds_param="116.85,-1.242,116.852,-1.240")
        self.assertEqual(geo_ov, {"crs": "EPSG:4326", "bounds": [116.85, -1.242, 116.852, -1.24]})

    def test_train_label_encoding_and_mask_smoothing(self):
        from core.classify import smooth_label_mask
        from train import IGNORE_INDEX, encode_label_mask

        raw_mask = np.array([[0, 1, 2], [3, 4, 5]], dtype=np.uint8)
        encoded = encode_label_mask(raw_mask)
        self.assertEqual(encoded.tolist(), [[IGNORE_INDEX, 0, 1], [2, 3, 4]])

        # Isolated single-pixel speckle in center of 3x3 vegetation gets smoothed to vegetation (1)
        noisy = np.array([[1, 1, 1], [1, 4, 1], [1, 1, 1]], dtype=np.uint8)
        clean = smooth_label_mask(noisy, 5)
        self.assertEqual(clean[1, 1], 1)

    def test_large_jagged_boundary_feature_stays_under_64kb(self):
        # Create a 400x400 checkerboard-edged blob that would otherwise produce thousands of vertices
        h, w = 400, 400
        labels = np.zeros((h, w), dtype=np.uint8)
        yy, xx = np.ogrid[:h, :w]
        radius = 120 + 15 * np.sin(np.arctan2(yy - 200, xx - 200) * 40)
        labels[((xx - 200) ** 2 + (yy - 200) ** 2) < radius**2] = 1
        boundary = build_boundary_geojson(
            labels,
            [{"id": 1, "name": "vegetation", "color": "#2E7D32"}],
            np.ones((h, w), dtype=bool),
        )
        geo = georeference_boundary(
            boundary,
            {"crs": "EPSG:4326", "bounds": [116.85, -1.242, 116.852, -1.240]},
            w,
            h,
        )
        self.assertGreaterEqual(len(geo["features"]), 1)
        for feat in geo["features"]:
            size_bytes = len(json.dumps(feat).encode("utf-8"))
            self.assertLess(size_bytes, 64 * 1024)

    def test_load_manifest_reads_plugin_yaml_without_manifest_json(self):
        from main import load_manifest

        self.assertTrue((ROOT / "plugin.yaml").is_file())
        self.assertFalse((ROOT / "manifest.json").exists())
        manifest = load_manifest()
        self.assertEqual(manifest["metadata"]["id"], "rgb-landcover-classification")

    def test_cli_writes_yaml_failure_on_missing_image(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            inp = tmp_dir / "payload.yaml"
            outp = tmp_dir / "result.yaml"
            inp.write_text(
                yaml.safe_dump(
                    {
                        "execution_id": "m8-missing-img",
                        "output_dir": str(tmp_dir / "out"),
                        "target": {
                            "image_path": str(tmp_dir / "missing.png"),
                            "mime_type": "image/png",
                            "metadata": {"resolution": [4, 4]},
                        },
                        "parameters": {"backbone": "resnet101"},
                    },
                    sort_keys=False,
                ),
                encoding="utf-8",
            )
            proc = subprocess.run(
                [sys.executable, str(MAIN), "--input", str(inp), "--output", str(outp)],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 1)
            raw_out = outp.read_text(encoding="utf-8")
            self.assertFalse(raw_out.lstrip().startswith("{"))
            parsed = yaml.safe_load(raw_out)
            self.assertEqual(parsed["execution_id"], "m8-missing-img")
            self.assertEqual(parsed["status"], "failure")
            self.assertIn("image not found", parsed["error"])

    def test_cli_writes_yaml_failure_on_empty_yaml_input(self):
        with tempfile.TemporaryDirectory() as tmp:
            tmp_dir = Path(tmp)
            inp = tmp_dir / "empty.yaml"
            outp = tmp_dir / "result.yaml"
            inp.write_text("", encoding="utf-8")
            proc = subprocess.run(
                [sys.executable, str(MAIN), "--input", str(inp), "--output", str(outp)],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 1)
            raw_out = outp.read_text(encoding="utf-8")
            self.assertFalse(raw_out.lstrip().startswith("{"))
            parsed = yaml.safe_load(raw_out)
            self.assertEqual(parsed["status"], "failure")
            self.assertTrue(parsed["error"])


if __name__ == "__main__":
    unittest.main()
