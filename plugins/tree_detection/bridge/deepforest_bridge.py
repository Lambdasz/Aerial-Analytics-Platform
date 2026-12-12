"""DeepForest inference for the Module 7 Rust plugin.

The Rust binary does everything else (payload, image views, canopy filtering,
georeferencing, counting, overlay). This script only runs the RetinaNet model,
because DeepForest exists only for PyTorch. See ``src/bridge.rs`` for the caller.

The weights are never fetched here: the app downloads them once as plugin
assets (``src/assets.rs``). ``weights_dir`` is the downloaded snapshot folder
(config.json + model.safetensors) and the caller sets TORCH_HOME to the folder
holding torchvision's ResNet-50 backbone, plus HF_HUB_OFFLINE=1.

    python deepforest_bridge.py --healthcheck
        stdout: {"numpy": true, "torch": true, "deepforest": true}

    python deepforest_bridge.py < request.json
        stdin:  {"weights_dir": "...", "model_path": "", "patch_px": 400,
                 "patch_overlap": 0.4,
                 "views": [{"path": "...", "width": 800, "height": 600, "tiled": true}]}
        stdout: one line per view, in request order,
                {"boxes": [[x_min, y_min, x_max, y_max, score], ...]}
                or a single {"error": "..."} line and exit code 1.

Each view file holds raw RGB8 pixels, row-major, ``width * height * 3`` bytes.
"""

from __future__ import annotations

import contextlib
import importlib.util
import json
import sys
import warnings
from typing import Any, TextIO

PACKAGES = ("numpy", "torch", "deepforest")
BOX_COLUMNS = ["xmin", "ymin", "xmax", "ymax", "score"]


def find_packages() -> dict[str, bool]:
    """Locate the ML packages without importing them (importing torch alone takes seconds)."""
    return {name: importlib.util.find_spec(name) is not None for name in PACKAGES}


def load_model(weights_dir: str, model_path: str) -> Any:
    """The released weights in ``weights_dir``, or a fine-tuned checkpoint from
    training/train_deepforest.py, which DeepForest builds on top of them."""
    from deepforest import main as deepforest_main

    # The constructor loads config.model.name: a local snapshot folder is read
    # from disk, where a Hub repository id would be downloaded.
    local_weights = {"model": {"name": weights_dir}}
    if model_path:
        config_args = {
            **local_weights,
            "train": {"csv_file": None},
            "validation": {"csv_file": None},
        }
        model = deepforest_main.deepforest.load_from_checkpoint(
            model_path, map_location="cpu", config_args=config_args
        )
    else:
        model = deepforest_main.deepforest(config_args=local_weights)
    model.create_trainer(enable_progress_bar=False, logger=False)
    return model


def read_view(view: dict[str, Any]) -> Any:
    import numpy as np

    pixels = np.fromfile(view["path"], dtype=np.uint8)
    return pixels.reshape(view["height"], view["width"], 3).astype("float32")


def predict(model: Any, rgb: Any, tiled: bool, patch_px: int, patch_overlap: float) -> list:
    if tiled:
        frame = model.predict_tile(image=rgb, patch_size=patch_px, patch_overlap=patch_overlap)
    else:
        frame = model.predict_image(image=rgb)
    return [] if frame is None else frame[BOX_COLUMNS].astype(float).values.tolist()


def serve(request: dict[str, Any], protocol: TextIO) -> None:
    model = load_model(request["weights_dir"], request["model_path"])
    for view in request["views"]:
        boxes = predict(
            model, read_view(view), view["tiled"], request["patch_px"], request["patch_overlap"]
        )
        print(json.dumps({"boxes": boxes}), file=protocol, flush=True)


def main() -> int:
    protocol = sys.stdout
    if "--healthcheck" in sys.argv[1:]:
        print(json.dumps(find_packages()), file=protocol)
        return 0

    # stdout carries the protocol; DeepForest and Lightning logs go to stderr.
    with contextlib.redirect_stdout(sys.stderr), warnings.catch_warnings():
        warnings.simplefilter("ignore")
        try:
            serve(json.load(sys.stdin), protocol)
        except ImportError as exc:
            error = f"{exc}. Install the bridge packages: pip install -r requirements.txt"
        except Exception as exc:  # every failure is reported through the protocol
            error = f"{type(exc).__name__}: {exc}"
        else:
            return 0
    print(json.dumps({"error": error}), file=protocol, flush=True)
    return 1


if __name__ == "__main__":
    sys.exit(main())
