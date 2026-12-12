"""Unit tests for Module 7 persistent model caching, GPU policy, and tiling.

Run from plugins/tree_detection:
    python -m unittest discover -s tests -v
"""

from __future__ import annotations

import hashlib
import json
import struct
import tempfile
import threading
import time
import unittest
from pathlib import Path

from bridge.inference_engine import (
    GpuPolicy,
    HardwareProbe,
    compute_tile_windows,
    select_device,
)
from bridge.model_cache import (
    CACHE_SCHEMA_VERSION,
    DEFAULT_MODEL_ID,
    MANIFEST_FILENAME,
    ModelCacheError,
    ensure_pretrained_model,
    inspect_cache,
    validate_checkpoint_path,
)


def _fake_safetensors_bytes() -> bytes:
    header = json.dumps({"weight": {"dtype": "F32", "shape": [1], "data_offsets": [0, 4]}}).encode(
        "utf-8"
    )
    return struct.pack("<Q", len(header)) + header + b"\x00\x00\x80\x3f"


def _fake_config_bytes() -> bytes:
    return json.dumps({"num_classes": 1, "label_dict": {"Tree": 0}}).encode("utf-8")


def _make_fake_downloader(counter: dict[str, int], delay_s: float = 0.0):
    def _download(url: str, dest_tmp: Path) -> tuple[str, int, str | None]:
        if delay_s > 0:
            time.sleep(delay_s)
        data = _fake_config_bytes() if url.endswith("config.json") else _fake_safetensors_bytes()
        dest_tmp.write_bytes(data)
        counter["calls"] += 1
        return hashlib.sha256(data).hexdigest(), len(data), "etag-test-1"

    return _download


