#!/usr/bin/env python3
"""Export trained DeepLabV3+ PyTorch (.pt) weights to ONNX (.onnx) for the Rust runtime.

Usage:
    python export_onnx.py \
        --weights models/deeplabv3plus_resnet101.pt \
        --output models/deeplabv3plus_resnet101.onnx \
        --backbone resnet101 \
        --tile-size 512 \
        --verify
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import numpy as np
import torch

from core.classify import extract_checkpoint_preprocessing, load_checkpoint_state_dict
from model import build_model


def build_export_metadata(
    backbone: str,
    num_classes: int,
    tile_size: int,
    preprocessing: dict,
    opset: int,
) -> dict:
    """Build pure sidecar metadata consumed by the Rust inference shell."""
    return {
        "model_family": "DeepLabV3+",
        "backbone": backbone,
        "num_classes": num_classes,
        "input_name": "rgb_nchw",
        "output_name": "logits_nchw",
        "input_size": tile_size,
        "opset_version": opset,
        "preprocessing": {
            "scale": preprocessing.get("scale", 255.0),
            "mean": preprocessing.get("mean"),
            "std": preprocessing.get("std"),
        },
    }


def verify_onnx_parity(
    model: torch.nn.Module,
    onnx_path: Path,
    dummy_input: torch.Tensor,
    atol: float = 1e-3,
) -> float:
    """Compare PyTorch vs ONNX Runtime outputs and return max absolute error."""
    try:
        import onnxruntime as ort
    except ImportError as exc:
        raise RuntimeError(
            "onnxruntime is required for --verify. Install with: pip install onnx onnxruntime"
        ) from exc

    with torch.no_grad():
        torch_out = model(dummy_input).cpu().numpy()

    session = ort.InferenceSession(str(onnx_path), providers=["CPUExecutionProvider"])
    ort_out = session.run(None, {"rgb_nchw": dummy_input.cpu().numpy()})[0]
    max_diff = float(np.max(np.abs(torch_out - ort_out)))
    if max_diff > atol:
        raise RuntimeError(f"ONNX parity check failed: max_abs_diff={max_diff:.6f} > {atol}")
    return max_diff


def export_model(
    weights_path: Path,
    output_path: Path,
    backbone: str = "resnet101",
    num_classes: int = 5,
    tile_size: int = 512,
    opset: int = 17,
    dynamic_spatial: bool = True,
    verify: bool = False,
) -> Path:
    if not weights_path.is_file():
        raise FileNotFoundError(f"Checkpoint not found: {weights_path}")

    checkpoint = torch.load(weights_path, map_location="cpu", weights_only=True)
    state_dict = load_checkpoint_state_dict(checkpoint)
    prep = extract_checkpoint_preprocessing(checkpoint)

    if isinstance(checkpoint, dict) and checkpoint.get("backbone") in {"resnet101", "xception"}:
        backbone = str(checkpoint["backbone"])

    model = build_model(backbone=backbone, num_classes=num_classes, pretrained=False)
    model.load_state_dict(state_dict)
    model.eval()

    dummy = torch.randn(1, 3, tile_size, tile_size, dtype=torch.float32)
    output_path.parent.mkdir(parents=True, exist_ok=True)

    dynamic_axes = (
        {"rgb_nchw": {2: "height", 3: "width"}, "logits_nchw": {2: "height", 3: "width"}}
        if dynamic_spatial
        else None
    )

    export_kwargs = dict(
        export_params=True,
        opset_version=opset,
        do_constant_folding=True,
        input_names=["rgb_nchw"],
        output_names=["logits_nchw"],
        dynamic_axes=dynamic_axes,
    )
    try:
        torch.onnx.export(model, dummy, str(output_path), dynamo=False, **export_kwargs)
    except TypeError:
        torch.onnx.export(model, dummy, str(output_path), **export_kwargs)

    meta = build_export_metadata(backbone, num_classes, tile_size, prep, opset)
    meta_path = output_path.with_suffix(".onnx.json")
    meta_path.write_text(json.dumps(meta, indent=2), encoding="utf-8")

    if verify:
        max_diff = verify_onnx_parity(model, output_path, dummy)
        print(f"Parity OK (max_abs_diff={max_diff:.6e})")

    print(f"Exported ONNX model: {output_path}")
    print(f"Exported metadata:   {meta_path}")
    return output_path


def main() -> int:
    parser = argparse.ArgumentParser(description="Export DeepLabV3+ .pt weights to ONNX.")
    parser.add_argument("--weights", type=Path, default=Path("models/deeplabv3plus_resnet101.pt"))
    parser.add_argument("--output", type=Path, default=Path("models/deeplabv3plus_resnet101.onnx"))
    parser.add_argument("--backbone", choices=["resnet101", "xception"], default="resnet101")
    parser.add_argument("--num-classes", type=int, default=5)
    parser.add_argument("--tile-size", type=int, default=512)
    parser.add_argument("--opset", type=int, default=17)
    parser.add_argument("--static", action="store_true", help="Disable dynamic H/W axes")
    parser.add_argument("--verify", action="store_true", help="Verify parity with onnxruntime")
    args = parser.parse_args()

    try:
        export_model(
            weights_path=args.weights,
            output_path=args.output,
            backbone=args.backbone,
            num_classes=args.num_classes,
            tile_size=args.tile_size,
            opset=args.opset,
            dynamic_spatial=not args.static,
            verify=args.verify,
        )
        return 0
    except Exception as exc:
        print(f"Export failed: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
