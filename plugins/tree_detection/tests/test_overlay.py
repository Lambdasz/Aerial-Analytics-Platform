"""Tests for annotated PNG overlay rendering, WGS84 bounds, and YAML configuration."""

import os
import tempfile
import unittest

try:
    import cv2
    import numpy as np
except ImportError:
    cv2 = None

from treedet.location import geo_to_pixel, image_bounds, pixel_to_geo
from treedet.models import BBox, GeoCoordinate, ImageGeoreference, TreeDetection
from treedet.output import to_execution_result
from treedet.overlay import load_config, render_detection_overlay
from treedet.pipeline import analyze, parse_payload
from datetime import datetime, timezone


class GeorefInverseAndBoundsTest(unittest.TestCase):
    def test_geo_to_pixel_inverts_pixel_to_geo_with_rotation(self) -> None:
        georef = ImageGeoreference(
            center=GeoCoordinate(latitude=-1.2445, longitude=116.8535),
            gsd_m=0.05,
            width_px=1000,
            height_px=800,
            rotation_deg=35.0,
        )
        coord = pixel_to_geo(250.0, 620.0, georef)
        px, py = geo_to_pixel(coord, georef)
        self.assertAlmostEqual(px, 250.0, places=4)
        self.assertAlmostEqual(py, 620.0, places=4)

    def test_image_bounds_enclose_center(self) -> None:
        georef = ImageGeoreference(
            center=GeoCoordinate(latitude=-1.2445, longitude=116.8535),
            gsd_m=0.05,
            width_px=1000,
            height_px=800,
        )
        min_lon, min_lat, max_lon, max_lat = image_bounds(georef)
        self.assertLess(min_lon, georef.center.longitude)
        self.assertGreater(max_lon, georef.center.longitude)
        self.assertLess(min_lat, georef.center.latitude)
        self.assertGreater(max_lat, georef.center.latitude)


class YamlConfigTest(unittest.TestCase):
    def test_default_config_yaml_loads_required_sections(self) -> None:
        cfg = load_config()
        self.assertIn("detection", cfg)
        self.assertIn("overlay", cfg)
        self.assertEqual(cfg["overlay"]["format"], "image/png")


@unittest.skipIf(cv2 is None, "numpy and opencv-python-headless are not installed")
class OverlayRenderTest(unittest.TestCase):
    def test_renders_real_png_with_boxes_and_aoi(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            src = os.path.join(tmp, "src.png")
            out = os.path.join(tmp, "overlay.png")
            base = np.full((256, 256, 3), (30, 30, 30), np.uint8)
            cv2.imwrite(src, base)

            georef = ImageGeoreference(
                center=GeoCoordinate(latitude=0.0, longitude=0.0),
                gsd_m=0.1,
                width_px=256,
                height_px=256,
            )
            det = TreeDetection(
                detection_id="img-test-0001",
                bbox=BBox(x_min=80, y_min=80, x_max=140, y_max=140),
                confidence=0.91,
                center=GeoCoordinate(latitude=0.0, longitude=0.0),
                area_m2=36.0,
            )
            aoi = {
                "type": "Polygon",
                "coordinates": [
                    [
                        [-0.00005, -0.00005],
                        [0.00005, -0.00005],
                        [0.00005, 0.00005],
                        [-0.00005, 0.00005],
                        [-0.00005, -0.00005],
                    ]
                ],
            }
            render_detection_overlay(
                src, (det,), georef, out, model_name="opencv_watershed", aoi_geometry=aoi
            )

            rendered = cv2.imread(out, cv2.IMREAD_COLOR)
            self.assertIsNotNone(rendered)
            self.assertEqual(rendered.shape, (256, 256, 3))
            # Rendered overlay must differ from the blank source image.
            self.assertGreater(int(np.count_nonzero(rendered != base)), 100)


if __name__ == "__main__":
    unittest.main()
