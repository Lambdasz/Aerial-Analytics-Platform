"""Persistent local model cache for Module 7 (Tree Detection & Counting).

Manages official DeepForest RetinaNet weights without re-downloading on every
execution. Uses cross-process file locking, temporary-file streaming downloads,
atomic replacement, and SHA-256 + manifest version verification.

# REFERENCE: Weinstein et al. (2020), DeepForest: A Python package for RGB deep
# learning tree crown delineation, Methods in Ecology and Evolution 11(12):1743-1751,
# https://doi.org/10.1111/2041-210X.13472 (docs/references/weinstein_2020_deepforest_python_package.pdf)
# REFERENCE: Weinstein et al. (2021), A benchmark dataset for canopy crown detection and
# delineation in co-registered airborne RGB, LiDAR and hyperspectral imagery from the
# National Ecological Observation Network, PLOS Computational Biology 17(7):e1009180,
# https://doi.org/10.1371/journal.pcbi.1009180 (docs/references/weinstein_2021_neon_tree_crown_benchmark.pdf)
"""

from __future__ import annotations

import contextlib
import hashlib
import json
import os
import struct
import sys
import urllib.error
import urllib.request
import uuid
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Callable, Iterator

CACHE_SCHEMA_VERSION = 1
DEFAULT_MODEL_ID = "weecology/deepforest-tree"
DEFAULT_REVISION = "main"
DOWNLOAD_CHUNK_BYTES = 1 << 20  # 1 MiB
DOWNLOAD_TIMEOUT_S = 120
LOCK_TIMEOUT_S = 300
MANIFEST_FILENAME = "cache_manifest.json"
USER_AGENT = "AerialAnalyticsPlatform-Module07/1.2.0"

PRETRAINED_MODELS: dict[str, dict[str, Any]] = {
    DEFAULT_MODEL_ID: {
        "repo_id": DEFAULT_MODEL_ID,
        "revision": DEFAULT_REVISION,
        "architecture": "retinanet_resnet50_fpn",
        "files": ("config.json", "model.safetensors"),
        "base_url": "https://huggingface.co/weecology/deepforest-tree/resolve/main",
    }
}


class ModelCacheError(RuntimeError):
    """Raised when a model file is missing, corrupted, locked out, or incompatible."""


@dataclass(frozen=True)
class CachedModelFiles:
    """Verified local model files ready to load into PyTorch."""

    model_id: str
    revision: str
    cache_dir: Path
    config_path: Path
    weights_path: Path
    manifest_path: Path
    cache_hit: bool
    weights_sha256: str
    weights_size_bytes: int


def resolve_cache_dir(override: str | Path | None = None) -> Path:
    """Return a persistent model cache directory that survives app restarts."""
    if override is not None and str(override).strip():
        return Path(override).expanduser().resolve()

    env_dir = os.environ.get("AAP_MODEL_CACHE_DIR", "").strip()
    if env_dir:
        return Path(env_dir).expanduser().resolve()

    if sys.platform == "win32":
        base = os.environ.get("LOCALAPPDATA") or str(Path.home() / "AppData" / "Local")
        return Path(base) / "aerial-analytics-platform" / "model_cache"
    if sys.platform == "darwin":
        return Path.home() / "Library" / "Caches" / "aerial-analytics-platform" / "model_cache"
    xdg = os.environ.get("XDG_CACHE_HOME") or str(Path.home() / ".cache")
    return Path(xdg) / "aerial-analytics-platform" / "model_cache"


def _safe_model_slug(model_id: str) -> str:
    return model_id.strip().replace("/", "--").replace("\\", "--")


def model_cache_subdir(model_id: str = DEFAULT_MODEL_ID, cache_dir: str | Path | None = None) -> Path:
    return resolve_cache_dir(cache_dir) / _safe_model_slug(model_id)


def compute_sha256(path: Path) -> str:
    """Compute hex SHA-256 digest of a file in streaming chunks."""
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        while chunk := handle.read(DOWNLOAD_CHUNK_BYTES):
            digest.update(chunk)
    return digest.hexdigest()


def _validate_config_json(path: Path) -> dict[str, Any]:
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise ModelCacheError(f"Corrupted model config at '{path}': {exc}") from exc
    if not isinstance(data, dict):
        raise ModelCacheError(f"Incompatible model config at '{path}': expected JSON object")
    num_classes = data.get("num_classes")
    if num_classes is not None and (not isinstance(num_classes, int) or num_classes < 1):
        raise ModelCacheError(
            f"Incompatible model config at '{path}': invalid num_classes={num_classes!r}"
        )
    return data


