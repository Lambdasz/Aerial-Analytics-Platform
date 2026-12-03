from __future__ import annotations

import os
import time

import numpy as np

from .models import *


def load_checkpoint_state_dict(checkpoint):
    """Extract a model state dictionary from a raw or metadata-wrapped checkpoint."""
    if isinstance(checkpoint, dict) and isinstance(checkpoint.get("state_dict"), dict):
        return checkpoint["state_dict"]
    if isinstance(checkpoint, dict):
        return checkpoint
    raise PluginExecutionError("trained checkpoint must contain a state dictionary")


def extract_checkpoint_preprocessing(checkpoint) -> dict:
    """Extract normalization and input_size metadata saved in a training checkpoint."""
    if not isinstance(checkpoint, dict):
        return {"mean": None, "std": None, "scale": 255.0, "input_size": 512}
    norm = checkpoint.get("normalization")
    mean = None
    std = None
    scale = 255.0
    if isinstance(norm, dict):
        if isinstance(norm.get("mean"), (list, tuple)) and len(norm["mean"]) == 3:
            mean = [float(v) for v in norm["mean"]]
        if isinstance(norm.get("std"), (list, tuple)) and len(norm["std"]) == 3:
            std = [float(v) for v in norm["std"]]
        if norm.get("scale"):
            scale = float(norm["scale"])
    input_size = int(checkpoint.get("input_size") or 512)
    return {"mean": mean, "std": std, "scale": scale, "input_size": input_size}


