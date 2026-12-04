//! Connectors for Modules 9, 10 and 11. They work on the files the plugin
//! already writes, so nothing here touches the disk or needs the model.

use serde::Serialize;
use serde_json::Value;

use crate::analysis::calculate_tree_density;
use crate::error::{PluginError, Result};
use crate::geometry::{count_trees_in_area, parse_polygons, polygon_area_m2};
use crate::model::{DensityUnit, GeoCoordinate};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlotSummary {
    pub plot_id: String,
    pub tree_count: usize,
    pub plot_area_m2: f64,
    pub tree_density: f64,
    pub tree_density_unit: DensityUnit,
}

/// Tree count change of one plot between two runs. A plot present in only
/// one run keeps `None` on the missing side, so added or removed plots show.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlotChange {
    pub plot_id: String,
    pub trees_before: Option<usize>,
    pub trees_after: Option<usize>,
    pub tree_count_change: Option<i64>,
}

fn point_of(feature: &Value) -> Result<GeoCoordinate> {
    let geometry = feature.get("geometry").unwrap_or(&Value::Null);
    let kind = geometry.get("type").and_then(Value::as_str);
    if kind != Some("Point") {
        return Err(PluginError::InvalidGeometry(format!(
            "Expected a Point geometry, got '{}'",
            kind.unwrap_or("none")
        )));
    }
    let coordinates = geometry.get("coordinates").and_then(Value::as_array);
    match coordinates.map(|c| {
        (
            c.first().and_then(Value::as_f64),
            c.get(1).and_then(Value::as_f64),
        )
    }) {
        Some((Some(longitude), Some(latitude))) => Ok(GeoCoordinate {
            latitude,
            longitude,
        }),
        _ => Err(PluginError::InvalidGeometry(
            "Point geometry needs a longitude and a latitude".into(),
        )),
    }
}

/// Read the `tree_points` artifact (a GeoJSON FeatureCollection).
pub fn tree_points_of(collection: &Value) -> Result<Vec<GeoCoordinate>> {
    collection
        .get("features")
        .and_then(Value::as_array)
        .map_or(Ok(Vec::new()), |features| {
            features.iter().map(point_of).collect()
        })
}

fn summarize_plot(
    tree_points: &[GeoCoordinate],
    boundary: &Value,
    unit: DensityUnit,
) -> Result<PlotSummary> {
    let count = count_trees_in_area(tree_points, boundary)?;
    let area_m2 = polygon_area_m2(&parse_polygons(boundary)?);
    let density = calculate_tree_density(count.tree_count, area_m2, unit)?;
    Ok(PlotSummary {
        plot_id: count.plot_id,
        tree_count: count.tree_count,
        plot_area_m2: area_m2,
        tree_density: density.value,
        tree_density_unit: density.unit,
    })
}

/// Count, area and density for every plot (Module 9).
pub fn plot_summaries(
    tree_points: &[GeoCoordinate],
    plot_boundaries: &[Value],
    unit: DensityUnit,
) -> Result<Vec<PlotSummary>> {
    plot_boundaries
        .iter()
        .map(|boundary| summarize_plot(tree_points, boundary, unit))
        .collect()
}

