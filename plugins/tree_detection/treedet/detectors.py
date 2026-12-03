"""Detection backends for Module 7 (DeepForest primary, stub for offline pipeline tests).

A detector is ``(image_path, model_config) -> Sequence[RawBox]``. It returns crown boxes
in pixel coordinates with confidence scores; IDs, deduplication, filtering, and
georeferencing are handled by the rest of the pipeline.
"""

import contextlib
import importlib
import os
import sys
import warnings
from collections.abc import Callable, Iterable, Iterator, Mapping, Sequence
from functools import lru_cache
from typing import Any

from .errors import PluginExecutionError
from .models import BBox

RawBox = tuple[BBox, float]
Detector = Callable[[str, Mapping[str, Any]], Sequence[RawBox]]

DEFAULT_GSD_CM = 2.0
CONFIDENCE_DECIMALS = 3
DEEPFOREST_PRETRAINED = "weecology/deepforest-tree"
DEEPFOREST_GSD_CM = 10.0  # training resolution of the released DeepForest model
DEEPFOREST_PATCH_PX = 400
DEEPFOREST_PATCH_OVERLAP = 0.40
DEEPFOREST_SCALE_LIMITS = (0.08, 4.0)
MAX_CANOPY_BRIGHTNESS = 178.0
BLUE_DOMINANCE_MARGIN = 5.0
RED_ARTIFICIAL_MARGIN = 22.0
MAX_CROWN_ASPECT_RATIO = 2.4
MIN_CANOPY_TEXTURE = 55.0
LOW_CONF_THRESHOLD = 0.30
FLAT_GRASS_MAX_TEXTURE = 85.0
FLAT_GRASS_MIN_P10 = 110.0
MIN_CROWN_DIAMETER_M = 1.6
MIN_DRY_CROWN_PX = 120
MIN_DRY_TEXTURE = 140.0
MAX_DRY_P10 = 112.0
MIN_DRY_P90 = 95.0
MIN_DRY_CONFIDENCE = 0.30
HIGH_DRY_CONFIDENCE = 0.42
DRY_CORE_HSV_GREEN = 0.16

ScoredBox = tuple[float, float, float, float, float]
BoxPredictor = Callable[[Any], Iterable[ScoredBox]]


def stub_detector(image_path: str, model_config: Mapping[str, Any]) -> Sequence[RawBox]:
    """Placeholder returning no detections for offline pipeline tests (flagged as warning)."""
    return ()


def _require(module_name: str, hint: str = "") -> Any:
    """Import a detector dependency, or raise an actionable PluginExecutionError."""
    try:
        return importlib.import_module(module_name)
    except ImportError as exc:
        advice = hint or "run 'pip install -r requirements.txt'"
        raise PluginExecutionError(f"The detector needs '{module_name}': {advice}") from exc


def deepforest_scale(gsd_cm: float) -> float:
    """Resize factor that brings a photo to DeepForest's 10 cm/px training resolution."""
    low, high = DEEPFOREST_SCALE_LIMITS
    return min(high, max(low, gsd_cm / DEEPFOREST_GSD_CM))


def _rescaled_boxes(rows: Iterable[ScoredBox], scale: float) -> tuple[RawBox, ...]:
    """Map model boxes from the resized image back to original pixel coordinates."""
    return tuple(
        (
            BBox(
                x_min=x_min / scale,
                y_min=y_min / scale,
                x_max=x_max / scale,
                y_max=y_max / scale,
            ),
            round(min(1.0, max(0.0, score)), CONFIDENCE_DECIMALS),
        )
        for x_min, y_min, x_max, y_max, score in rows
        if x_max > x_min and y_max > y_min
    )


@lru_cache(maxsize=2)
def _deepforest_predictor(model_path: str) -> BoxPredictor:
    """Load the released DeepForest model or a fine-tuned checkpoint and return a predictor."""
    install_hint = "install it with 'pip install deepforest'"
    _require("torch", install_hint)
    deepforest_main = _require("deepforest.main", install_hint)

    try:
        if model_path:
            unset_data = {"train": {"csv_file": None}, "validation": {"csv_file": None}}
            model = deepforest_main.deepforest.load_from_checkpoint(
                model_path, map_location="cpu", config_args=unset_data
            )
        else:
            model = deepforest_main.deepforest()
            model.load_model(DEEPFOREST_PRETRAINED)
    except (OSError, RuntimeError, KeyError, ValueError) as exc:
        source = model_path or DEEPFOREST_PRETRAINED
        raise PluginExecutionError(f"Cannot load the DeepForest model {source}: {exc}") from exc
    model.create_trainer(enable_progress_bar=False, logger=False)

    def predict(rgb: Any, full_frame: bool = False) -> Iterable[ScoredBox]:
        # stdout belongs to the PROGRESS protocol; redirect DeepForest logs to stderr.
        with contextlib.redirect_stdout(sys.stderr), warnings.catch_warnings():
            warnings.simplefilter("ignore")
            if full_frame:
                frame = model.predict_image(image=rgb.astype("float32"))
            else:
                frame = model.predict_tile(
                    image=rgb.astype("float32"),
                    patch_size=DEEPFOREST_PATCH_PX,
                    patch_overlap=DEEPFOREST_PATCH_OVERLAP,
                )
        if frame is None:
            return ()
        return frame[["xmin", "ymin", "xmax", "ymax", "score"]].itertuples(index=False, name=None)

    return predict


