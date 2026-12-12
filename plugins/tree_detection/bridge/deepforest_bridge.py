"""DeepForest RetinaNet inference bridge for the Module 7 Rust plugin.

The Rust binary handles payload validation, CLAHE preprocessing, view planning,
canopy filtering, deduplication, georeferencing, counting, density, review, and
overlay rendering. This bridge runs PyTorch RetinaNet inference with persistent
local model caching and real NVIDIA CUDA acceleration (with verified CPU fallback).

Protocol:
    python deepforest_bridge.py --healthcheck
        stdout: {"numpy": true, "torch": true, "torchvision": true, "safetensors": true,
                 "deepforest": true, "cuda_available": true, "device_name": "...",
                 "vram_mb": 4096, "model_cache": {...}}

    python deepforest_bridge.py < request.json
        stdin:  {"model_path": "", "patch_px": 400, "patch_overlap": 0.4,
                 "device": "auto", "cache_dir": null,
                 "views": [{"path": "...", "width": 800, "height": 600, "tiled": true}]}
        stdout: one JSON line per view in request order:
                    {"boxes": [[x_min, y_min, x_max, y_max, score], ...], "inference_ms": 12.3}
                followed by one metadata summary line:
                    {"meta": {"device": "cuda", "device_name": "...", ...}}
                or a single {"error": "..."} line and exit code 1.

Each view file holds raw RGB8 pixels, row-major, `width * height * 3` bytes.
"""

from __future__ import annotations

import contextlib
import importlib.util
import json
import sys
import warnings
from pathlib import Path
from typing import Any, TextIO

# Ensure `plugins/tree_detection` is on sys.path whether invoked directly or as a package.
_PLUGIN_ROOT = Path(__file__).resolve().parent.parent
if str(_PLUGIN_ROOT) not in sys.path:
    sys.path.insert(0, str(_PLUGIN_ROOT))

from bridge.inference_engine import (  # noqa: E402
    GpuPolicy,
    load_model,
    predict_view,
    probe_hardware,
    select_device,
)
from bridge.model_cache import (  # noqa: E402
    DEFAULT_MODEL_ID,
    ModelCacheError,
    inspect_cache,
)

REQUIRED_PACKAGES = ("numpy", "torch", "torchvision", "safetensors")
OPTIONAL_PACKAGES = ("deepforest",)


def find_packages() -> dict[str, bool]:
    """Locate required ML packages without importing them."""
    return {
        name: importlib.util.find_spec(name) is not None
        for name in (*REQUIRED_PACKAGES, *OPTIONAL_PACKAGES)
    }


def healthcheck_report() -> dict[str, Any]:
    """Report package availability, genuine PyTorch CUDA status, and model cache status."""
    packages = find_packages()
    gpu_policy = GpuPolicy.from_env()
    hardware: dict[str, Any] = {
        "cuda_available": False,
        "device_name": None,
        "vram_mb": None,
        "cuda_compiled_version": None,
        "fp16_supported": False,
    }
    selected_device = "cpu"
    fallback_reason: str | None = None

    if packages.get("torch"):
        try:
            hw = probe_hardware()
            hardware = {
                "torch_version": hw.torch_version,
                "cuda_available": hw.cuda_available,
                "device_count": hw.device_count,
                "device_name": hw.device_name,
                "vram_mb": hw.vram_mb,
                "cuda_compiled_version": hw.cuda_compiled_version,
                "fp16_supported": hw.fp16_supported,
            }
            sel = select_device(gpu_policy, hw)
            selected_device = sel.device_type
            fallback_reason = sel.fallback_reason
        except Exception as exc:
            fallback_reason = str(exc)

    cache_info = inspect_cache(DEFAULT_MODEL_ID, verify_checksums=False)
    ready = all(packages.get(pkg, False) for pkg in REQUIRED_PACKAGES)

    return {
        "packages": packages,
        "ready": ready,
        "gpu_policy": {"support": gpu_policy.support, "driver": gpu_policy.driver},
        "hardware": hardware,
        "selected_device": selected_device,
        "fallback_reason": fallback_reason,
        "model_cache": cache_info,
        # Top-level package flags preserved for legacy callers.
        **packages,
    }


def read_view(view: dict[str, Any]) -> Any:
    import numpy as np

    pixels = np.fromfile(view["path"], dtype=np.uint8)
    expected = int(view["height"]) * int(view["width"]) * 3
    if pixels.size != expected:
        raise ValueError(
            f"View '{view['path']}' size mismatch: expected {expected} bytes, got {pixels.size}"
        )
    return pixels.reshape(int(view["height"]), int(view["width"]), 3)


def serve(request: dict[str, Any], protocol: TextIO) -> None:
    policy = GpuPolicy.from_env()
    device_override = str(request.get("device") or "auto")
    allow_fp16 = bool(request.get("mixed_precision", True))
    selection = select_device(policy, device_override=device_override, allow_fp16=allow_fp16)

    loaded = load_model(
        model_path=str(request.get("model_path") or ""),
        device_selection=selection,
        cache_dir=request.get("cache_dir"),
    )

    patch_px = int(request.get("patch_px") or 400)
    patch_overlap = float(request.get("patch_overlap") or 0.40)
    total_inference_ms = 0.0

    for view in request["views"]:
        rgb = read_view(view)
        boxes, view_ms = predict_view(
            loaded,
            rgb,
            tiled=bool(view["tiled"]),
            patch_px=patch_px,
            patch_overlap=patch_overlap,
        )
        total_inference_ms += view_ms
        print(
            json.dumps({"boxes": boxes, "inference_ms": round(view_ms, 2)}),
            file=protocol,
            flush=True,
        )

    meta = {
        "device": loaded.device.device_type,
        "device_name": loaded.device.device_name,
        "cuda_available": loaded.device.cuda_available,
        "mixed_precision": loaded.device.mixed_precision,
        "batch_size": loaded.device.batch_size,
        "fallback_reason": loaded.device.fallback_reason,
        "cache_hit": loaded.cache_hit,
        "cache_dir": loaded.cache_dir,
        "model_version": loaded.model_version,
        "model_load_time_ms": round(loaded.load_time_ms, 2),
        "inference_time_ms": round(total_inference_ms, 2),
    }
    print(json.dumps({"meta": meta}), file=protocol, flush=True)


def main() -> int:
    protocol = sys.stdout
    if "--healthcheck" in sys.argv[1:]:
        print(json.dumps(healthcheck_report()), file=protocol, flush=True)
        return 0

    # stdout carries the line-delimited JSON protocol; logs go to stderr.
    with contextlib.redirect_stdout(sys.stderr), warnings.catch_warnings():
        warnings.simplefilter("ignore")
        try:
            serve(json.load(sys.stdin), protocol)
        except ModelCacheError as exc:
            error = f"Model cache error: {exc}"
        except ImportError as exc:
            error = f"{exc}. Install bridge packages: pip install -r requirements.txt"
        except Exception as exc:
            error = f"{type(exc).__name__}: {exc}"
        else:
            return 0

    print(json.dumps({"error": error}), file=protocol, flush=True)
    return 1


if __name__ == "__main__":
    sys.exit(main())
