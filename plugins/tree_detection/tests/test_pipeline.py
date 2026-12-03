"""End-to-end tests: payload -> detect -> analyze -> execution_result."""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from datetime import datetime, timezone

import yaml

try:
    import jsonschema
except ImportError:  # pragma: no cover
    jsonschema = None

from treedet.detection import detect_trees
from treedet.errors import PluginExecutionError, UnsupportedFormatError
from treedet.models import BBox, DetectionInput
from treedet.output import to_execution_result
from treedet.pipeline import analyze, model_config_of, parse_payload

PLUGIN_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REPO_ROOT = os.path.dirname(os.path.dirname(PLUGIN_DIR))
NOW = datetime(2026, 9, 21, 9, 0, tzinfo=timezone.utc)


def fake_detector(image_path, model_config):
    """Three crowns: two confident ones near the image center, one weak one."""
    return (
        (BBox(x_min=1990, y_min=1490, x_max=2010, y_max=1510), 0.9),
        (BBox(x_min=2100, y_min=1500, x_max=2120, y_max=1520), 0.8),
        (BBox(x_min=100, y_min=100, x_max=120, y_max=120), 0.1),
    )


class PipelineTest(unittest.TestCase):
    def setUp(self) -> None:
        with open(os.path.join(PLUGIN_DIR, "plugin.yaml"), encoding="utf-8") as f:
            self.payload = yaml.safe_load(f)["examples"]["payload"]
        self.tmp = tempfile.TemporaryDirectory()
        self.image = os.path.join(self.tmp.name, "DJI_0042.JPG")
        with open(self.image, "wb") as f:
            f.write(b"not a real jpeg; the fake detector never reads it")
        self.payload["target"]["image_path"] = self.image

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def run_pipeline(self, detector=fake_detector):
        request = parse_payload(self.payload)
        detection = detect_trees(
            request.detection_input,
            {**model_config_of(request.parameters), "detector": "fake"},
            detectors={"fake": detector},
        )
        return analyze(request, detection, NOW, "0.1.0")

    def test_fixture_payload_produces_valid_result(self) -> None:
        output = self.run_pipeline()
        self.assertEqual(output.status, "success")
        self.assertEqual(output.statistics["total_trees"], 2)
        self.assertEqual(output.statistics["removed_low_confidence"], 1)
        self.assertEqual(len(json.loads(output.geojson)["features"]), 2)

        result = to_execution_result(output, "exec_1", 10, {"tree_points": "/tmp/a.geojson"})
        self.assertEqual(result["metrics"]["tree_count"], 2)
        self.assertEqual(result["metrics"]["tree_density_unit"], "per_ha")
        self.assertIsNone(result["error"])

    def test_stub_detector_is_reported_as_warning(self) -> None:
        # The fixture payload asks for the real detector, so the stub is requested here.
        request = parse_payload(self.payload)
        detection = detect_trees(request.detection_input, {"detector": "stub"})
        output = analyze(request, detection, NOW, "0.1.0")
        self.assertEqual(output.status, "partial")
        result = to_execution_result(output, "exec_1", 10, {})
        self.assertEqual(result["status"], "warning")
        self.assertEqual(result["metrics"]["tree_count"], 0)

    def test_missing_image_raises_plugin_error(self) -> None:
        missing = DetectionInput(image_path=self.image + ".png", image_id="x", project_id="p")
        with self.assertRaises(PluginExecutionError):
            detect_trees(missing, {"detector": "stub"})

    def test_unsupported_format_raises(self) -> None:
        bad = DetectionInput(image_path="photo.bmp", image_id="x", project_id="p")
        with self.assertRaises(UnsupportedFormatError):
            detect_trees(bad, {"detector": "stub"})

    def test_missing_gps_raises_plugin_error(self) -> None:
        del self.payload["target"]["metadata"]["gps"]
        with self.assertRaises(PluginExecutionError):
            parse_payload(self.payload)

    def test_missing_gps_without_aoi_also_raises_plugin_error(self) -> None:
        del self.payload["target"]["metadata"]["gps"]
        self.payload.pop("aoi", None)
        with self.assertRaises(PluginExecutionError):
            parse_payload(self.payload)

    def test_metadata_gsd_overrides_fallback_in_model_config(self) -> None:
        request = parse_payload(self.payload)
        config = model_config_of(request.parameters, gsd_m=request.georef.gsd_m)
        self.assertAlmostEqual(config["gsd_cm"], 2.7)

    def test_gsd_estimated_from_altitude_when_gsd_m_absent(self) -> None:
        del self.payload["target"]["metadata"]["gsd_m"]
        self.payload["target"]["metadata"]["relative_altitude"] = 80.0
        request = parse_payload(self.payload)
        # 80m * (36/24) / 4000px = 0.03 m/px (3.0 cm/px)
        self.assertAlmostEqual(request.georef.gsd_m, 0.03)

    def test_gsd_falls_back_to_parameter_when_altitude_is_high_asl(self) -> None:
        del self.payload["target"]["metadata"]["gsd_m"]
        self.payload["target"]["metadata"]["altitude"] = 1200.0
        request = parse_payload(self.payload)
        self.assertAlmostEqual(request.georef.gsd_m, 0.02)

    def test_malformed_payload_and_metadata_raise_plugin_error(self) -> None:
        with self.assertRaises(PluginExecutionError):
            parse_payload("not-a-mapping")  # type: ignore[arg-type]

        bad_res = {**self.payload, "target": {**self.payload["target"], "metadata": {"gps": {"lat": 0, "lon": 0}, "resolution": [0, 100]}}}
        with self.assertRaises(PluginExecutionError):
            parse_payload(bad_res)

        bad_gps = {**self.payload, "target": {**self.payload["target"], "metadata": {"gps": {"lat": 0}, "resolution": [100, 100]}}}
        with self.assertRaises(PluginExecutionError):
            parse_payload(bad_gps)

        empty_path = {**self.payload, "target": {**self.payload["target"], "image_path": "  "}}
        with self.assertRaises(PluginExecutionError):
            parse_payload(empty_path)


