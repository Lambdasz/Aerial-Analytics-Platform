"""Connectors for Modules 9, 10 and 11.

Module 9 aggregates tree points per plot, Module 10 compares those summaries
between two observation dates, and Module 11 charts the same numbers. All three
read files the plugin already writes, so nothing here touches the disk and
nothing here needs an installed detector.
"""

import json
from collections.abc import Mapping, Sequence
from functools import partial, singledispatch
from typing import Any

from .area import count_trees_in_area, polygon_area_m2
from .density import calculate_tree_density
from .errors import PluginExecutionError
from .models import DensityUnit, GeoCoordinate

PlotSummary = dict[str, Any]


@singledispatch
def _as_feature_collection(raw: Any) -> Mapping[str, Any]:
    raise PluginExecutionError(f"Expected GeoJSON mapping or string, got '{type(raw).__name__}'")


@_as_feature_collection.register
def _(raw: str) -> Mapping[str, Any]:
    return json.loads(raw)


@_as_feature_collection.register
def _(raw: Mapping) -> Mapping[str, Any]:
    return raw


def _feature_to_coordinate(feature: Mapping[str, Any]) -> GeoCoordinate:
    geometry = feature.get("geometry") or {}
    coordinates = geometry.get("coordinates")
    if geometry.get("type") != "Point" or not isinstance(coordinates, list):
        raise PluginExecutionError(f"Expected a Point geometry, got '{geometry.get('type')}'")
    if len(coordinates) < 2:
        raise PluginExecutionError("Point geometry needs a longitude and a latitude")
    return GeoCoordinate(latitude=coordinates[1], longitude=coordinates[0])


def tree_points_of(tree_points: Mapping[str, Any] | str) -> tuple[GeoCoordinate, ...]:
    """Read the ``tree_points`` artifact (GeoJSON string or mapping) into coordinates."""
    collection = _as_feature_collection(tree_points)
    return tuple(map(_feature_to_coordinate, collection.get("features") or ()))


def _summarize_plot(
    tree_points: Sequence[GeoCoordinate],
    boundary: Mapping[str, Any],
    *,
    unit: DensityUnit,
) -> PlotSummary:
    count = count_trees_in_area(tree_points, boundary)
    area_m2 = polygon_area_m2(boundary)
    density = calculate_tree_density(count.tree_count, area_m2, unit)
    return {
        "plot_id": count.plot_id,
        "tree_count": count.tree_count,
        "plot_area_m2": area_m2,
        "tree_density": density.density_value,
        "tree_density_unit": density.unit,
    }


def plot_summaries(
    tree_points: Sequence[GeoCoordinate],
    plot_boundaries: Sequence[Mapping[str, Any]],
    unit: DensityUnit = "per_ha",
) -> tuple[PlotSummary, ...]:
    """Count, area and density for every plot, one summary per plot."""
    return tuple(map(partial(_summarize_plot, tree_points, unit=unit), plot_boundaries))


def compare_plot_summaries(
    before: Sequence[PlotSummary], after: Sequence[PlotSummary]
) -> tuple[PlotSummary, ...]:
    """Per-plot tree count change for Module 10, joined on ``plot_id``.

    A plot present in only one run keeps ``None`` on the missing side so added
    or removed plots stay visible.
    """
    old = {summary["plot_id"]: summary for summary in before}
    new = {summary["plot_id"]: summary for summary in after}

    def compare_one(plot_id: str) -> PlotSummary:
        old_count = old[plot_id]["tree_count"] if plot_id in old else None
        new_count = new[plot_id]["tree_count"] if plot_id in new else None
        change = new_count - old_count if old_count is not None and new_count is not None else None
        return {
            "plot_id": plot_id,
            "trees_before": old_count,
            "trees_after": new_count,
            "tree_count_change": change,
        }

    return tuple(map(compare_one, dict.fromkeys((*old, *new))))
