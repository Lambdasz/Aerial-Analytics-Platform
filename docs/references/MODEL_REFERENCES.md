# Module 7 — Machine Learning Model & Inference Documentation

This document details the deep learning tree-crown detector, persistent model cache, and NVIDIA CUDA GPU acceleration implemented in **Module 7 (Tree Detection & Counting)**.

---

## 1. Model Identity & Architecture

- **Model**: DeepForest Pretrained Tree Crown Detector (`weecology/deepforest-tree`)
- **Primary References**:
  - **Weinstein et al. (2020)**, _DeepForest: A Python package for RGB deep learning tree crown delineation_, Methods in Ecology and Evolution, 11(12), 1743–1751, https://doi.org/10.1111/2041-210X.13472 (`docs/references/weinstein_2020_deepforest_python_package.pdf`)
  - **Weinstein et al. (2021)**, _A benchmark dataset for canopy crown detection and delineation in co-registered airborne RGB, LiDAR and hyperspectral imagery from the National Ecological Observation Network_, PLOS Computational Biology, 17(7), e1009180, https://doi.org/10.1371/journal.pcbi.1009180 (`docs/references/weinstein_2021_neon_tree_crown_benchmark.pdf`)
  - **Zheng et al. (2023)**, _A Review of Individual Tree Crown Detection and Delineation from Optical Remote Sensing Images_, arXiv:2310.13481 (`docs/references/zheng_2023_itcd_optical_remote_sensing_review.pdf`)
  - **Zheng et al. (2021)**, _Enhancing Geometric Factors in Model Learning and Inference for Object Detection and Instance Segmentation_, IEEE Transactions on Cybernetics, arXiv:2005.03572 (`docs/references/zheng_2021_iou_nms_geometric_object_detection.pdf`)