class CliAndSchemaContractTest(unittest.TestCase):
    """CLI error isolation and official YAML schema compliance."""

    def test_cli_writes_failure_yaml_on_corrupt_payload(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            bad_input = os.path.join(tmp, "bad.yaml")
            out_result = os.path.join(tmp, "result.yaml")
            with open(bad_input, "w", encoding="utf-8") as f:
                f.write("- not\n- a\n- mapping\n")
            proc = subprocess.run(
                [sys.executable, os.path.join(PLUGIN_DIR, "main.py"), "--input", bad_input, "--output", out_result],
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 1)
            with open(out_result, encoding="utf-8") as handle:
                result = yaml.safe_load(handle)
            self.assertEqual(result["status"], "failure")
            self.assertTrue(result["error"])
            if jsonschema is not None:
                with open(
                    os.path.join(REPO_ROOT, "schemas", "execution_result.schema.yaml"),
                    encoding="utf-8",
                ) as handle:
                    schema = yaml.safe_load(handle)
                jsonschema.validate(result, schema)

    @unittest.skipIf(jsonschema is None, "jsonschema not installed")
    def test_plugin_yaml_and_examples_match_platform_schemas(self) -> None:
        with open(os.path.join(PLUGIN_DIR, "plugin.yaml"), encoding="utf-8") as handle:
            plugin_doc = yaml.safe_load(handle)
        for schema_name, instance in (
            ("plugin.schema.yaml", plugin_doc),
            ("execution_payload.schema.yaml", plugin_doc["examples"]["payload"]),
            ("execution_result.schema.yaml", plugin_doc["examples"]["result"]),
        ):
            with open(os.path.join(REPO_ROOT, "schemas", schema_name), encoding="utf-8") as handle:
                schema = yaml.safe_load(handle)
            jsonschema.validate(instance, schema)


if __name__ == "__main__":
    unittest.main()
