"""Direct PyTorch RetinaNet GPU/CPU inference engine for Module 7.

Loads DeepForest tree-crown detection weights directly into torchvision's
RetinaNet (ResNet-50 FPN) from the persistent model cache, bypassing heavy
PyTorch Lightning / GeoPandas startup overhead and enabling true NVIDIA CUDA
execution, batched sliding-window tile inference, `torch.inference_mode()`,
and FP16 automatic mixed precision with CUDA-synchronized timing.

# REFERENCE: Weinstein et al. (2020), DeepForest: A Python package for RGB deep
# learning tree crown delineation, Methods in Ecology and Evolution 11(12):1743-1751,
# https://doi.org/10.1111/2041-210X.13472 (docs/references/weinstein_2020_deepforest_python_package.pdf)
# REFERENCE: Weinstein et al. (2021), A benchmark dataset for canopy crown detection and
# delineation in co-registered airborne RGB, LiDAR and hyperspectral imagery from NEON,
# PLOS Computational Biology 17(7):e1009180, https://doi.org/10.1371/journal.pcbi.1009180
# (docs/references/weinstein_2021_neon_tree_crown_benchmark.pdf)
# REFERENCE: Zheng et al. (2021), Enhancing Geometric Factors in Model Learning and
# Inference for Object Detection and Instance Segmentation (IoU & NMS), IEEE Trans.
# Cybernetics, arXiv:2005.03572 (docs/references/zheng_2021_iou_nms_geometric_object_detection.pdf)
# REFERENCE: Zheng et al. (2023), A Review of Individual Tree Crown Detection and
# Delineation from Optical Remote Sensing Images, arXiv:2310.13481
# (docs/references/zheng_2023_itcd_optical_remote_sensing_review.pdf)
"""

from __future__ import annotations

import json
import os
import time
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    import numpy as np

from bridge.model_cache import (
    DEFAULT_MODEL_ID,
    ModelCacheError,
    ensure_pretrained_model,
    validate_checkpoint_path,
)

# Exact DeepForest 2.x default RetinaNet inference thresholds.
DEFAULT_SCORE_THRESH = 0.1
DEFAULT_RETINANET_NMS_THRESH = 0.05
DEFAULT_MOSAIC_IOU_THRESH = 0.15


@dataclass(frozen=True)
class GpuPolicy:
    """Module 2 `plugin.yaml` `execution.gpu` contract values."""

    support: str = "optional"  # "optional" | "required" | "none"
    driver: str = "cuda"

    @classmethod
    def from_env(cls) -> "GpuPolicy":
        support = os.environ.get("AAP_GPU_SUPPORT", "optional").strip().lower()
        if support not in {"optional", "required", "none"}:
            support = "optional"
        driver = os.environ.get("AAP_GPU_DRIVER", "cuda").strip().lower() or "cuda"
        return cls(support=support, driver=driver)


@dataclass(frozen=True)
class HardwareProbe:
    """Verified PyTorch + CUDA hardware capability report."""

    torch_version: str
    cuda_compiled_version: str | None
    cuda_available: bool
    device_count: int
    device_name: str | None
    vram_mb: int | None
    compute_capability: tuple[int, int] | None
    fp16_supported: bool


@dataclass(frozen=True)
class DeviceSelection:
    """Concrete execution device chosen for a run."""

    device_type: str  # "cuda" or "cpu"
    torch_device: str  # "cuda:0" or "cpu"
    device_name: str
    cuda_available: bool
    mixed_precision: bool
    batch_size: int
    fallback_reason: str | None = None


@dataclass(frozen=True)
class LoadedModel:
    """An initialized, verified RetinaNet model resident on its target device."""

    model: Any
    model_version: str
    device: DeviceSelection
    cache_hit: bool
    cache_dir: str | None
    load_time_ms: float


# In-process model registry to avoid repeated initialization across sequential requests.
_MODEL_CACHE: dict[tuple[str, str, bool, float, float], LoadedModel] = {}


def probe_hardware() -> HardwareProbe:
    """Query PyTorch directly for genuine CUDA device availability."""
    import torch

    cuda_ok = bool(torch.cuda.is_available()) and torch.cuda.device_count() > 0
    if not cuda_ok:
        return HardwareProbe(
            torch_version=str(torch.__version__),
            cuda_compiled_version=torch.version.cuda,
            cuda_available=False,
            device_count=0,
            device_name=None,
            vram_mb=None,
            compute_capability=None,
            fp16_supported=False,
        )

    props = torch.cuda.get_device_properties(0)
    cc = (int(props.major), int(props.minor))
    return HardwareProbe(
        torch_version=str(torch.__version__),
        cuda_compiled_version=torch.version.cuda,
        cuda_available=True,
        device_count=int(torch.cuda.device_count()),
        device_name=str(props.name),
        vram_mb=int(round(props.total_memory / (1024 * 1024))),
        compute_capability=cc,
        # Tensor Core FP16 acceleration is natively supported on Volta/Turing/Ampere+ (sm_70+).
        fp16_supported=cc[0] >= 7,
    )