def _enhance_contrast(bgr: Any, cv2: Any) -> Any:
    """Gentle LAB CLAHE to lift hazy/overcast aerial imagery before DeepForest inference."""
    lab = cv2.cvtColor(bgr, cv2.COLOR_BGR2LAB)
    l_ch, a_ch, b_ch = cv2.split(lab)
    clahe = cv2.createCLAHE(clipLimit=2.0, tileGridSize=(8, 8))
    return cv2.cvtColor(cv2.merge((clahe.apply(l_ch), a_ch, b_ch)), cv2.COLOR_LAB2BGR)


def core_hsv_green_ratio(bgr: Any, x1: int, y1: int, x2: int, y2: int, cv2: Any) -> float:
    """Fraction of green foliage pixels (HSV or Excess-Green) in the center 60% of a box."""
    dx, dy = int((x2 - x1) * 0.2), int((y2 - y1) * 0.2)
    core = bgr[max(y1, y1 + dy) : max(y1 + 1, y2 - dy), max(x1, x1 + dx) : max(x1 + 1, x2 - dx)]
    if core.size == 0:
        return 0.0
    hsv = cv2.cvtColor(core, cv2.COLOR_BGR2HSV)
    h_ch, s_ch, v_ch = hsv[:, :, 0], hsv[:, :, 1], hsv[:, :, 2]
    # OpenCV Hue: yellow/brown sits around 20-32; genuine green foliage starts at ~33.
    hsv_green = (h_ch >= 33) & (h_ch <= 95) & (s_ch >= 35) & (v_ch >= 25)
    b = core[:, :, 0].astype(float)
    g = core[:, :, 1].astype(float)
    r = core[:, :, 2].astype(float)
    exg_green = ((2.0 * g - r - b) >= 22.0) & (g > r + 6.0) & (g > b + 6.0)
    return float((hsv_green | exg_green).mean())


def _is_plausible_canopy(
    bgr: Any,
    bbox: BBox,
    confidence: float = 1.0,
    *,
    check_texture: bool = False,
    min_crown_px: int = 0,
) -> bool:
    """Reject non-crown slivers, bright/blue roofs, artificial red/orange objects, flat grass, and bare dirt."""
    h, w = bgr.shape[:2]
    x1, y1 = max(0, int(bbox.x_min)), max(0, int(bbox.y_min))
    x2, y2 = min(w, int(bbox.x_max)), min(h, int(bbox.y_max))
    bw, bh = x2 - x1, y2 - y1
    if bw <= 0 or bh <= 0:
        return False
    if min_crown_px > 0 and min(bw, bh) < min_crown_px:
        return False
    if max(bw, bh) / min(bw, bh) > MAX_CROWN_ASPECT_RATIO:
        return False

    crop = bgr[y1:y2, x1:x2]
    bf = crop[:, :, 0].astype(float)
    gf = crop[:, :, 1].astype(float)
    rf = crop[:, :, 2].astype(float)
    mean_b, mean_g, mean_r = float(bf.mean()), float(gf.mean()), float(rf.mean())
    brightness = 0.114 * mean_b + 0.587 * mean_g + 0.299 * mean_r
    if brightness > MAX_CANOPY_BRIGHTNESS:
        return False
    if mean_b > mean_g + BLUE_DOMINANCE_MARGIN and mean_b > mean_r + BLUE_DOMINANCE_MARGIN:
        return False
    green_ratio = float(((gf > rf) & (gf > bf + 4.0)).mean())
    if mean_r > mean_g + RED_ARTIFICIAL_MARGIN and green_ratio < 0.05:
        return False
    if check_texture:
        cv2 = _require("cv2")
        np = _require("numpy")
        gray = cv2.cvtColor(crop, cv2.COLOR_BGR2GRAY)
        lap = float(cv2.Laplacian(gray, cv2.CV_64F).var())
        p10 = float(np.percentile(gray, 10))
        if lap < MIN_CANOPY_TEXTURE:
            return False
        # Flat bright grass has both low texture and no dark internal canopy shadows.
        if confidence < LOW_CONF_THRESHOLD and lap < FLAT_GRASS_MAX_TEXTURE and p10 > FLAT_GRASS_MIN_P10:
            return False
        if core_hsv_green_ratio(bgr, x1, y1, x2, y2, cv2) < DRY_CORE_HSV_GREEN:
            p90 = float(np.percentile(gray, 90))
            # Reject uniformly dark cast shadows on ground/asphalt (real crowns have sunlit highlights).
            if (
                confidence < MIN_DRY_CONFIDENCE
                or min(bw, bh) < MIN_DRY_CROWN_PX
                or lap < MIN_DRY_TEXTURE
                or p90 < MIN_DRY_P90
            ):
                return False
            if confidence < HIGH_DRY_CONFIDENCE and p10 > MAX_DRY_P10:
                return False
    return True