def _make_blend_window(tile_h: int, tile_w: int, overlap: int) -> np.ndarray:
    """Create a smooth 2D feathering weight map (higher in center, tapered at edges)."""
    if overlap <= 0 or tile_h <= 2 or tile_w <= 2:
        return np.ones((tile_h, tile_w), dtype=np.float32)

    def _axis_weights(length: int, ov: int) -> np.ndarray:
        ramp = min(ov, length // 2)
        if ramp <= 0:
            return np.ones(length, dtype=np.float32)
        w = np.ones(length, dtype=np.float32)
        edge = np.linspace(0.1, 1.0, ramp, dtype=np.float32)
        w[:ramp] = edge
        w[-ramp:] = edge[::-1]
        return w

    wy = _axis_weights(tile_h, overlap)
    wx = _axis_weights(tile_w, overlap)
    return np.outer(wy, wx)


def _tile_starts(length: int, tile_size: int, overlap: int) -> list[int]:
    if length <= tile_size:
        return [0]
    stride = max(1, tile_size - overlap)
    starts = list(range(0, length - tile_size + 1, stride))
    if starts[-1] + tile_size < length:
        starts.append(length - tile_size)
    return starts


def predict_tiled_probabilities(
    model,
    rgb: np.ndarray,
    tile_size: int = 512,
    tile_overlap: int = 64,
    preprocessing: dict | None = None,
    device: str = "cpu",
) -> tuple[np.ndarray, int]:
    """Run per-pixel semantic segmentation using overlapping sliding-window tiles.

    Applies checkpoint normalization (scale, mean, std), pads small/non-multiple-of-32
    tiles cleanly with reflection padding, blends overlapping pixel probabilities with
    a feathering window, and returns `(probabilities[C, H, W], tiles_processed)`.
    """
    import torch
    import torch.nn.functional as F

    rgb_arr = np.asarray(rgb, dtype=np.float32)
    height, width = rgb_arr.shape[:2]
    prep = preprocessing or {}
    scale = float(prep.get("scale") or 255.0)
    rgb_arr = rgb_arr / scale
    mean = prep.get("mean")
    std = prep.get("std")
    if mean is not None and std is not None:
        mean_arr = np.asarray(mean, dtype=np.float32).reshape(1, 1, 3)
        std_arr = np.asarray(std, dtype=np.float32).reshape(1, 1, 3)
        rgb_arr = (rgb_arr - mean_arr) / std_arr

    eff_tile = int(tile_size) if tile_size and tile_size > 0 else max(height, width)
    eff_overlap = max(0, min(int(tile_overlap), eff_tile // 2))
    y_starts = _tile_starts(height, eff_tile, eff_overlap)
    x_starts = _tile_starts(width, eff_tile, eff_overlap)

    prob_sum: np.ndarray | None = None
    weight_sum = np.zeros((height, width), dtype=np.float32)
    tiles_processed = 0

    model.eval()
    with torch.no_grad():
        for y0 in y_starts:
            y1 = min(height, y0 + eff_tile)
            for x0 in x_starts:
                x1 = min(width, x0 + eff_tile)
                patch = rgb_arr[y0:y1, x0:x1]
                ph, pw = patch.shape[:2]

                # Pad to multiple of 32 (minimum 32) so ResNet/Xception encoder strides align cleanly
                target_h = max(32, ((ph + 31) // 32) * 32)
                target_w = max(32, ((pw + 31) // 32) * 32)
                pad_bottom = target_h - ph
                pad_right = target_w - pw

                tensor = torch.from_numpy(patch).permute(2, 0, 1).unsqueeze(0).to(device)
                if pad_bottom > 0 or pad_right > 0:
                    mode = "reflect" if (ph > 1 and pw > 1 and pad_bottom < ph and pad_right < pw) else "replicate"
                    tensor = F.pad(tensor, (0, pad_right, 0, pad_bottom), mode=mode)

                logits = model(tensor)
                probs = torch.softmax(logits, dim=1)[0, :, :ph, :pw].cpu().numpy().astype(np.float32)

                if prob_sum is None:
                    prob_sum = np.zeros((probs.shape[0], height, width), dtype=np.float32)

                win = _make_blend_window(ph, pw, eff_overlap if (len(y_starts) > 1 or len(x_starts) > 1) else 0)
                prob_sum[:, y0:y1, x0:x1] += probs * win[None, :, :]
                weight_sum[y0:y1, x0:x1] += win
                tiles_processed += 1

    assert prob_sum is not None
    probabilities = prob_sum / np.maximum(weight_sum[None, :, :], 1e-6)
    return probabilities, tiles_processed


def apply_spectral_refinement(
    probabilities: np.ndarray,
    rgb: np.ndarray,
    classes: list[dict],
) -> np.ndarray:
    """Refine per-pixel DeepLabV3+ probabilities using RGB remote-sensing spectral indices.

    Suppresses false-positive `water` on non-water pixels (vegetation shadows, bright
    blue/red roofs, bare earth) and boosts physically clear per-pixel signatures for
    `vegetation` (Excess Green), `built_up` (roofs/roads), and `bare_soil` (exposed earth).
    Returns `probabilities` unchanged if standard class names are not present.
    """
    idx_by_name = {item["name"]: i for i, item in enumerate(classes)}
    required = {"vegetation", "bare_soil", "water", "built_up"}
    if not required.issubset(idx_by_name):
        return probabilities

    rgb_f = np.asarray(rgb, dtype=np.float32) / 255.0
    r, g, b = rgb_f[:, :, 0], rgb_f[:, :, 1], rgb_f[:, :, 2]
    cmax = np.maximum(np.maximum(r, g), b)
    cmin = np.minimum(np.minimum(r, g), b)
    lum = 0.299 * r + 0.587 * g + 0.114 * b
    sat = (cmax - cmin) / np.maximum(cmax, 1e-6)
    exg = 2.0 * g - r - b  # Excess Green vegetation index

    refined = probabilities.astype(np.float32).copy()
    i_veg = idx_by_name["vegetation"]
    i_soil = idx_by_name["bare_soil"]
    i_water = idx_by_name["water"]
    i_built = idx_by_name["built_up"]

    # 1. Water gate: true water in RGB aerial imagery is dark/medium and blue-cyan dominant,
    #    not green vegetation, not brown/reddish surfaces, and not bright cyan tin roofs.
    is_plausible_water = (
        (b >= r + 0.02)
        & (b >= g - 0.015)
        & (lum > 0.04)
        & (lum < 0.44)
        & (exg < 0.01)
    )
    refined[i_water] = np.where(is_plausible_water, refined[i_water], refined[i_water] * 0.05)

    # 2. Built-up cues: red/terracotta/pink roofs, bright white/grey roofs & roads, bright blue tin roofs
    red_roof = (r > g + 0.055) & (r > b + 0.04) & (exg < -0.03) & (lum > 0.28) & ((r - g) > (g - b) * 1.1)
    bright_roof_or_road = (lum > 0.56) & (sat < 0.22) & (exg < 0.03)
    bright_blue_roof = (b > r + 0.08) & (lum >= 0.44) & (b > 0.48)
    built_cue = red_roof | bright_roof_or_road | bright_blue_roof
    refined[i_built] = np.where(built_cue, np.maximum(refined[i_built], 0.72), refined[i_built])
    refined[i_veg] = np.where(built_cue, refined[i_veg] * 0.20, refined[i_veg])

    # 3. Bare soil / dirt road / cleared earth cue: warm tan/ochre/brown (r > g > b, yellowish hue)
    bare_soil_cue = (
        ~built_cue
        & (r > g + 0.03)
        & (g > b + 0.045)
        & (lum > 0.28)
        & (lum < 0.78)
        & (sat >= 0.16)
        & (exg < 0.08)
    )
    refined[i_soil] = np.where(bare_soil_cue, np.maximum(refined[i_soil], 0.68), refined[i_soil])
    refined[i_veg] = np.where(bare_soil_cue, refined[i_veg] * 0.25, refined[i_veg])

    # 4. Vegetation cue: clear Excess Green dominance
    veg_cue = ~built_cue & ~bare_soil_cue & (exg > 0.055) & (g > r) & (g > b)
    refined[i_veg] = np.where(veg_cue, np.maximum(refined[i_veg], 0.65), refined[i_veg])

    total = np.maximum(refined.sum(axis=0, keepdims=True), 1e-6)
    return refined / total


def smooth_label_mask(labels: np.ndarray, num_classes: int = 5) -> np.ndarray:
    """Apply a fast 3x3 majority filter to remove isolated 1-2 px salt-and-pepper noise."""
    arr = np.asarray(labels, dtype=np.uint8)
    if arr.ndim != 2 or arr.shape[0] < 3 or arr.shape[1] < 3:
        return arr
    padded = np.pad(arr, 1, mode="edge")
    counts = np.zeros((num_classes + 1, arr.shape[0], arr.shape[1]), dtype=np.uint8)
    for dy in range(3):
        for dx in range(3):
            window = padded[dy : dy + arr.shape[0], dx : dx + arr.shape[1]]
            for cid in range(num_classes + 1):
                counts[cid] += (window == cid).astype(np.uint8)
    # Keep unclassified (0) as 0; for classified pixels, switch only if a neighbor class has >= 5 votes
    best_cls = counts[1:].argmax(axis=0).astype(np.uint8) + 1
    best_votes = counts[1:].max(axis=0)
    smoothed = np.where((arr > 0) & (best_votes >= 5), best_cls, arr)
    return smoothed.astype(np.uint8)


def load_rgb(path: str, mime_type: str) -> np.ndarray:
    if not os.path.isfile(path):
        raise PluginExecutionError(f"image not found: {path}")
    if mime_type not in SUPPORTED_MIME_TYPES:
        raise UnsupportedFormatError(f"unsupported image MIME type: {mime_type}")
    from PIL import Image

    try:
        Image.MAX_IMAGE_PIXELS = None
        with Image.open(path) as image:
            return np.asarray(image.convert("RGB"), dtype=np.uint8)
    except Exception as exc:
        try:
            import rasterio

            with rasterio.open(path) as source:
                if source.count < 3:
                    raise PluginExecutionError("image must contain at least RGB bands")
                data = source.read([1, 2, 3])
            data = data.astype(np.float32)
            if data.max() > 255:
                data = data / (data.max() or 1) * 255
            return np.transpose(data.astype(np.uint8), (1, 2, 0))
        except Exception as raster_error:
            raise PluginExecutionError(f"failed to read image: {exc}; {raster_error}") from raster_error


def default_model_config(input_data: LandCoverInput, plugin_dir: str) -> dict:
    backbone = input_data.parameters.get("backbone", "resnet101")
    return {
        "model_id": f"deeplabv3plus_{backbone}",
        "backbone": backbone,
        "weights_path": os.path.join(plugin_dir, "models", f"deeplabv3plus_{backbone}.pt"),
        "device": input_data.parameters.get("device", "auto"),
    }


def classify_landcover(input_data: LandCoverInput, model_config: dict) -> ClassificationRaw:
    from model import build_model
    import torch

    started = time.perf_counter()
    rgb = load_rgb(input_data.image_path, input_data.mime_type)
    weights = model_config["weights_path"]
    if not os.path.isfile(weights):
        raise PluginExecutionError(f"trained weights not found: {weights}")
    model = build_model(model_config["backbone"], len(input_data.classes))
    checkpoint = torch.load(weights, map_location="cpu", weights_only=True)
    model.load_state_dict(load_checkpoint_state_dict(checkpoint))
    prep = extract_checkpoint_preprocessing(checkpoint)
    tile_size = int(input_data.parameters.get("tile_size") or prep["input_size"])
    tile_overlap = int(input_data.parameters.get("tile_overlap", 64))
    probabilities, _ = predict_tiled_probabilities(
        model,
        rgb,
        tile_size=tile_size,
        tile_overlap=tile_overlap,
        preprocessing=prep,
    )
    confidence = probabilities.max(axis=0).astype(np.float32)
    labels = (probabilities.argmax(axis=0) + 1).astype(np.uint8)
    return ClassificationRaw(labels, confidence, model_config["model_id"], time.perf_counter() - started)


def apply_confidence_threshold(class_mask: np.ndarray, confidence_map: np.ndarray, threshold: float) -> FilteredMask:
    if not 0 <= threshold <= 1:
        raise PluginExecutionError("threshold must be between 0 and 1")
    low = confidence_map < threshold
    output = class_mask.copy()
    changed = int(np.count_nonzero(low & (output != 0)))
    output[low] = 0
    return FilteredMask(output, changed)