def _validate_safetensors_header(path: Path) -> None:
    """Verify the safetensors binary framing (8-byte header length + valid UTF-8 JSON header)."""
    try:
        size = path.stat().st_size
        if size < 16:
            raise ModelCacheError(
                f"Corrupted model weights at '{path}': file too small ({size} bytes)"
            )
        with path.open("rb") as handle:
            raw_len = handle.read(8)
            if len(raw_len) != 8:
                raise ModelCacheError(f"Corrupted model weights at '{path}': truncated header")
            header_len = struct.unpack("<Q", raw_len)[0]
            if header_len == 0 or header_len > min(size - 8, 64 * 1024 * 1024):
                raise ModelCacheError(
                    f"Corrupted model weights at '{path}': invalid safetensors header length "
                    f"({header_len} bytes for {size}-byte file)"
                )
            header_bytes = handle.read(header_len)
        header = json.loads(header_bytes.decode("utf-8"))
        if not isinstance(header, dict) or not any(k != "__metadata__" for k in header):
            raise ModelCacheError(
                f"Incompatible model weights at '{path}': safetensors file contains no tensors"
            )
    except ModelCacheError:
        raise
    except (OSError, UnicodeDecodeError, json.JSONDecodeError, struct.error) as exc:
        raise ModelCacheError(f"Corrupted safetensors file at '{path}': {exc}") from exc


def _validate_downloaded_file(filename: str, path: Path) -> None:
    if filename.endswith(".json"):
        _validate_config_json(path)
    elif filename.endswith(".safetensors"):
        _validate_safetensors_header(path)
    elif path.stat().st_size == 0:
        raise ModelCacheError(f"Downloaded model artifact '{path}' is empty")


@contextlib.contextmanager
def _cross_process_lock(lock_path: Path, timeout_s: float = LOCK_TIMEOUT_S) -> Iterator[None]:
    """Serialize concurrent downloads across threads and processes."""
    lock_path.parent.mkdir(parents=True, exist_ok=True)
    try:
        from filelock import FileLock, Timeout

        lock = FileLock(str(lock_path), timeout=timeout_s)
        try:
            with lock:
                yield
        except Timeout as exc:
            raise ModelCacheError(
                f"Timed out waiting for model cache lock '{lock_path}' after {timeout_s}s"
            ) from exc
        return
    except ImportError:
        pass

    # Standard-library fallback when filelock is unavailable.
    with lock_path.open("a+b") as handle:
        if sys.platform == "win32":
            import msvcrt

            handle.seek(0)
            msvcrt.locking(handle.fileno(), msvcrt.LK_LOCK, 1)
            try:
                yield
            finally:
                handle.seek(0)
                msvcrt.locking(handle.fileno(), msvcrt.LK_UNLCK, 1)
        else:
            import fcntl

            fcntl.flock(handle.fileno(), fcntl.LOCK_EX)
            try:
                yield
            finally:
                fcntl.flock(handle.fileno(), fcntl.LOCK_UN)


def _atomic_write_json(target: Path, payload: dict[str, Any]) -> None:
    tmp_path = target.with_name(f"{target.name}.tmp.{os.getpid()}.{uuid.uuid4().hex}")
    try:
        tmp_path.write_text(json.dumps(payload, indent=2, sort_keys=True) + "\n", encoding="utf-8")
        os.replace(tmp_path, target)
    finally:
        if tmp_path.exists():
            with contextlib.suppress(OSError):
                tmp_path.unlink()


def _download_http_file(url: str, dest_tmp: Path) -> tuple[str, int, str | None]:
    """Stream an HTTPS file into `dest_tmp`, returning `(sha256, size_bytes, etag)`."""
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    digest = hashlib.sha256()
    total_bytes = 0
    etag: str | None = None
    try:
        with urllib.request.urlopen(request, timeout=DOWNLOAD_TIMEOUT_S) as response:
            etag = response.headers.get("X-Linked-Etag") or response.headers.get("ETag")
            expected_raw = response.headers.get("Content-Length")
            expected_len = int(expected_raw) if expected_raw and expected_raw.isdigit() else None
            with dest_tmp.open("wb") as out:
                while chunk := response.read(DOWNLOAD_CHUNK_BYTES):
                    out.write(chunk)
                    digest.update(chunk)
                    total_bytes += len(chunk)
                out.flush()
                os.fsync(out.fileno())
            if expected_len is not None and total_bytes != expected_len:
                raise ModelCacheError(
                    f"Interrupted download from '{url}': received {total_bytes} of {expected_len} bytes"
                )
    except ModelCacheError:
        raise
    except (urllib.error.URLError, TimeoutError, OSError) as exc:
        raise ModelCacheError(f"Failed to download model artifact from '{url}': {exc}") from exc

    if total_bytes == 0:
        raise ModelCacheError(f"Downloaded zero bytes from '{url}'")
    return digest.hexdigest(), total_bytes, etag.strip('"') if etag else None


