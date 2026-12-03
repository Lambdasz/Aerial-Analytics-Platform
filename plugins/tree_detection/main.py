#!/usr/bin/env python3
"""
Entrypoint for the Tree Detection & Counting plugin (Module 7).

Implements the platform YAML CLI contract:
  python main.py --healthcheck
  python main.py --input <execution_payload.yaml> --output <execution_result.yaml>

This file is the impure shell (files, clock, exit codes). Analysis logic lives in ``treedet``.
"""

import argparse
import importlib
import importlib.util
import json
import os
import sys
import time
from datetime import datetime, timezone
from typing import Any, Dict, List, Tuple

import yaml

PLUGIN_DIR = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, PLUGIN_DIR)


def load_manifest_metadata() -> Tuple[str, str]:
    """Read plugin ID and version from the adjacent plugin.yaml."""
    plugin_id, version = "tree-detection-counting", "0.0.0"
    try:
        with open(os.path.join(PLUGIN_DIR, "plugin.yaml"), "r", encoding="utf-8") as f:
            meta = (yaml.safe_load(f) or {}).get("metadata", {})
            plugin_id = meta.get("id", plugin_id)
            version = meta.get("version", version)
    except (OSError, yaml.YAMLError):
        pass
    return plugin_id, version


def check_dependencies() -> Tuple[bool, Dict[str, str]]:
    """Verify that required third-party modules can be imported."""
    required_modules: List[str] = ["pydantic", "yaml", "numpy", "cv2"]
    statuses: Dict[str, str] = {}
    for module_name in required_modules:
        try:
            importlib.import_module(module_name)
            statuses[module_name] = "available"
        except ImportError as err:
            statuses[module_name] = f"missing: {err}"
    return all(status == "available" for status in statuses.values()), statuses


def check_optional_dependencies() -> Dict[str, str]:
    """Check DeepForest ML modules without importing them (keeps healthcheck under M2's 10s limit)."""
    return {
        name: "available" if importlib.util.find_spec(name) is not None else "missing"
        for name in ("torch", "deepforest")
    }


def handle_healthcheck() -> None:
    plugin_id, version = load_manifest_metadata()
    deps_ok, deps_status = check_dependencies()
    health_info: Dict[str, Any] = {
        "status": "healthy" if deps_ok else "unhealthy",
        "plugin_id": plugin_id,
        "version": version,
        "python_version": sys.version.split()[0],
        "dependencies": deps_status,
        "optional_dependencies": check_optional_dependencies(),
    }
    if not deps_ok:
        health_info["error"] = (
            "One or more required dependencies failed to import. "
            "Run pip install -r requirements.txt"
        )
        print(yaml.safe_dump(health_info, sort_keys=False), file=sys.stderr)
        sys.exit(1)
    print(yaml.safe_dump(health_info, sort_keys=False))
    sys.exit(0)


def resolve_output_dir(raw_output_dir: str, output_path: str) -> str:
    """Use the payload's output_dir, or the result file's folder for placeholder paths."""
    fallback_dir = os.path.dirname(os.path.abspath(output_path))
    if not raw_output_dir or raw_output_dir.startswith("/absolute/"):
        return fallback_dir
    try:
        os.makedirs(raw_output_dir, exist_ok=True)
        return raw_output_dir
    except OSError:
        return fallback_dir


def write_yaml(path: str, data: Any) -> None:
    os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        if path.lower().endswith(".json"):
            json.dump(data, f, indent=2)
        else:
            yaml.safe_dump(data, f, sort_keys=False)


def failure_result(execution_id: str, duration_ms: int, error: str) -> Dict[str, Any]:
    return {
        "execution_id": execution_id,
        "status": "failure",
        "execution_time_ms": duration_ms,
        "metrics": {},
        "artifacts": {},
        "error": error,
    }


def emit_progress(job_id: str, percent: int, stage: str) -> None:
    """Emit a Module 2 progress line (JSON required by Rust parse_progress_line)."""
    print(
        "PROGRESS: " + json.dumps({"job_id": job_id, "percent": percent, "stage": stage}),
        flush=True,
    )


def run_analysis(input_path: str, output_path: str) -> None:
    start_time = time.perf_counter()
    execution_id = "unknown"

    try:
        # Imported here so a missing dependency becomes a "failure" result, not a crash.
        from treedet.detection import detect_trees
        from treedet.location import image_bounds
        from treedet.output import to_execution_result
        from treedet.overlay import load_config, render_detection_overlay
        from treedet.pipeline import analyze, aoi_geometry_of, model_config_of, parse_payload

        with open(input_path, "r", encoding="utf-8") as f:
            payload = yaml.safe_load(f)
        if not isinstance(payload, dict):
            raise ValueError("Execution payload must be a YAML mapping")
        execution_id = str(payload.get("execution_id", "unknown"))
        emit_progress(execution_id, 10, "loading_payload")

        request = parse_payload(payload)
        emit_progress(execution_id, 25, "detecting_trees")
        detection = detect_trees(
            request.detection_input,
            model_config_of(request.parameters, gsd_m=request.georef.gsd_m),
        )
        emit_progress(execution_id, 70, "analyzing_detections")
        _, version = load_manifest_metadata()
        output = analyze(request, detection, datetime.now(timezone.utc), version)

        output_dir = os.path.abspath(
            resolve_output_dir(str(payload.get("output_dir", "")), output_path)
        )
        artifact_paths = {
            "detection_overlay": os.path.join(output_dir, f"{execution_id}_detection_overlay.png"),
            "tree_points": os.path.join(output_dir, f"{execution_id}_tree_points.geojson"),
            "plugin_output": os.path.join(output_dir, f"{execution_id}_plugin_output.json"),
        }

        emit_progress(execution_id, 85, "rendering_overlay")
        overlay_style = load_config().get("overlay", {})
        render_detection_overlay(
            request.detection_input.image_path,
            output.detections,
            request.georef,
            artifact_paths["detection_overlay"],
            model_name=detection.model_name,
            aoi_geometry=aoi_geometry_of(request.aoi),
            overlay_style=overlay_style,
        )
        with open(artifact_paths["tree_points"], "w", encoding="utf-8") as f:
            f.write(output.geojson)
        write_yaml(artifact_paths["plugin_output"], output.model_dump(mode="json"))

        duration_ms = int((time.perf_counter() - start_time) * 1000)
        artifact_bounds = {"detection_overlay": image_bounds(request.georef)}
        write_yaml(
            output_path,
            to_execution_result(
                output, execution_id, duration_ms, artifact_paths, artifact_bounds
            ),
        )
        emit_progress(execution_id, 100, "complete")
        sys.exit(0)

    except Exception as exc:  # a failing plugin must never crash unhandled
        duration_ms = int((time.perf_counter() - start_time) * 1000)
        write_yaml(
            output_path,
            failure_result(execution_id, duration_ms, f"{type(exc).__name__}: {exc}"),
        )
        print(f"Analysis failed: {exc}", file=sys.stderr)
        sys.exit(1)


def main() -> None:
    parser = argparse.ArgumentParser(description="Tree Detection & Counting plugin (Module 7)")
    parser.add_argument("--healthcheck", action="store_true", help="Check environment and exit")
    parser.add_argument("--input", type=str, help="Path to execution_payload.yaml")
    parser.add_argument("--output", type=str, help="Path to write execution_result.yaml")
    args = parser.parse_args()

    if args.healthcheck:
        handle_healthcheck()
    elif args.input and args.output:
        run_analysis(args.input, args.output)
    else:
        parser.print_help()
        sys.exit(1)


if __name__ == "__main__":
    main()
