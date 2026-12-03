"""Feature 1 - Tree Detection."""

import os
import time
from collections.abc import Mapping, Sequence
from functools import reduce
from typing import Any

from .detectors import DETECTORS, Detector, RawBox
from .errors import PluginExecutionError, UnsupportedFormatError
from .models import BBox, DetectionInput, DetectionOutput, TreeDetection

SUPPORTED_EXTENSIONS = frozenset({".jpg", ".jpeg", ".png", ".tif", ".tiff"})


def make_detection_id(image_id: str, model_name: str, sequence: int) -> str:
    """Build the detection id as ``{image_id}-{model_name}-{sequence}``."""
    return f"{image_id}-{model_name}-{sequence:04d}"


def iou(a: BBox, b: BBox) -> float:
    """Intersection over union of two boxes (0.0 when they do not overlap)."""
    inter_w = max(0.0, min(a.x_max, b.x_max) - max(a.x_min, b.x_min))
    inter_h = max(0.0, min(a.y_max, b.y_max) - max(a.y_min, b.y_min))
    inter = inter_w * inter_h
    union = a.area_px + b.area_px - inter
    return inter / union if union > 0 else 0.0


def _inside_fraction(inner: BBox, outer: BBox) -> float:
    """Fraction of ``inner`` box area covered by ``outer``."""
    inter_w = max(0.0, min(inner.x_max, outer.x_max) - max(inner.x_min, outer.x_min))
    inter_h = max(0.0, min(inner.y_max, outer.y_max) - max(inner.y_min, outer.y_min))
    return (inter_w * inter_h) / inner.area_px if inner.area_px > 0 else 0.0


def deduplicate(
    boxes: Sequence[RawBox], iou_threshold: float, containment_threshold: float = 0.60
) -> tuple[RawBox, ...]:
    """Drop IoU duplicates (highest confidence wins) and sub-boxes nested inside a whole crown."""

    by_area = sorted(boxes, key=lambda box: box[0].area_px, reverse=True)

    def keep_outer_crown(kept: tuple[RawBox, ...], candidate: RawBox) -> tuple[RawBox, ...]:
        # Prefer a whole-crown box over nested sub-boxes or tiny branch fragments straddling its edge.
        for idx, outer in enumerate(kept):
            area_ratio = candidate[0].area_px / outer[0].area_px if outer[0].area_px > 0 else 1.0
            inside = _inside_fraction(candidate[0], outer[0])
            if (area_ratio < 0.70 and inside >= containment_threshold) or (
                area_ratio < 0.25 and inside >= 0.45
            ):
                # Keep any real whole-crown box over nested sub-boxes and boost its confidence.
                if outer[1] >= 0.18 or outer[1] >= 0.65 * candidate[1]:
                    if candidate[1] > outer[1]:
                        merged = (outer[0], candidate[1])
                        return (*kept[:idx], merged, *kept[idx + 1 :])
                    return kept
        return (*kept, candidate)

    crowns = reduce(keep_outer_crown, by_area, ())

    def keep_by_iou(kept: tuple[RawBox, ...], box: RawBox) -> tuple[RawBox, ...]:
        for idx, other in enumerate(kept):
            if iou(box[0], other[0]) > iou_threshold:
                # Among overlapping boxes with similar confidence, prefer the larger whole-crown box.
                if box[0].area_px > other[0].area_px * 1.25 and box[1] >= 0.80 * other[1]:
                    return (*kept[:idx], (box[0], max(box[1], other[1])), *kept[idx + 1 :])
                return kept
        return (*kept, box)

    by_conf = sorted(crowns, key=lambda box: box[1], reverse=True)
    return tuple(sorted(reduce(keep_by_iou, by_conf, ()), key=lambda box: box[1], reverse=True))


def to_detections(
    boxes: Sequence[RawBox], image_id: str, model_name: str
) -> tuple[TreeDetection, ...]:
    """Give raw boxes stable ids. Pure."""
    return tuple(
        TreeDetection(
            detection_id=make_detection_id(image_id, model_name, index + 1),
            bbox=bbox,
            confidence=confidence,
        )
        for index, (bbox, confidence) in enumerate(boxes)
    )


def detect_trees(
    input_data: DetectionInput,
    model_config: Mapping[str, Any],
    detectors: Mapping[str, Detector] = DETECTORS,
) -> DetectionOutput:
    """Detect tree crowns in one RGB image.

    ``model_config`` keys: ``detector`` (name in ``detectors``), ``iou_threshold``,
    plus anything the detector itself needs (model path, ``tile_size``, device).

    Raises ``PluginExecutionError`` when the image is missing or the detector is
    unknown, and ``UnsupportedFormatError`` for an unsupported file type.
    This is the only public function with I/O, because the detector reads the image.
    """
    extension = os.path.splitext(input_data.image_path)[1].lower()
    if extension not in SUPPORTED_EXTENSIONS:
        raise UnsupportedFormatError(f"Unsupported image format: '{extension or '(none)'}'")
    if not os.path.isfile(input_data.image_path):
        raise PluginExecutionError(f"Image not found: {input_data.image_path}")

    detector_name = str(model_config.get("detector", "stub"))
    detector = detectors.get(detector_name)
    if detector is None:
        raise PluginExecutionError(f"Unknown detector: '{detector_name}'")

    started = time.perf_counter()
    raw_boxes = detector(input_data.image_path, model_config)
    unique_boxes = deduplicate(raw_boxes, float(model_config.get("iou_threshold", 0.5)))
    elapsed = time.perf_counter() - started

    return DetectionOutput(
        detections=to_detections(unique_boxes, input_data.image_id, detector_name),
        image_id=input_data.image_id,
        model_name=detector_name,
        processing_time_s=elapsed,
    )