def _verify_cached_manifest(
    model_dir: Path,
    model_id: str,
    spec: dict[str, Any],
    verify_checksums: bool = True,
) -> CachedModelFiles | None:
    """Return verified CachedModelFiles if cache is complete, None if empty, or raise if corrupt."""
    manifest_path = model_dir / MANIFEST_FILENAME
    required_files: tuple[str, ...] = tuple(spec["files"])
    existing_any = manifest_path.is_file() or any((model_dir / f).exists() for f in required_files)
    if not existing_any:
        return None
    if not manifest_path.is_file():
        raise ModelCacheError(
            f"Model cache at '{model_dir}' is incomplete or corrupted (missing {MANIFEST_FILENAME}). "
            "Delete the folder or clear the cache to re-download."
        )

    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise ModelCacheError(
            f"Model cache manifest '{manifest_path}' is corrupted: {exc}"
        ) from exc

    if manifest.get("schema_version") != CACHE_SCHEMA_VERSION:
        raise ModelCacheError(
            f"Incompatible model cache schema version {manifest.get('schema_version')!r} "
            f"(expected {CACHE_SCHEMA_VERSION}) at '{manifest_path}'"
        )
    if manifest.get("model_id") != model_id:
        raise ModelCacheError(
            f"Incompatible cached model_id {manifest.get('model_id')!r} "
            f"(expected {model_id!r}) at '{manifest_path}'"
        )

    recorded_files = manifest.get("files")
    if not isinstance(recorded_files, dict):
        raise ModelCacheError(f"Corrupted file table in '{manifest_path}'")

    for filename in required_files:
        file_path = model_dir / filename
        entry = recorded_files.get(filename)
        if not file_path.is_file() or not isinstance(entry, dict):
            raise ModelCacheError(
                f"Cached model file '{filename}' is missing from '{model_dir}'"
            )
        expected_size = entry.get("size_bytes")
        actual_size = file_path.stat().st_size
        if not isinstance(expected_size, int) or actual_size != expected_size:
            raise ModelCacheError(
                f"Cached model file '{file_path}' failed size verification "
                f"(expected {expected_size} bytes, found {actual_size} bytes)"
            )
        _validate_downloaded_file(filename, file_path)
        if verify_checksums:
            expected_sha = entry.get("sha256")
            actual_sha = compute_sha256(file_path)
            if not isinstance(expected_sha, str) or actual_sha != expected_sha:
                raise ModelCacheError(
                    f"Cached model file '{file_path}' failed SHA-256 verification "
                    f"(expected {expected_sha}, got {actual_sha})"
                )

    weights_entry = recorded_files["model.safetensors"]
    return CachedModelFiles(
        model_id=model_id,
        revision=str(manifest.get("revision", spec["revision"])),
        cache_dir=model_dir,
        config_path=model_dir / "config.json",
        weights_path=model_dir / "model.safetensors",
        manifest_path=manifest_path,
        cache_hit=True,
        weights_sha256=str(weights_entry["sha256"]),
        weights_size_bytes=int(weights_entry["size_bytes"]),
    )


DownloaderFn = Callable[[str, Path], tuple[str, int, str | None]]