def _recommended_batch_size(vram_mb: int | None, is_cuda: bool) -> int:
    if not is_cuda:
        return 4
    if vram_mb is None or vram_mb <= 4500:
        # Conservative batch size for 4 GiB GPUs (e.g. RTX 2050) to avoid OOM.
        return 8
    if vram_mb <= 8500:
        return 12
    return 16


def select_device(
    policy: GpuPolicy,
    probe: HardwareProbe | None = None,
    device_override: str = "auto",
    allow_fp16: bool = True,
) -> DeviceSelection:
    """Resolve CPU vs CUDA execution honestly according to Module 2 YAML GPU config."""
    hw = probe or probe_hardware()
    override = (device_override or "auto").strip().lower()

    if override == "cpu" or policy.support == "none":
        reason = (
            "Explicitly set to CPU"
            if override == "cpu"
            else "GPU disabled by Module 2 plugin.yaml (execution.gpu.support: none)"
        )
        return DeviceSelection(
            device_type="cpu",
            torch_device="cpu",
            device_name="CPU",
            cuda_available=hw.cuda_available,
            mixed_precision=False,
            batch_size=_recommended_batch_size(None, is_cuda=False),
            fallback_reason=reason,
        )

    wants_cuda = policy.driver == "cuda"
    if wants_cuda and hw.cuda_available:
        return DeviceSelection(
            device_type="cuda",
            torch_device="cuda:0",
            device_name=hw.device_name or "NVIDIA CUDA GPU",
            cuda_available=True,
            mixed_precision=bool(allow_fp16 and hw.fp16_supported),
            batch_size=_recommended_batch_size(hw.vram_mb, is_cuda=True),
            fallback_reason=None,
        )

    if override == "cuda" or policy.support == "required":
        raise RuntimeError(
            "CUDA GPU execution was required, but PyTorch reports no available CUDA device "
            f"(torch={hw.torch_version}, cuda_compiled={hw.cuda_compiled_version})."
        )

    reason = (
        f"PyTorch CUDA unavailable (torch={hw.torch_version}, "
        f"cuda_compiled={hw.cuda_compiled_version}); falling back to CPU"
    )
    return DeviceSelection(
        device_type="cpu",
        torch_device="cpu",
        device_name="CPU",
        cuda_available=False,
        mixed_precision=False,
        batch_size=_recommended_batch_size(None, is_cuda=False),
        fallback_reason=reason,
    )


def _sync_device(device_type: str) -> None:
    """Synchronize CUDA stream so wall-clock timings include asynchronous GPU kernels."""
    if device_type == "cuda":
        import torch

        torch.cuda.synchronize()


def _strip_legacy_prefix(state_dict: dict[str, Any]) -> dict[str, Any]:
    """Normalize DeepForest Lightning state dicts that prefix keys with `model.`."""
    return {
        (k[6:] if k.startswith("model.") else k): v
        for k, v in state_dict.items()
    }


def _build_retinanet(
    num_classes: int = 1,
    score_thresh: float = DEFAULT_SCORE_THRESH,
    nms_thresh: float = DEFAULT_RETINANET_NMS_THRESH,
) -> Any:
    """Construct the exact torchvision RetinaNet ResNet-50 FPN architecture used by DeepForest."""
    import torchvision
    from torchvision.models.detection.retinanet import RetinaNet

    backbone = torchvision.models.detection.retinanet_resnet50_fpn(
        weights=None,
        weights_backbone=None,
    ).backbone
    return RetinaNet(
        backbone=backbone,
        num_classes=num_classes,
        score_thresh=score_thresh,
        nms_thresh=nms_thresh,
    )