/// Per-plot tree count change (Module 10), joined on `plot_id`, in the order
/// plots first appear.
pub fn compare_plot_summaries(before: &[PlotSummary], after: &[PlotSummary]) -> Vec<PlotChange> {
    let count_in = |summaries: &[PlotSummary], plot_id: &str| {
        summaries
            .iter()
            .find(|s| s.plot_id == plot_id)
            .map(|s| s.tree_count)
    };
    let plot_ids =
        before
            .iter()
            .chain(after)
            .map(|s| s.plot_id.as_str())
            .fold(Vec::new(), |mut ids, id| {
                if !ids.contains(&id) {
                    ids.push(id);
                }
                ids
            });
    plot_ids
        .into_iter()
        .map(|plot_id| {
            let (trees_before, trees_after) = (count_in(before, plot_id), count_in(after, plot_id));
            PlotChange {
                plot_id: plot_id.to_string(),
                trees_before,
                trees_after,
                tree_count_change: trees_before
                    .zip(trees_after)
                    .map(|(old, new)| new as i64 - old as i64),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn square(left: f64, plot_id: &str) -> Value {
        json!({
            "type": "Feature",
            "properties": {"plot_id": plot_id},
            "geometry": {"type": "Polygon", "coordinates": [[
                [left, 0.0], [left + 0.001, 0.0], [left + 0.001, 0.001], [left, 0.001], [left, 0.0]
            ]]}
        })
    }

    fn collection(positions: &[(f64, f64)]) -> Value {
        json!({
            "type": "FeatureCollection",
            "features": positions.iter().map(|(lon, lat)| json!({
                "type": "Feature",
                "geometry": {"type": "Point", "coordinates": [lon, lat]},
            })).collect::<Vec<_>>()
        })
    }

    fn summary(plot_id: &str, tree_count: usize) -> PlotSummary {
        PlotSummary {
            plot_id: plot_id.into(),
            tree_count,
            plot_area_m2: 1.0,
            tree_density: 0.0,
            tree_density_unit: DensityUnit::PerHa,
        }
    }

    #[test]
    fn reads_the_artifact_as_written_by_the_plugin() {
        let text = collection(&[(0.0005, 0.0005), (0.002, 0.002)]).to_string();
        let points = tree_points_of(&serde_json::from_str(&text).unwrap()).unwrap();
        assert_eq!(points.len(), 2);
        assert_eq!(
            points[0],
            GeoCoordinate {
                latitude: 0.0005,
                longitude: 0.0005
            }
        );
    }

    #[test]
    fn rejects_geometry_that_is_not_a_point() {
        let bad = json!({"features": [{"type": "Feature", "geometry": {"type": "LineString"}}]});
        assert!(matches!(
            tree_points_of(&bad),
            Err(PluginError::InvalidGeometry(_))
        ));
    }

    #[test]
    fn counts_each_plot_separately_with_density() {
        let points = tree_points_of(&collection(&[
            (0.0005, 0.0005),
            (0.0008, 0.0005),
            (0.02, 0.02),
        ]))
        .unwrap();
        let plots = [square(0.0, "BLOCK_A1"), square(0.01, "BLOCK_A2")];
        let summaries = plot_summaries(&points, &plots, DensityUnit::PerHa).unwrap();
        let counts: Vec<_> = summaries
            .iter()
            .map(|s| (s.plot_id.as_str(), s.tree_count))
            .collect();
        assert_eq!(counts, [("BLOCK_A1", 2), ("BLOCK_A2", 0)]);
        let first = &summaries[0];
        assert!((first.plot_area_m2 - 12_364.0).abs() < 50.0);
        assert!((first.tree_density - 2.0 / first.plot_area_m2 * 10_000.0).abs() < 1e-9);

        let per_m2 = plot_summaries(&points, &plots, DensityUnit::PerM2).unwrap();
        assert!((per_m2[0].tree_density - 2.0 / per_m2[0].plot_area_m2).abs() < 1e-12);
    }

    #[test]
    fn reports_change_per_plot_and_keeps_new_plots() {
        let changes = compare_plot_summaries(
            &[summary("A", 5), summary("B", 2)],
            &[summary("A", 3), summary("B", 2), summary("NEW", 1)],
        );
        let deltas: Vec<_> = changes
            .iter()
            .map(|c| (c.plot_id.as_str(), c.tree_count_change))
            .collect();
        assert_eq!(deltas, [("A", Some(-2)), ("B", Some(0)), ("NEW", None)]);
        assert_eq!(
            (changes[2].trees_before, changes[2].trees_after),
            (None, Some(1))
        );
    }
}