def ensure_pretrained_model(
    model_id: str = DEFAULT_MODEL_ID,
    cache_dir: str | Path | None = None,
    downloader: DownloaderFn | None = None,
) -> CachedModelFiles:
    """Return verified local paths for `model_id`, downloading once on first use.

    - Cache hit: verifies manifest, file sizes, format headers, and SHA-256 digests
      without touching the network.
    - Cache miss: acquires a cross-process lock, re-checks the cache, downloads each
      file into a temporary file, verifies its format, atomically replaces the target,
      and commits `cache_manifest.json` atomically.
    - Corrupted cache: raises `ModelCacheError` clearly rather than silently failing.
    """
    spec = PRETRAINED_MODELS.get(model_id)
    if spec is None:
        raise ModelCacheError(
            f"Unsupported pretrained model '{model_id}'. Supported: {sorted(PRETRAINED_MODELS)}"
        )

    model_dir = model_cache_subdir(model_id, cache_dir)

    # Fast path: verify existing cache without taking the download lock.
    verified = _verify_cached_manifest(model_dir, model_id, spec, verify_checksums=True)
    if verified is not None:
        return verified

    lock_path = model_dir.with_suffix(".lock")
    fetch = downloader or _download_http_file

    with _cross_process_lock(lock_path):
        # Double-checked locking: another process may have finished while we waited.
        verified = _verify_cached_manifest(model_dir, model_id, spec, verify_checksums=True)
        if verified is not None:
            return verified

        model_dir.mkdir(parents=True, exist_ok=True)
        file_records: dict[str, dict[str, Any]] = {}
        etags: dict[str, str] = {}
        base_url: str = spec["base_url"]

        for filename in spec["files"]:
            url = f"{base_url}/{filename}"
            final_path = model_dir / filename
            tmp_path = model_dir / f"{filename}.tmp.{os.getpid()}.{uuid.uuid4().hex}"
            try:
                sha256, size_bytes, etag = fetch(url, tmp_path)
                _validate_downloaded_file(filename, tmp_path)
                os.replace(tmp_path, final_path)
                file_records[filename] = {
                    "size_bytes": size_bytes,
                    "sha256": sha256,
                    "source_url": url,
                }
                if etag:
                    etags[filename] = etag
            finally:
                if tmp_path.exists():
                    with contextlib.suppress(OSError):
                        tmp_path.unlink()

        manifest_payload = {
            "schema_version": CACHE_SCHEMA_VERSION,
            "model_id": model_id,
            "revision": spec["revision"],
            "architecture": spec["architecture"],
            "etags": etags,
            "downloaded_at_utc": datetime.now(timezone.utc).isoformat(),
            "files": file_records,
        }
        manifest_path = model_dir / MANIFEST_FILENAME
        _atomic_write_json(manifest_path, manifest_payload)

        weights_info = file_records["model.safetensors"]
        return CachedModelFiles(
            model_id=model_id,
            revision=str(spec["revision"]),
            cache_dir=model_dir,
            config_path=model_dir / "config.json",
            weights_path=model_dir / "model.safetensors",
            manifest_path=manifest_path,
            cache_hit=False,
            weights_sha256=str(weights_info["sha256"]),
            weights_size_bytes=int(weights_info["size_bytes"]),
        )


def validate_checkpoint_path(model_path: str) -> Path:
    """Validate a user-supplied fine-tuned PyTorch checkpoint (`.pt` / `.ckpt`)."""
    raw = model_path.strip()
    if not raw:
        raise ModelCacheError("Checkpoint path is empty")
    path = Path(raw).expanduser().resolve()
    if not path.is_file():
        raise ModelCacheError(f"Custom model checkpoint not found: '{path}'")
    size = path.stat().st_size
    if size < 64:
        raise ModelCacheError(
            f"Custom model checkpoint '{path}' is corrupted or truncated ({size} bytes)"
        )
    return path


def inspect_cache(
    model_id: str = DEFAULT_MODEL_ID,
    cache_dir: str | Path | None = None,
    verify_checksums: bool = False,
) -> dict[str, Any]:
    """Read-only status summary of the persistent model cache for healthchecks and UI."""
    spec = PRETRAINED_MODELS.get(model_id)
    model_dir = model_cache_subdir(model_id, cache_dir)
    if spec is None:
        return {
            "model_id": model_id,
            "cache_dir": str(model_dir),
            "status": "unsupported",
            "cached": False,
            "error": f"Unknown model_id '{model_id}'",
        }
    try:
        verified = _verify_cached_manifest(
            model_dir, model_id, spec, verify_checksums=verify_checksums
        )
    except ModelCacheError as exc:
        return {
            "model_id": model_id,
            "cache_dir": str(model_dir),
            "status": "corrupted",
            "cached": False,
            "error": str(exc),
        }

    if verified is None:
        return {
            "model_id": model_id,
            "cache_dir": str(model_dir),
            "status": "not_downloaded",
            "cached": False,
            "error": None,
        }

    return {
        "model_id": verified.model_id,
        "revision": verified.revision,
        "cache_dir": str(verified.cache_dir),
        "status": "cached",
        "cached": True,
        "weights_size_mb": round(verified.weights_size_bytes / (1024 * 1024), 2),
        "weights_sha256_prefix": verified.weights_sha256[:16],
        "error": None,
    }