def _iter_tta_boxes(
    enhanced: Any,
    scales: Sequence[float],
    predictor: BoxPredictor,
    cv2: Any,
    np: Any,
) -> Iterator[RawBox]:
    """Lazily yield rescaled boxes across multi-scale and flip test-time augmentations."""
    for idx, current_scale in enumerate(scales):
        if current_scale != 1.0:
            interp = cv2.INTER_AREA if current_scale < 1.0 else cv2.INTER_LINEAR
            work = cv2.resize(
                enhanced, None, fx=current_scale, fy=current_scale, interpolation=interp
            )
        else:
            work = enhanced
        rgb = np.ascontiguousarray(cv2.cvtColor(work, cv2.COLOR_BGR2RGB))
        yield from _rescaled_boxes(predictor(rgb), current_scale)

        fh, fw = float(work.shape[0]), float(work.shape[1])
        rgb_hflip = np.ascontiguousarray(rgb[:, ::-1, :])
        hflip_rows = (
            (fw - x_max, y_min, fw - x_min, y_max, score)
            for x_min, y_min, x_max, y_max, score in predictor(rgb_hflip)
        )
        yield from _rescaled_boxes(hflip_rows, current_scale)

        # Nadir crowns are flip-invariant; full-frame on coarse scales catches huge crowns without tile splits.
        if idx in (0, 1):
            yield from _rescaled_boxes(predictor(rgb, True), current_scale)
        if idx == 1:
            rgb_vflip = np.ascontiguousarray(rgb[::-1, :, :])
            vflip_rows = (
                (x_min, fh - y_max, x_max, fh - y_min, score)
                for x_min, y_min, x_max, y_max, score in predictor(rgb_vflip)
            )
            yield from _rescaled_boxes(vflip_rows, current_scale)


def deepforest_detector(image_path: str, model_config: Mapping[str, Any]) -> Sequence[RawBox]:
    """Detect tree crowns using 3-scale CLAHE + horizontal-flip TTA DeepForest RetinaNet."""
    raw_path = str(model_config.get("model_path") or "").strip()
    model_path = os.path.abspath(raw_path) if raw_path else ""
    if model_path and not os.path.isfile(model_path):
        raise PluginExecutionError(f"DeepForest checkpoint not found: {model_path}")

    np = _require("numpy")
    cv2 = _require("cv2")
    bgr = cv2.imread(image_path, cv2.IMREAD_COLOR)
    if bgr is None:
        raise PluginExecutionError(f"Cannot read image: {image_path}")

    enhanced = _enhance_contrast(bgr, cv2)
    gsd_cm = float(model_config.get("gsd_cm") or DEFAULT_GSD_CM)
    base_scale = deepforest_scale(gsd_cm)
    min_crown_px = max(24, int(round((MIN_CROWN_DIAMETER_M * 100.0) / gsd_cm)))
    low, high = DEEPFOREST_SCALE_LIMITS
    # 4-scale pyramid covers huge crowns (0.45x), medium crowns (0.75x, 1.20x), and small/dense crowns (1.60x).
    scales = tuple(
        dict.fromkeys(
            min(high, max(low, round(base_scale * factor, 3)))
            for factor in (0.45, 0.75, 1.20, 1.60)
        )
    )

    predictor = _deepforest_predictor(model_path)
    candidates = _iter_tta_boxes(enhanced, scales, predictor, cv2, np)
    return tuple(
        filter(
            lambda item: _is_plausible_canopy(
                bgr, item[0], item[1], check_texture=True, min_crown_px=min_crown_px
            ),
            candidates,
        )
    )


DETECTORS: Mapping[str, Detector] = {
    "deepforest": deepforest_detector,
    "stub": stub_detector,
}