class ModelCacheTests(unittest.TestCase):
    def test_first_run_downloads_and_second_run_hits_cache_without_network(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            counter = {"calls": 0}
            first = ensure_pretrained_model(
                DEFAULT_MODEL_ID, cache_dir=tmp, downloader=_make_fake_downloader(counter)
            )
            self.assertFalse(first.cache_hit)
            self.assertEqual(counter["calls"], 2)
            self.assertTrue(first.weights_path.is_file())
            self.assertTrue(first.manifest_path.is_file())
            self.assertEqual(list(first.cache_dir.glob("*.tmp.*")), [])

            def _forbidden(_url: str, _dest: Path) -> tuple[str, int, str | None]:
                raise AssertionError("Cache hit must never trigger a network download")

            second = ensure_pretrained_model(
                DEFAULT_MODEL_ID, cache_dir=tmp, downloader=_forbidden
            )
            self.assertTrue(second.cache_hit)
            self.assertEqual(second.weights_sha256, first.weights_sha256)
            status = inspect_cache(DEFAULT_MODEL_ID, cache_dir=tmp, verify_checksums=True)
            self.assertEqual(status["status"], "cached")
            self.assertTrue(status["cached"])

    def test_concurrent_requests_download_only_once(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            counter = {"calls": 0}
            results = []
            errors = []

            def _worker() -> None:
                try:
                    res = ensure_pretrained_model(
                        DEFAULT_MODEL_ID,
                        cache_dir=tmp,
                        downloader=_make_fake_downloader(counter, delay_s=0.05),
                    )
                    results.append(res)
                except Exception as exc:  # pragma: no cover
                    errors.append(exc)

            threads = [threading.Thread(target=_worker) for _ in range(4)]
            for t in threads:
                t.start()
            for t in threads:
                t.join()

            self.assertEqual(errors, [])
            self.assertEqual(len(results), 4)
            # Only one worker downloads the 2 files; the other 3 observe cache hits.
            self.assertEqual(counter["calls"], 2)
            self.assertEqual(sum(1 for r in results if not r.cache_hit), 1)
            self.assertEqual(sum(1 for r in results if r.cache_hit), 3)

    def test_interrupted_download_cleans_up_temp_files_safely(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:

            def _failing_download(url: str, dest_tmp: Path) -> tuple[str, int, str | None]:
                dest_tmp.write_bytes(b"partial-bytes")
                if url.endswith("model.safetensors"):
                    raise ModelCacheError("Simulated network interruption")
                data = _fake_config_bytes()
                dest_tmp.write_bytes(data)
                return hashlib.sha256(data).hexdigest(), len(data), None

            with self.assertRaises(ModelCacheError):
                ensure_pretrained_model(
                    DEFAULT_MODEL_ID, cache_dir=tmp, downloader=_failing_download
                )

            model_dir = Path(tmp) / "weecology--deepforest-tree"
            self.assertEqual(list(model_dir.glob("*.tmp.*")), [])
            self.assertFalse((model_dir / MANIFEST_FILENAME).exists())

    def test_corrupted_weights_or_incompatible_manifest_raises_clear_error(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            counter = {"calls": 0}
            cached = ensure_pretrained_model(
                DEFAULT_MODEL_ID, cache_dir=tmp, downloader=_make_fake_downloader(counter)
            )
            # Corrupt weights bytes while keeping file size identical.
            raw = bytearray(cached.weights_path.read_bytes())
            raw[-1] ^= 0xFF
            cached.weights_path.write_bytes(bytes(raw))

            with self.assertRaises(ModelCacheError) as ctx:
                ensure_pretrained_model(DEFAULT_MODEL_ID, cache_dir=tmp)
            self.assertIn("SHA-256", str(ctx.exception))

            status = inspect_cache(DEFAULT_MODEL_ID, cache_dir=tmp, verify_checksums=True)
            self.assertEqual(status["status"], "corrupted")

            # Incompatible schema version.
            manifest = json.loads(cached.manifest_path.read_text(encoding="utf-8"))
            manifest["schema_version"] = CACHE_SCHEMA_VERSION + 99
            cached.manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
            with self.assertRaises(ModelCacheError) as schema_ctx:
                ensure_pretrained_model(DEFAULT_MODEL_ID, cache_dir=tmp)
            self.assertIn("Incompatible", str(schema_ctx.exception))

    def test_custom_checkpoint_validation_rejects_missing_and_truncated(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaises(ModelCacheError):
                validate_checkpoint_path(str(Path(tmp) / "missing.pt"))
            tiny = Path(tmp) / "tiny.pt"
            tiny.write_bytes(b"short")
            with self.assertRaises(ModelCacheError):
                validate_checkpoint_path(str(tiny))


class GpuPolicyAndTilingTests(unittest.TestCase):
    def test_select_device_uses_cuda_when_available_and_optional(self) -> None:
        hw = HardwareProbe(
            torch_version="2.14.1+cu126",
            cuda_compiled_version="12.6",
            cuda_available=True,
            device_count=1,
            device_name="NVIDIA GeForce RTX 2050",
            vram_mb=4096,
            compute_capability=(8, 6),
            fp16_supported=True,
        )
        sel = select_device(GpuPolicy(support="optional", driver="cuda"), probe=hw)
        self.assertEqual(sel.device_type, "cuda")
        self.assertTrue(sel.mixed_precision)
        self.assertEqual(sel.batch_size, 8)
        self.assertIsNone(sel.fallback_reason)

    def test_select_device_falls_back_to_cpu_honestly_when_cuda_unavailable(self) -> None:
        hw = HardwareProbe(
            torch_version="2.14.1+cpu",
            cuda_compiled_version=None,
            cuda_available=False,
            device_count=0,
            device_name=None,
            vram_mb=None,
            compute_capability=None,
            fp16_supported=False,
        )
        sel = select_device(GpuPolicy(support="optional", driver="cuda"), probe=hw)
        self.assertEqual(sel.device_type, "cpu")
        self.assertFalse(sel.mixed_precision)
        self.assertIsNotNone(sel.fallback_reason)

    def test_select_device_errors_when_gpu_required_but_missing(self) -> None:
        hw = HardwareProbe(
            torch_version="2.14.1+cpu",
            cuda_compiled_version=None,
            cuda_available=False,
            device_count=0,
            device_name=None,
            vram_mb=None,
            compute_capability=None,
            fp16_supported=False,
        )
        with self.assertRaises(RuntimeError):
            select_device(GpuPolicy(support="required", driver="cuda"), probe=hw)

    def test_select_device_respects_none_policy_and_cpu_override(self) -> None:
        hw = HardwareProbe(
            torch_version="2.14.1+cu126",
            cuda_compiled_version="12.6",
            cuda_available=True,
            device_count=1,
            device_name="NVIDIA GeForce RTX 2050",
            vram_mb=4096,
            compute_capability=(8, 6),
            fp16_supported=True,
        )
        sel_none = select_device(GpuPolicy(support="none", driver="cuda"), probe=hw)
        self.assertEqual(sel_none.device_type, "cpu")
        sel_cpu = select_device(
            GpuPolicy(support="optional", driver="cuda"), probe=hw, device_override="cpu"
        )
        self.assertEqual(sel_cpu.device_type, "cpu")

    def test_tile_windows_cover_full_image_including_edges(self) -> None:
        windows = compute_tile_windows(height=640, width=640, patch_px=400, patch_overlap=0.4)
        self.assertEqual(len(windows), 4)
        self.assertIn((0, 0, 400, 400), windows)
        self.assertIn((240, 240, 640, 640), windows)
        small = compute_tile_windows(height=180, width=220, patch_px=400, patch_overlap=0.4)
        self.assertEqual(small, [(0, 0, 220, 180)])


if __name__ == "__main__":
    unittest.main()
