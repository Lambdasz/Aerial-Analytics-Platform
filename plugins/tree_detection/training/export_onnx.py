"""Export the 'deepforest' detector to ONNX for the Rust plugin (``src/onnx.rs``).

The plugin runs DeepForest's RetinaNet through ONNX Runtime, so a run needs no
Python. This one-off script builds the model exactly as DeepForest does (the
released ``weecology/deepforest-tree`` weights, or a fine-tuned checkpoint from
``train_deepforest.py``) and exports the whole torchvision RetinaNet:

    input  ``image``  float32 [1, 3, H, W], RGB scaled to 0..1 (pixel / 255),
                      any H and W (400 x 400 tiles and whole frames alike)
    output ``boxes``  float32 [N, 4], x_min, y_min, x_max, y_max in input pixels
           ``scores`` float32 [N]

Everything DeepForest does inside ``model.forward`` stays in the graph: the
ImageNet normalisation, the resize to an 800 px short side (at most 1333 px),
anchor decoding, the 0.1 score threshold, per-image NMS at ``nms_thresh``
(0.05) and the 100-box cap. What DeepForest does around it, tiling a photo
into 400 px windows and merging their boxes, is reproduced in Rust.

Usage::

    python training/export_onnx.py export --weights <snapshot folder> --out deepforest-tree.onnx
    python training/export_onnx.py export --checkpoint <fine-tuned.pt> --weights <snapshot> \
        --out deepforest-visloc.onnx
    python training/export_onnx.py verify --weights <snapshot> --onnx deepforest-tree.onnx \
        --images <photo> [<photo> ...]

``--weights`` is the downloaded ``weecology/deepforest-tree`` folder
(``config.json`` + ``model.safetensors``); set ``TORCH_HOME`` to the folder that
holds ``hub/checkpoints/resnet50-0676ba61.pth`` to keep torchvision offline.
``verify`` runs both models on 400 px patches cut from each photo and on a
whole downscaled frame, and fails when a box moves more than ``--tolerance``
pixels or a score more than 0.01.

Needs ``pip install -r training/requirements.txt onnx onnxruntime``.
"""

from __future__ import annotations

import argparse
import sys
from collections.abc import Iterator, Sequence
from typing import Any

PATCH_PX = 400  # src/onnx.rs PATCH_PX
OPSET = 17
INPUT = "image"
OUTPUTS = ("boxes", "scores")


def load_deepforest(weights_dir: str, checkpoint: str) -> Any:
    """The DeepForest LightningModule, built like bridge/deepforest_bridge.py did."""
    from deepforest import main as deepforest_main

    local = {"model": {"name": weights_dir}}
    if checkpoint:
        config_args = {**local, "train": {"csv_file": None}, "validation": {"csv_file": None}}
        model = deepforest_main.deepforest.load_from_checkpoint(
            checkpoint, map_location="cpu", config_args=config_args
        )
    else:
        model = deepforest_main.deepforest(config_args=local)
    model.model.nms_thresh = model.config.nms_thresh
    model.model.score_thresh = model.config.score_thresh
    return model.eval()


def exportable(retinanet: Any) -> Any:
    import torch

    class Detector(torch.nn.Module):
        """Tensor in, (boxes, scores) out: the one-class RetinaNet as ONNX sees it."""

        def __init__(self, inner: Any) -> None:
            super().__init__()
            self.inner = inner

        def forward(self, image: torch.Tensor) -> tuple[torch.Tensor, torch.Tensor]:
            detections = self.inner(image)[0]
            return detections["boxes"], detections["scores"]

    return Detector(retinanet).eval()


def export(weights_dir: str, checkpoint: str, out: str) -> None:
    import torch

    model = exportable(load_deepforest(weights_dir, checkpoint).model)
    sample = torch.rand(1, 3, PATCH_PX, PATCH_PX)
    with torch.no_grad():
        torch.onnx.export(
            model,
            (sample,),
            out,
            input_names=[INPUT],
            output_names=list(OUTPUTS),
            dynamic_axes={INPUT: {2: "height", 3: "width"}, "boxes": {0: "n"}, "scores": {0: "n"}},
            opset_version=OPSET,
            do_constant_folding=True,
            dynamo=False,
        )
    print(f"wrote {out}")


