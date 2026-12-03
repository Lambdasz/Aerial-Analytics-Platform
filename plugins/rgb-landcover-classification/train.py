#!/usr/bin/env python3
"""Train or fine-tune the Module 8 DeepLabV3+ model on paired RGB images and per-pixel label masks.

Dataset layout:
  dataset/images/*.jpg (or .png / .tif)
  dataset/masks/*.png  (single-channel uint8; pixel values 0..5):
    0 = unclassified / ignore
    1 = vegetation
    2 = bare_soil
    3 = water
    4 = built_up
    5 = other

Features:
  - Exact per-pixel label mapping (1..5 -> model channels 0..4, 0 -> ignore_index=255)
  - ImageNet normalization matching inference (`main.py` & `core/classify.py`)
  - Automatic sliding-window patch slicing (`--tile-size 512`, `--tile-overlap 64`)
  - Class-balanced Weighted Cross-Entropy + Soft Dice Loss for imbalanced aerial scenes
  - Geometric & photometric augmentations on train patches
  - Per-class IoU & validation mIoU tracking, saving best checkpoint with full metadata
  - Fine-tuning from existing weights via `--resume`

Example:
  python train.py --images dataset/images --masks dataset/masks \
      --output models/deeplabv3plus_resnet101.pt \
      --resume models/deeplabv3plus_resnet101.pt \
      --epochs 30 --batch-size 4 --tile-size 512
"""
from __future__ import annotations

import argparse
from datetime import datetime, timezone
from pathlib import Path

import numpy as np

IMAGENET_MEAN = [0.485, 0.456, 0.406]
IMAGENET_STD = [0.229, 0.224, 0.225]
CLASS_NAMES = ["vegetation", "bare_soil", "water", "built_up", "other"]
IGNORE_INDEX = 255
IMAGE_EXTS = {".jpg", ".jpeg", ".png", ".tif", ".tiff"}


def _tile_starts(length: int, tile_size: int, overlap: int) -> list[int]:
    if length <= tile_size:
        return [0]
    stride = max(1, tile_size - overlap)
    starts = list(range(0, length - tile_size + 1, stride))
    if starts[-1] + tile_size < length:
        starts.append(length - tile_size)
    return starts


def encode_label_mask(mask_uint8: np.ndarray) -> np.ndarray:
    """Convert dataset mask (0=ignore, 1..5=classes) to training targets (0..4, 255=ignore)."""
    arr = np.asarray(mask_uint8, dtype=np.int64)
    target = np.full(arr.shape, IGNORE_INDEX, dtype=np.int64)
    valid = (arr >= 1) & (arr <= 5)
    target[valid] = arr[valid] - 1
    return target


def compute_class_weights(patches: list[tuple[Path, Path, int, int, int, int]], num_classes: int = 5) -> np.ndarray:
    """Compute inverse-frequency balanced class weights (capped) across labeled pixels."""
    from PIL import Image

    counts = np.zeros(num_classes, dtype=np.float64)
    seen_masks: set[Path] = set()
    for _, mask_path, *_ in patches:
        if mask_path in seen_masks:
            continue
        seen_masks.add(mask_path)
        arr = np.asarray(Image.open(mask_path).convert("L"), dtype=np.uint8)
        for cid in range(1, num_classes + 1):
            counts[cid - 1] += float(np.count_nonzero(arr == cid))

    total = counts.sum()
    if total <= 0:
        return np.ones(num_classes, dtype=np.float32)
    weights = np.ones(num_classes, dtype=np.float32)
    present = counts > 0
    if present.any():
        freq = counts[present] / total
        raw = 1.0 / np.sqrt(freq + 1e-6)
        raw = raw / raw.mean()
        weights[present] = np.clip(raw, 0.5, 4.0).astype(np.float32)
    return weights