def _extract_checkpoint_state_dict(checkpoint_obj: Any) -> tuple[dict[str, Any], int]:
    """Extract weights and class count from a custom DeepForest `.pt` / `.ckpt` file."""
    if isinstance(checkpoint_obj, dict):
        state = checkpoint_obj.get("state_dict") or checkpoint_obj.get("model_state_dict") or checkpoint_obj
        if not isinstance(state, dict):
            raise ModelCacheError("Incompatible checkpoint: missing state_dict dictionary")
        cleaned = _strip_legacy_prefix(state)
        num_classes = 1
        hp = checkpoint_obj.get("hyper_parameters")
        if isinstance(hp, dict) and isinstance(hp.get("num_classes"), int):
            num_classes = hp["num_classes"]
        elif "head.classification_head.cls_logits.bias" in cleaned:
            # 9 anchors per location in RetinaNet ResNet-50 FPN.
            num_classes = max(1, int(cleaned["head.classification_head.cls_logits.bias"].shape[0]) // 9)
        return cleaned, num_classes
    raise ModelCacheError(
        f"Incompatible custom checkpoint format: expected dict, got {type(checkpoint_obj).__name__}"
    )


def load_model(
    model_path: str = "",
    device_selection: DeviceSelection | None = None,
    cache_dir: str | Path | None = None,
    score_thresh: float = DEFAULT_SCORE_THRESH,
    nms_thresh: float = DEFAULT_RETINANET_NMS_THRESH,
) -> LoadedModel:
    """Load the RetinaNet tree detector onto the target device, reusing in-memory instances."""
    import torch

    selection = device_selection or select_device(GpuPolicy.from_env())
    key_id = model_path.strip() or DEFAULT_MODEL_ID
    cache_key = (
        key_id,
        selection.torch_device,
        selection.mixed_precision,
        score_thresh,
        nms_thresh,
    )
    existing = _MODEL_CACHE.get(cache_key)
    if existing is not None:
        return LoadedModel(
            model=existing.model,
            model_version=existing.model_version,
            device=existing.device,
            cache_hit=True,
            cache_dir=existing.cache_dir,
            load_time_ms=0.0,
        )

    _sync_device(selection.device_type)
    t0 = time.perf_counter()

    if model_path.strip():
        ckpt_path = validate_checkpoint_path(model_path)
        try:
            raw_ckpt = torch.load(ckpt_path, map_location=selection.torch_device, weights_only=False)
        except Exception as exc:
            raise ModelCacheError(f"Failed to load custom checkpoint '{ckpt_path}': {exc}") from exc
        state_dict, num_classes = _extract_checkpoint_state_dict(raw_ckpt)
        model = _build_retinanet(
            num_classes=num_classes,
            score_thresh=score_thresh,
            nms_thresh=nms_thresh,
        )
        missing, unexpected = model.load_state_dict(state_dict, strict=False)
        if missing and len(missing) > 4:
            raise ModelCacheError(
                f"Incompatible checkpoint '{ckpt_path}': missing {len(missing)} required tensors"
            )
        model.to(selection.torch_device)
        model.eval()
        _sync_device(selection.device_type)
        elapsed_ms = (time.perf_counter() - t0) * 1000.0
        loaded = LoadedModel(
            model=model,
            model_version=f"custom:{ckpt_path.name}",
            device=selection,
            cache_hit=True,
            cache_dir=str(ckpt_path.parent),
            load_time_ms=elapsed_ms,
        )
        _MODEL_CACHE[cache_key] = loaded
        return loaded

    # Pretrained official weights via persistent local cache.
    cached = ensure_pretrained_model(DEFAULT_MODEL_ID, cache_dir=cache_dir)
    config = json.loads(cached.config_path.read_text(encoding="utf-8"))
    num_classes = int(config.get("num_classes") or 1)

    from safetensors.torch import load_file as load_safetensors

    state_dict = _strip_legacy_prefix(
        load_safetensors(str(cached.weights_path), device=selection.torch_device)
    )
    model = _build_retinanet(
        num_classes=num_classes,
        score_thresh=score_thresh,
        nms_thresh=nms_thresh,
    )
    try:
        model.load_state_dict(state_dict, strict=True)
    except RuntimeError as exc:
        raise ModelCacheError(
            f"Cached weights at '{cached.weights_path}' are incompatible with RetinaNet: {exc}"
        ) from exc

    model.to(selection.torch_device)
    model.eval()
    _sync_device(selection.device_type)
    elapsed_ms = (time.perf_counter() - t0) * 1000.0

    loaded = LoadedModel(
        model=model,
        model_version=f"{cached.model_id}@{cached.revision}:{cached.weights_sha256[:12]}",
        device=selection,
        cache_hit=cached.cache_hit,
        cache_dir=str(cached.cache_dir),
        load_time_ms=elapsed_ms,
    )
    _MODEL_CACHE[cache_key] = loaded
    return loaded


def clear_memory_cache() -> None:
    """Release cached in-memory models (used in tests or explicit reset)."""
    _MODEL_CACHE.clear()


def compute_tile_windows(
    height: int,
    width: int,
    patch_px: int,
    patch_overlap: float,
) -> list[tuple[int, int, int, int]]:
    """Compute `(x0, y0, x1, y1)` overlapping windows matching DeepForest's slidingwindow layout."""
    if height <= 0 or width <= 0:
        return []
    win_h = min(patch_px, height)
    win_w = min(patch_px, width)
    step_y = max(1, int(round(win_h * (1.0 - patch_overlap))))
    step_x = max(1, int(round(win_w * (1.0 - patch_overlap))))

    def _starts(length: int, win: int, step: int) -> list[int]:
        if length <= win:
            return [0]
        coords = list(range(0, length - win + 1, step))
        if coords[-1] + win < length:
            coords.append(length - win)
        return coords

    ys = _starts(height, win_h, step_y)
    xs = _starts(width, win_w, step_x)
    return [(x, y, x + win_w, y + win_h) for y in ys for x in xs]


def _run_batch(
    model: Any,
    tensors: list[Any],
    device: DeviceSelection,
) -> list[dict[str, Any]]:
    import torch

    if device.device_type == "cuda" and device.mixed_precision:
        with torch.inference_mode(), torch.amp.autocast(device_type="cuda", dtype=torch.float16):
            return model(tensors)
    with torch.inference_mode():
        return model(tensors)


def _predict_tile_batches(
    model: Any,
    image_tensor: Any,
    windows: list[tuple[int, int, int, int]],
    device: DeviceSelection,
    mosaic_iou: float,
) -> list[list[float]]:
    """Run batched inference over sliding windows and apply on-device NMS."""
    import torch
    from torchvision.ops import nms

    all_boxes: list[Any] = []
    all_scores: list[Any] = []
    batch_size = max(1, device.batch_size)
    idx = 0

    while idx < len(windows):
        chunk = windows[idx : idx + batch_size]
        crops = [image_tensor[:, y0:y1, x0:x1] for (x0, y0, x1, y1) in chunk]
        try:
            outputs = _run_batch(model, crops, device)
        except torch.cuda.OutOfMemoryError:
            if device.device_type == "cuda" and batch_size > 1:
                torch.cuda.empty_cache()
                batch_size = max(1, batch_size // 2)
                continue
            raise

        for (x0, y0, _x1, _y1), pred in zip(chunk, outputs):
            boxes = pred["boxes"]
            scores = pred["scores"]
            if boxes.numel() == 0:
                continue
            offset = torch.tensor([x0, y0, x0, y0], dtype=boxes.dtype, device=boxes.device)
            all_boxes.append(boxes + offset)
            all_scores.append(scores)
        idx += len(chunk)

    if not all_boxes:
        return []

    merged_boxes = torch.cat(all_boxes, dim=0)
    merged_scores = torch.cat(all_scores, dim=0)

    if merged_boxes.shape[0] > 1:
        keep = nms(merged_boxes.float(), merged_scores.float(), mosaic_iou)
        merged_boxes = merged_boxes[keep]
        merged_scores = merged_scores[keep]

    # Single transfer back to CPU per view.
    packed = torch.cat([merged_boxes.float(), merged_scores.float().unsqueeze(1)], dim=1)
    return packed.detach().cpu().tolist()


def predict_view(
    loaded: LoadedModel,
    rgb_uint8: Any,
    tiled: bool,
    patch_px: int = 400,
    patch_overlap: float = 0.40,
    mosaic_iou: float = DEFAULT_MOSAIC_IOU_THRESH,
) -> tuple[list[list[float]], float]:
    """Run RetinaNet inference on one RGB8 view; returns `(boxes, inference_ms)`."""
    import numpy as np
    import torch

    device = loaded.device
    height, width = int(rgb_uint8.shape[0]), int(rgb_uint8.shape[1])

    _sync_device(device.device_type)
    t0 = time.perf_counter()

    # Single host-to-device copy for the full view; tiles become zero-copy tensor views on GPU.
    tensor_hwc = torch.from_numpy(np.ascontiguousarray(rgb_uint8))
    if device.device_type == "cuda":
        tensor_hwc = tensor_hwc.pin_memory().to(device.torch_device, non_blocking=True)
    image_chw = tensor_hwc.permute(2, 0, 1).to(dtype=torch.float32) / 255.0

    if tiled:
        windows = compute_tile_windows(height, width, patch_px, patch_overlap)
        boxes = _predict_tile_batches(loaded.model, image_chw, windows, device, mosaic_iou)
    else:
        outputs = _run_batch(loaded.model, [image_chw], device)
        pred = outputs[0]
        pred_boxes = pred["boxes"]
        pred_scores = pred["scores"]
        if pred_boxes.numel() == 0:
            boxes = []
        else:
            packed = torch.cat(
                [pred_boxes.float(), pred_scores.float().unsqueeze(1)], dim=1
            )
            boxes = packed.detach().cpu().tolist()

    _sync_device(device.device_type)
    elapsed_ms = (time.perf_counter() - t0) * 1000.0
    return boxes, elapsed_ms