def read_rgb(path: str, scale: float) -> Any:
    import numpy as np
    from PIL import Image

    image = Image.open(path).convert("RGB")
    if scale != 1.0:
        size = (round(image.width * scale), round(image.height * scale))
        image = image.resize(size, Image.Resampling.BILINEAR)
    return np.asarray(image, dtype=np.float32) / 255.0


def samples(paths: Sequence[str], scale: float) -> Iterator[tuple[str, Any]]:
    """A few 400 px patches from each photo, plus the whole downscaled frame."""
    for path in paths:
        rgb = read_rgb(path, scale)
        height, width, _ = rgb.shape
        corners = [(0, 0), (width - PATCH_PX, height - PATCH_PX), ((width - PATCH_PX) // 2, 0)]
        for x, y in corners:
            yield f"{path} patch {x},{y}", rgb[y : y + PATCH_PX, x : x + PATCH_PX]
        yield f"{path} frame {width}x{height}", rgb


def match(reference: Any, candidate: Any, tolerance: float) -> list[str]:
    """Pair every reference box with the candidate box nearest to it."""
    import numpy as np

    (ref_boxes, ref_scores), (boxes, scores) = reference, candidate
    problems = []
    if len(ref_boxes) != len(boxes):
        problems.append(f"{len(ref_boxes)} boxes in PyTorch, {len(boxes)} in ONNX")
    for box, score in zip(ref_boxes, ref_scores, strict=False):
        if len(boxes) == 0:
            break
        distance = np.abs(boxes - box).max(axis=1)
        nearest = int(distance.argmin())
        if distance[nearest] > tolerance or abs(scores[nearest] - score) > 0.01:
            problems.append(
                f"box {box.round(1)} ({score:.3f}) nearest ONNX box "
                f"{boxes[nearest].round(1)} ({scores[nearest]:.3f})"
            )
    return problems


def verify(
    weights_dir: str, checkpoint: str, onnx_path: str, images: Sequence[str], scale: float,
    tolerance: float,
) -> int:
    import numpy as np
    import onnxruntime
    import torch

    model = exportable(load_deepforest(weights_dir, checkpoint).model)
    session = onnxruntime.InferenceSession(onnx_path, providers=["CPUExecutionProvider"])
    failures = 0
    for name, rgb in samples(images, scale):
        chw = np.ascontiguousarray(rgb.transpose(2, 0, 1)[None])
        with torch.no_grad():
            boxes, scores = model(torch.from_numpy(chw))
        reference = (boxes.numpy(), scores.numpy())
        candidate = tuple(session.run(list(OUTPUTS), {INPUT: chw}))
        problems = match(reference, candidate, tolerance)
        failures += bool(problems)
        status = "FAIL" if problems else "ok"
        print(f"{status:4} {name}: {len(reference[0])} boxes")
        for problem in problems[:5]:
            print(f"     {problem}")
    return 1 if failures else 0


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("export", "verify"):
        command = commands.add_parser(name)
        command.add_argument("--weights", required=True, help="deepforest-tree snapshot folder")
        command.add_argument("--checkpoint", default="", help="fine-tuned .pt (optional)")
    commands.choices["export"].add_argument("--out", required=True)
    check = commands.choices["verify"]
    check.add_argument("--onnx", required=True)
    check.add_argument("--images", nargs="+", required=True)
    check.add_argument("--scale", type=float, default=0.25, help="photo resize before cutting")
    check.add_argument("--tolerance", type=float, default=1.0, help="box tolerance in pixels")
    args = parser.parse_args(argv)
    if args.command == "export":
        export(args.weights, args.checkpoint, args.out)
        return 0
    return verify(args.weights, args.checkpoint, args.onnx, args.images, args.scale, args.tolerance)


if __name__ == "__main__":
    sys.exit(main())