def main() -> int:
    parser = argparse.ArgumentParser(description="Train/fine-tune Module 8 DeepLabV3+ per-pixel segmentation model.")
    parser.add_argument("--images", type=Path, required=True, help="Directory of RGB training images")
    parser.add_argument("--masks", type=Path, required=True, help="Directory of uint8 label masks (0..5)")
    parser.add_argument("--output", type=Path, required=True, help="Output checkpoint .pt path")
    parser.add_argument("--backbone", choices=("resnet101", "xception"), default="resnet101")
    parser.add_argument("--resume", type=Path, default=None, help="Optional checkpoint .pt to fine-tune from")
    parser.add_argument("--no-pretrained", action="store_true", help="Disable ImageNet pretrained encoder weights")
    parser.add_argument("--tile-size", type=int, default=512, help="Per-pixel patch size (multiple of 32)")
    parser.add_argument("--tile-overlap", type=int, default=64, help="Overlap between extracted patches")
    parser.add_argument("--epochs", type=int, default=30)
    parser.add_argument("--batch-size", type=int, default=4)
    parser.add_argument("--learning-rate", type=float, default=1e-4)
    parser.add_argument("--val-split", type=float, default=0.15, help="Fraction of patches held out for validation")
    parser.add_argument("--device", choices=("auto", "cuda", "cpu"), default="auto")
    parser.add_argument("--seed", type=int, default=42)
    args = parser.parse_args()

    try:
        import torch
        import torch.nn.functional as F
        from PIL import Image
        from torch.utils.data import DataLoader, Dataset
        from core.classify import load_checkpoint_state_dict
        from model import build_model
    except ImportError as exc:
        raise SystemExit(f"Training dependencies are unavailable: {exc}") from exc

    rng = np.random.default_rng(args.seed)
    torch.manual_seed(args.seed)

    image_files = sorted(p for p in args.images.iterdir() if p.is_file() and p.suffix.lower() in IMAGE_EXTS)
    mask_map = {p.stem: p for p in args.masks.iterdir() if p.is_file()}
    if not image_files:
        raise SystemExit(f"No training images found in: {args.images}")
    missing = [p.name for p in image_files if p.stem not in mask_map]
    if missing:
        raise SystemExit(f"Missing matching label masks for: {', '.join(missing[:5])}")

    # Slice images into per-pixel training patches
    tile_size = max(64, ((args.tile_size + 31) // 32) * 32)
    overlap = max(0, min(args.tile_overlap, tile_size // 2))
    patches: list[tuple[Path, Path, int, int, int, int]] = []
    for img_path in image_files:
        mask_path = mask_map[img_path.stem]
        with Image.open(img_path) as im:
            w, h = im.size
        with Image.open(mask_path) as mk:
            mw, mh = mk.size
            if (mw, mh) != (w, h):
                raise SystemExit(f"Mask size {(mw, mh)} != image size {(w, h)} for {img_path.name}")
            mask_arr = np.asarray(mk.convert("L"), dtype=np.uint8)
        for y0 in _tile_starts(h, tile_size, overlap):
            y1 = min(h, y0 + tile_size)
            for x0 in _tile_starts(w, tile_size, overlap):
                x1 = min(w, x0 + tile_size)
                patch_mask = mask_arr[y0:y1, x0:x1]
                if np.any((patch_mask >= 1) & (patch_mask <= 5)):
                    patches.append((img_path, mask_path, x0, y0, x1, y1))

    if not patches:
        raise SystemExit("No labeled pixels (values 1..5) found in masks.")

    order = rng.permutation(len(patches)).tolist()
    val_count = int(round(len(patches) * args.val_split)) if (len(patches) >= 4 and args.val_split > 0) else 0
    val_patches = [patches[i] for i in order[:val_count]]
    train_patches = [patches[i] for i in order[val_count:]]
    print(f"Dataset ready: {len(image_files)} images -> {len(train_patches)} train patches, {len(val_patches)} val patches (tile={tile_size})")

    mean_arr = np.asarray(IMAGENET_MEAN, dtype=np.float32).reshape(1, 1, 3)
    std_arr = np.asarray(IMAGENET_STD, dtype=np.float32).reshape(1, 1, 3)

    class TiledSegmentationDataset(Dataset):
        def __init__(self, items, augment: bool):
            self.items = items
            self.augment = augment

        def __len__(self):
            return len(self.items)

        def __getitem__(self, idx):
            img_path, mask_path, x0, y0, x1, y1 = self.items[idx]
            with Image.open(img_path) as im:
                rgb = np.asarray(im.convert("RGB").crop((x0, y0, x1, y1)), dtype=np.float32)
            with Image.open(mask_path) as mk:
                mask = np.asarray(mk.convert("L").crop((x0, y0, x1, y1)), dtype=np.uint8)

            ph, pw = rgb.shape[:2]
            if ph < tile_size or pw < tile_size:
                pad_h, pad_w = tile_size - ph, tile_size - pw
                rgb = np.pad(rgb, ((0, pad_h), (0, pad_w), (0, 0)), mode="reflect" if (ph > 1 and pw > 1) else "edge")
                mask = np.pad(mask, ((0, pad_h), (0, pad_w)), mode="constant", constant_values=0)

            if self.augment:
                if rng.random() < 0.5:
                    rgb = np.ascontiguousarray(rgb[:, ::-1])
                    mask = np.ascontiguousarray(mask[:, ::-1])
                if rng.random() < 0.5:
                    rgb = np.ascontiguousarray(rgb[::-1, :])
                    mask = np.ascontiguousarray(mask[::-1, :])
                k = int(rng.integers(0, 4))
                if k:
                    rgb = np.ascontiguousarray(np.rot90(rgb, k))
                    mask = np.ascontiguousarray(np.rot90(mask, k))
                # Mild brightness/contrast jitter for drone illumination robustness
                alpha = float(rng.uniform(0.9, 1.1))
                beta = float(rng.uniform(-10.0, 10.0))
                rgb = np.clip(rgb * alpha + beta, 0.0, 255.0)

            rgb = (rgb / 255.0 - mean_arr) / std_arr
            target = encode_label_mask(mask)
            return torch.from_numpy(rgb).permute(2, 0, 1).float(), torch.from_numpy(target).long()

    device = torch.device("cuda" if (args.device == "cuda" or (args.device == "auto" and torch.cuda.is_available())) else "cpu")
    print(f"Training device: {device}")

    use_pretrained = (args.resume is None) and (not args.no_pretrained)
    model = build_model(args.backbone, len(CLASS_NAMES), pretrained=use_pretrained).to(device)
    if args.resume is not None:
        if not args.resume.is_file():
            raise SystemExit(f"Resume checkpoint not found: {args.resume}")
        ckpt = torch.load(args.resume, map_location=device, weights_only=True)
        model.load_state_dict(load_checkpoint_state_dict(ckpt))
        print(f"Resumed weights from: {args.resume}")

    class_weights = torch.from_numpy(compute_class_weights(train_patches, len(CLASS_NAMES))).to(device)
    print("Balanced class weights:", {name: round(float(w), 3) for name, w in zip(CLASS_NAMES, class_weights)})

    def soft_dice_loss(logits, targets):
        valid = targets != IGNORE_INDEX
        if not valid.any():
            return logits.sum() * 0.0
        probs = torch.softmax(logits, dim=1)
        safe_targets = torch.where(valid, targets, torch.zeros_like(targets))
        one_hot = F.one_hot(safe_targets, num_classes=len(CLASS_NAMES)).permute(0, 3, 1, 2).float()
        valid_f = valid.unsqueeze(1).float()
        probs = probs * valid_f
        one_hot = one_hot * valid_f
        inter = (probs * one_hot).sum(dim=(0, 2, 3))
        denom = probs.sum(dim=(0, 2, 3)) + one_hot.sum(dim=(0, 2, 3))
        present = one_hot.sum(dim=(0, 2, 3)) > 0
        if not present.any():
            return logits.sum() * 0.0
        dice = (2.0 * inter[present] + 1.0) / (denom[present] + 1.0)
        return 1.0 - dice.mean()

    train_loader = DataLoader(
        TiledSegmentationDataset(train_patches, augment=True),
        batch_size=min(args.batch_size, len(train_patches)),
        shuffle=True,
        drop_last=len(train_patches) > args.batch_size,
    )
    val_loader = (
        DataLoader(TiledSegmentationDataset(val_patches, augment=False), batch_size=min(args.batch_size, len(val_patches)), shuffle=False)
        if val_patches
        else None
    )

    optimizer = torch.optim.AdamW(model.parameters(), lr=args.learning_rate, weight_decay=1e-4)
    scheduler = torch.optim.lr_scheduler.CosineAnnealingLR(optimizer, T_max=max(1, args.epochs))

    best_score = float("-inf")
    best_epoch = 0
    best_state = None

    for epoch in range(1, args.epochs + 1):
        model.train()
        loss_total = 0.0
        steps = 0
        for imgs, targets in train_loader:
            if imgs.shape[0] == 1 and len(train_patches) > 1:
                continue  # avoid BatchNorm error on trailing singleton batch
            imgs, targets = imgs.to(device), targets.to(device)
            if imgs.shape[0] == 1:
                model.eval()
            optimizer.zero_grad()
            logits = model(imgs)
            ce = F.cross_entropy(logits, targets, weight=class_weights, ignore_index=IGNORE_INDEX)
            dice = soft_dice_loss(logits, targets)
            loss = ce + 0.5 * dice
            loss.backward()
            optimizer.step()
            loss_total += float(loss.detach())
            steps += 1
        scheduler.step()
        train_loss = loss_total / max(1, steps)

        val_miou = None
        if val_loader is not None:
            model.eval()
            inter = np.zeros(len(CLASS_NAMES), dtype=np.float64)
            union = np.zeros(len(CLASS_NAMES), dtype=np.float64)
            with torch.no_grad():
                for imgs, targets in val_loader:
                    imgs, targets = imgs.to(device), targets.to(device)
                    preds = model(imgs).argmax(dim=1)
                    valid = targets != IGNORE_INDEX
                    for c in range(len(CLASS_NAMES)):
                        p_c = (preds == c) & valid
                        t_c = (targets == c) & valid
                        inter[c] += float((p_c & t_c).sum().item())
                        union[c] += float((p_c | t_c).sum().item())
            present = union > 0
            val_miou = float((inter[present] / union[present]).mean()) if present.any() else 0.0
            score = val_miou
            print(f"epoch={epoch}/{args.epochs} train_loss={train_loss:.4f} val_miou={val_miou:.4f}")
        else:
            score = -train_loss
            print(f"epoch={epoch}/{args.epochs} train_loss={train_loss:.4f}")

        if score > best_score:
            best_score = score
            best_epoch = epoch
            best_state = {k: v.detach().cpu().clone() for k, v in model.state_dict().items()}

    args.output.parent.mkdir(parents=True, exist_ok=True)
    checkpoint_out = {
        "state_dict": best_state if best_state is not None else model.state_dict(),
        "model_id": f"deeplabv3plus_{args.backbone}",
        "backbone": args.backbone,
        "num_classes": len(CLASS_NAMES),
        "class_names": CLASS_NAMES,
        "input_size": tile_size,
        "normalization": {"mean": IMAGENET_MEAN, "std": IMAGENET_STD, "scale": 255.0},
        "output_stride": 16,
        "val_miou": round(best_score, 4) if val_loader is not None else None,
        "best_epoch": best_epoch,
        "trained_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S"),
        "pretrained_imagenet": use_pretrained,
    }
    torch.save(checkpoint_out, args.output)
    print(f"Saved checkpoint: {args.output.resolve()} (best_epoch={best_epoch}, val_miou={checkpoint_out['val_miou']})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