- **Network Architecture**:
  - Single-stage object detector: `torchvision.models.detection.RetinaNet` with a `ResNet-50` + Feature Pyramid Network (FPN) backbone and `num_classes = 1` (`Tree`).
  - Default detection head parameters matching DeepForest 2.x release weights:
    - `score_thresh = 0.10` (candidate pre-filter before Module 7's user-configurable confidence filter)
    - `nms_thresh = 0.05` (per-tile Non-Maximum Suppression IoU threshold)
    - `mosaic_iou = 0.15` (cross-tile mosaic deduplication IoU threshold for sliding windows)
- **Official Source Repository**:
  - `https://huggingface.co/weecology/deepforest-tree/resolve/main/`
  - Artifacts: `config.json` (model metadata) and `model.safetensors` (~129.05 MB FP32 weights).

### Why Direct Torchvision Loading Replaced `deepforest.main`

Previously, Module 7 imported `deepforest.main`, which loaded PyTorch Lightning, GeoPandas, Rasterio, Transformers, and Matplotlib on every subprocess call (~11–13 seconds of pure Python import overhead), queried HuggingFace Hub over the network on every execution, and ran single-tile CPU DataLoaders (`dataloader_strategy="single"`).

`plugins/tree_detection/bridge/inference_engine.py` constructs the exact same `torchvision.models.detection.RetinaNet` architecture and loads the exact `model.safetensors` state dictionary from the persistent local cache (stripping any legacy `model.` prefix when loading custom `.pt` checkpoints). This preserves numerical output parity while eliminating redundant framework imports and unlocking native GPU execution.

---

## 2. Persistent Local Model Cache

Implemented in `plugins/tree_detection/bridge/model_cache.py`.

### Storage Location

Resolved in deterministic priority order so cached weights survive application restarts:

1. `AAP_MODEL_CACHE_DIR` environment variable (injected by `src-tauri/src/plugin_manager/executor/` as `<app-data-dir>/model_cache`).
2. Platform persistent user data directory:
   - Windows: `%LOCALAPPDATA%/aerial-analytics-platform/model_cache`
   - macOS: `~/Library/Application Support/aerial-analytics-platform/model_cache`
   - Linux: `$XDG_CACHE_HOME/aerial-analytics-platform/model_cache` or `~/.cache/aerial-analytics-platform/model_cache`

Each model lives under `<cache_root>/<sanitized_repo_id>/` (e.g., `weecology--deepforest-tree/`).

### Safety, Integrity, and Concurrency Guarantees

1. **First-run download & atomic replacement**: Each artifact streams into `<filename>.tmp.<pid>.<uuid>` inside the cache directory while computing SHA-256 incrementally; only after full download and validation does `os.replace()` atomically move it into place. Interrupted downloads clean up their `.tmp.*` file without corrupting existing artifacts.
2. **Cross-process locking**: Acquires `.download.lock` using `filelock.FileLock` (with OS-native `msvcrt`/`fcntl` fallback) so simultaneous detection requests never download duplicate copies or corrupt files in flight.
3. **Zero network on cache hit**: When `cache_manifest.json` exists and matches `CACHE_SCHEMA_VERSION`, `repo_id`, `revision`, file sizes, SHA-256 digests, valid JSON (`config.json`), and a valid safetensors binary header (`model.safetensors`), the model loads directly from disk with zero HTTP requests.
4. **Explicit failure diagnostics**: Missing, truncated, hash-mismatched, or structurally incompatible checkpoints raise `ModelCacheError` with actionable details instead of silently producing bogus detections.

---

## 3. GPU Acceleration & Execution Policy

Implemented in `plugins/tree_detection/bridge/inference_engine.py` and wired to Module 2's YAML contract (`plugins/tree_detection/plugin.yaml` → `execution.gpu`).

### Module 2 YAML Contract Integration

`plugins/tree_detection/plugin.yaml` declares:

```yaml
execution:
  timeout_seconds: 300
  gpu:
    support: optional
    driver: cuda
```

Module 7's Rust bridge (`plugins/tree_detection/src/bridge.rs`) reads `execution.gpu` directly from `plugins/tree_detection/plugin.yaml` (respecting any environment override) and propagates `AAP_GPU_SUPPORT` and `AAP_GPU_DRIVER` to the child Python bridge process without modifying Module 2's core executor. The bridge resolves device selection in this order:

- If `device="cpu"` or `AAP_GPU_SUPPORT="none"`: runs on CPU and records the explicit reason.
- If `device="cuda"` or `AAP_GPU_SUPPORT="required"`: requires verified CUDA availability through `torch.cuda.is_available()`; raises a clear error if CUDA cannot initialize.
- If `device="auto"` and `AAP_GPU_SUPPORT="optional"`: selects CUDA when NVIDIA hardware and CUDA-enabled PyTorch are available; safely falls back to CPU with an honest `fallback_reason` otherwise.

### GPU Optimizations Applied

- **In-memory model reuse**: `_MODEL_CACHE` caches the loaded `RetinaNet` instance per `(cache_key, device)` across all views in a run.
- **Zero-grad inference context**: All forward passes execute inside `torch.inference_mode()`.
- **Batched sliding-window tile inference**: For images larger than `patch_size` (400×400 px), tiles are stacked into GPU batches (adaptive batch size `8` for ≤6 GB VRAM GPUs, `16` for larger GPUs) with automatic halving on `torch.cuda.OutOfMemoryError` and safe CPU fallback only if batch size 1 still exceeds VRAM.
- **Automatic Mixed Precision (FP16 AMP)**: Enabled on CUDA GPUs with compute capability ≥ 7.0 (`torch.amp.autocast(device_type="cuda", dtype=torch.float16)`), verified for box-count parity against FP32.
- **On-device NMS**: Cross-tile mosaic NMS executes via `torchvision.ops.nms` on the active tensor device before a single host transfer of final coordinates.
- **CUDA-synchronized timing**: Calls `torch.cuda.synchronize()` before and after model load and inference blocks so reported `model_load_time_ms` and `inference_time_ms` reflect actual GPU completion rather than asynchronous kernel dispatch time.

---

## 4. Assumptions & Known Limitations

- **RGB-only domain**: DeepForest was trained on nadir airborne RGB imagery (~0.10 m/px NEON canopy data). Extreme oblique angles, very dense closed tropical canopies without height cues (CHM/LiDAR), or sub-20 px crown diameters can reduce recall (**Gan et al., 2023**; **Zheng et al., 2023**).
- **Subprocess isolation**: Module 2 spawns Module 7 as an isolated subprocess per job so plugin failures never crash the core Tauri app. Consequently, Python/PyTorch interpreter startup + loading 129 MB weights from SSD into VRAM takes ~2–3 s per job on cached warm runs (compared to >50 s previously on CPU with Lightning + network checks).
