"""Public compatibility API for the DeepLabV3+ Module 8 plugin."""
from .classify import (
    apply_confidence_threshold,
    apply_spectral_refinement,
    classify_landcover,
    default_model_config,
    extract_checkpoint_preprocessing,
    load_rgb,
    predict_tiled_probabilities,
)
from .geo import aoi_pixel_mask, rasterize_geometry_mask, read_wgs84_georef
from .models import DEFAULT_CLASSES, FilteredMask, LandCoverInput, PluginExecutionError
from .output import build_plugin_output
from .payload import build_input_from_payload
from .plots import analyze_plots, build_grid_plots, parse_plots
from .progress import report_progress
from .scale import resolve_gsd
from .statistics import compute_class_statistics
from .vector import generate_boundary_vector, trace_mask_polygons

__all__ = [
    "DEFAULT_CLASSES", "FilteredMask", "LandCoverInput", "PluginExecutionError",
    "analyze_plots", "apply_confidence_threshold", "aoi_pixel_mask",
    "build_input_from_payload", "build_plugin_output", "classify_landcover",
    "compute_class_statistics", "default_model_config", "generate_boundary_vector",
    "load_rgb", "parse_plots", "rasterize_geometry_mask", "read_wgs84_georef",
    "report_progress", "resolve_gsd", "trace_mask_polygons",
]
