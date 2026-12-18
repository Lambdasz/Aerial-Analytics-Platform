//! # Existing plugin results per plot (Module 9)
//!
//! Reuses a run already stored in `plugin_image_result` (written by
//! `publish_plugin_run`) instead of running the plugin again for every plot.
//!
//! Only a run with a binary [`VEGETATION_MASK_KEY`] raster can be measured per
//! plot: the mask is clipped to each plot boundary and coverage is counted
//! from its pixels. Every other metric of such a run (mean green, grid cells,
//! classification, `fill_color`, ...) describes the whole photo or orthomosaic, so it is
//! never copied onto a plot, and runs without that mask are not offered at
//! all: copying whole-image values would give every plot the same number,
//! which is the ISU-9.4 problem. Other masks (landcover classes, condition
//! tints) have no foreground that means "vegetation", so they are not used.
//!
//! The mask lies on the north-up box the plugin mapped its pixels onto (the
//! artifact's `bounds`, otherwise the source footprint from Module 1 or the
//! orthomosaic bounds). A flight photo turned by its camera heading is that
//! box turned about the photo centre, so plots are moved into the box first
//! with [`PhotoFrame::to_frame`], as the flight-session source does
//! (`plotInPhotoFrame` in `plotAnalytics.ts`).
//!
//! # Functional Core / Imperative Shell
//!
//! Overlap tests, mask sampling and metric building are pure. Database reads
//! and writes and PNG decoding are the shell at the bottom; the mask is
//! decoded once per run and without holding the database lock.
//!
//! # Storage
//!
//! Stored runs (`plugin_image_result`), orthomosaics (`ortho_image`) and plots
//! are read with Diesel through [`with_orm`] (tables in
//! [`super::orm_schema`], rows in [`super::orm_struct`]). Flight photos and
//! their sessions belong to Module 1 and are read through its
//! [`SessionStore`].
//!
//! Follows NFR-9.1.6–9.1.7 (`src/modules/module-09/REQUIREMENTS.md`):
//! branching uses `match` and combinators, collections are built with
//! iterators, and nothing is mutated.

use std::path::Path;
use std::sync::Mutex;

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;
use image::{GrayAlphaImage, LumaA};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::models::photo_frame::PhotoFrame;
use crate::models::Image;
use crate::modules::module_01::error::SessionError;
use crate::modules::module_01::footprint::footprint_for;
use crate::modules::module_01::orm::SessionStore;
use crate::modules::module_09::db_io::with_orm;
use crate::modules::module_09::indicators::{normalise_indicators, save_indicators};
use crate::modules::module_09::orm_schema::{ortho_image, plugin_image_result};
use crate::modules::module_09::orm_struct::{OrthoSourceRow, PluginResultRow};
use crate::modules::module_09::ortho_analysis::PlotAnalysisOutcome;
use crate::modules::module_09::plots::{load_plot, PlotError, PlotRecord};
use crate::plugin_manager::error::CommandError;
use crate::plugin_manager::result_store::ImagePluginResult;

/// Artifact key of the binary vegetation mask written by the vegetation
/// detection and vegetation coverage plugins.
pub const VEGETATION_MASK_KEY: &str = "vegetation_mask";

/// Suffix the dialog reads to tell skipped plots from failures
/// (`SKIPPED_SUFFIX` in `plotAnalytics.ts`).
const SKIPPED_SUFFIX: &str = "(skipped)";

/// Run settings that hold for every plot of the run, so they are kept.
const PASSTHROUGH_KEYS: [&str; 5] = [
    "method",
    "method_used",
    "threshold_used",
    "mask_source",
    "gsd_m",
];

/// Other names plugins give the coverage percentage. Written as well when the
/// run had them, so a plot keeps the indicator names of that plugin.
const COVERAGE_ALIASES: [&str; 2] = ["vegetation_coverage_pct", "vegetation_pct"];

// ============================================================================
// DTOs
// ============================================================================

/// What a stored result was measured on.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    /// A flight-session photo (Module 1 `image`).
    Image,
    /// A Map Explorer orthomosaic (Module 3 `ortho_image`).
    Orthomosaic,
}

/// One scalar metric of the stored run, shown in the Existing Results picker.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MetricSummaryItem {
    /// Metric name.
    pub key: String,
    /// Metric value, if numeric.
    pub value: Option<f64>,
    /// Text value, for non-numeric indicators.
    pub text_value: Option<String>,
    /// Unit, if known.
    pub unit: Option<String>,
}

/// A stored run with a vegetation mask that overlaps at least one selected plot.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MatchingPluginResult {
    /// Result id.
    pub id: String,
    /// Id of the plugin that produced the value.
    pub plugin_id: String,
    /// Id of the analysed image.
    pub image_id: String,
    /// Name of the source (plugin or file).
    pub source_name: String,
    /// Kind of source.
    pub source_kind: SourceKind,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
    /// Id of the plugin run that produced the value.
    pub execution_id: Option<String>,
    /// Whole-run metrics, for display only (never stored per plot).
    pub metrics_summary: Vec<MetricSummaryItem>,
    /// Plots the result overlaps.
    pub matching_plot_ids: Vec<String>,
}

/// The vegetation mask artifact of a stored run.
#[derive(Debug, Clone, PartialEq)]
pub struct MaskArtifact {
    /// Path of the file.
    pub file_path: String,
    /// The north-up box the plugin mapped the mask onto, when it reported one.
    pub bounds: Option<[f64; 4]>,
}

/// Where a stored mask lies on the map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaskPlacement {
    /// Unrotated north-up box the mask's pixels map onto.
    pub bounds: [f64; 4],
    /// Turn of a flight photo; `None` for orthomosaics and unturned photos.
    pub frame: Option<PhotoFrame>,
}

/// Mask pixels whose centres fall inside a plot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaskSampleCounts {
    /// Number of pixels sampled.
    pub sampled_pixels: usize,
    /// Number of sampled pixels inside the mask.
    pub foreground_pixels: usize,
}

/// The photo or orthomosaic a stored run belongs to.
#[derive(Debug, Clone)]
struct ResultSource {
    name: String,
    kind: SourceKind,
    project_id: Option<String>,
    footprint: Option<[f64; 4]>,
    frame: Option<PhotoFrame>,
}

/// Everything read from the database before the mask is decoded.
struct AnalysisInputs {
    result: ImagePluginResult,
    mask_path: String,
    placement: MaskPlacement,
    plots: Vec<Result<PlotRecord, String>>,
}

// ============================================================================
// 1. FUNCTIONAL CORE (Pure Functions, Zero I/O)
// ============================================================================

fn round4(value: f64) -> f64 {
    (value * 10_000.0).round() / 10_000.0
}

/// The run's vegetation mask, when it has one with a file path. Pure.
pub fn vegetation_mask_artifact(artifacts: &Value) -> Option<MaskArtifact> {
    let entry = artifacts.get(VEGETATION_MASK_KEY)?;
    let file_path = entry
        .get("file_path")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|path| !path.is_empty())?;
    Some(MaskArtifact {
        file_path: file_path.to_string(),
        bounds: entry.get("bounds").and_then(aap_geo::parse_bounds_value),
    })
}

/// Where `mask` lies: its own bounds, otherwise the source footprint, turned by
/// the photo's frame when there is one. `None` without any bounds. Pure.
pub fn mask_placement(
    mask: &MaskArtifact,
    footprint: Option<[f64; 4]>,
    frame: Option<PhotoFrame>,
) -> Option<MaskPlacement> {
    mask.bounds.or(footprint).map(|bounds| MaskPlacement {
        bounds,
        frame: frame.filter(PhotoFrame::is_turned),
    })
}

/// Map polygons moved into the mask's unrotated box. Pure.
pub fn polygons_in_placement(
    polygons: &[aap_geo::Polygon],
    placement: &MaskPlacement,
) -> Vec<aap_geo::Polygon> {
    match placement.frame {
        Some(frame) => polygons
            .iter()
            .map(|polygon| {
                polygon
                    .iter()
                    .map(|ring| {
                        ring.iter()
                            .map(|&(lon, lat)| {
                                let [x, y] = frame.to_frame([lon, lat]);
                                (x, y)
                            })
                            .collect()
                    })
                    .collect()
            })
            .collect(),
        None => polygons.to_vec(),
    }
}

/// The plot boundary in the mask's unrotated box. Pure.
fn plot_polygons(plot: &PlotRecord, placement: &MaskPlacement) -> Vec<aap_geo::Polygon> {
    polygons_in_placement(
        &aap_geo::geometry_polygons(&plot.geometry).unwrap_or_default(),
        placement,
    )
}

fn bounds_of_polygons(polygons: &[aap_geo::Polygon]) -> Option<[f64; 4]> {
    aap_geo::bounds_of_positions(
        polygons
            .iter()
            .flat_map(|polygon| polygon.iter().flat_map(|ring| ring.iter().copied())),
    )
}

fn boxes_overlap(a: [f64; 4], b: [f64; 4]) -> bool {
    a[2] >= b[0] && a[0] <= b[2] && a[3] >= b[1] && a[1] <= b[3]
}

fn point_in_box((lon, lat): aap_geo::Position, bounds: [f64; 4]) -> bool {
    lon >= bounds[0] && lon <= bounds[2] && lat >= bounds[1] && lat <= bounds[3]
}

fn box_corners([min_x, min_y, max_x, max_y]: [f64; 4]) -> [aap_geo::Position; 4] {
    [
        (min_x, min_y),
        (max_x, min_y),
        (max_x, max_y),
        (min_x, max_y),
    ]
}

fn cross_2d(o: aap_geo::Position, a: aap_geo::Position, b: aap_geo::Position) -> f64 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

fn on_segment(p: aap_geo::Position, q: aap_geo::Position, r: aap_geo::Position) -> bool {
    q.0 <= p.0.max(r.0) && q.0 >= p.0.min(r.0) && q.1 <= p.1.max(r.1) && q.1 >= p.1.min(r.1)
}

/// Whether segments `p1-p2` and `q1-q2` touch or cross. Pure.
fn segments_intersect(
    p1: aap_geo::Position,
    p2: aap_geo::Position,
    q1: aap_geo::Position,
    q2: aap_geo::Position,
) -> bool {
    let d1 = cross_2d(p1, p2, q1);
    let d2 = cross_2d(p1, p2, q2);
    let d3 = cross_2d(q1, q2, p1);
    let d4 = cross_2d(q1, q2, p2);
    let straddles = ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0));
    straddles
        || (d1 == 0.0 && on_segment(p1, q1, p2))
        || (d2 == 0.0 && on_segment(p1, q2, p2))
        || (d3 == 0.0 && on_segment(q1, p1, q2))
        || (d4 == 0.0 && on_segment(q1, p2, q2))
}

fn polygon_edges_cross_box(polygons: &[aap_geo::Polygon], bounds: [f64; 4]) -> bool {
    let corners = box_corners(bounds);
    let box_edges: Vec<(aap_geo::Position, aap_geo::Position)> = corners
        .iter()
        .zip(corners.iter().cycle().skip(1))
        .map(|(&a, &b)| (a, b))
        .collect();
    polygons.iter().any(|polygon| {
        polygon.iter().any(|ring| {
            ring.windows(2).any(|edge| {
                box_edges
                    .iter()
                    .any(|&(a, b)| segments_intersect(edge[0], edge[1], a, b))
            })
        })
    })
}

/// Whether `polygons` overlap the `bounds` box: a vertex inside the box, a
/// box corner inside a polygon, or crossing edges. Pure.
pub fn polygons_overlap_bounds(polygons: &[aap_geo::Polygon], bounds: [f64; 4]) -> bool {
    match (aap_geo::bounds_valid(bounds), bounds_of_polygons(polygons)) {
        (true, Some(outer)) if boxes_overlap(outer, bounds) => {
            polygons
                .iter()
                .flat_map(|polygon| polygon.iter().flat_map(|ring| ring.iter()))
                .any(|&position| point_in_box(position, bounds))
                || box_corners(bounds)
                    .iter()
                    .any(|&corner| aap_geo::point_in_polygons(corner, polygons))
                || polygon_edges_cross_box(polygons, bounds)
        }
        _ => false,
    }
}

/// Whether `plot` overlaps the mask at `placement`. Pure.
pub fn plot_overlaps_placement(plot: &PlotRecord, placement: &MaskPlacement) -> bool {
    polygons_overlap_bounds(&plot_polygons(plot, placement), placement.bounds)
}

/// Counts the pixels of a `width` × `height` raster on `bounds` whose centres
/// fall inside `polygons` (already in the raster's frame), and how many of
/// them `is_foreground`. Only the polygons' bounding window is visited. Pure.
pub fn sample_mask_in_polygons<F>(
    width: usize,
    height: usize,
    bounds: [f64; 4],
    polygons: &[aap_geo::Polygon],
    is_foreground: F,
) -> MaskSampleCounts
where
    F: Fn(usize, usize) -> bool,
{
    let empty = MaskSampleCounts {
        sampled_pixels: 0,
        foreground_pixels: 0,
    };
    match (
        width > 0 && height > 0 && aap_geo::bounds_valid(bounds),
        bounds_of_polygons(polygons),
    ) {
        (true, Some(outer)) if boxes_overlap(outer, bounds) => {
            let [min_lon, min_lat, max_lon, max_lat] = bounds;
            let column = |lon: f64| -> usize {
                let raw = ((lon - min_lon) / (max_lon - min_lon) * width as f64).floor();
                raw.clamp(0.0, (width - 1) as f64) as usize
            };
            let row = |lat: f64| -> usize {
                let raw = ((max_lat - lat) / (max_lat - min_lat) * height as f64).floor();
                raw.clamp(0.0, (height - 1) as f64) as usize
            };
            let (x0, x1) = (column(outer[0]), column(outer[2]));
            let (y0, y1) = (row(outer[3]), row(outer[1]));
            (y0..=y1)
                .flat_map(|py| (x0..=x1).map(move |px| (px, py)))
                .filter(|&(px, py)| {
                    aap_geo::point_in_polygons(
                        aap_geo::pixel_center(bounds, width, height, px, py),
                        polygons,
                    )
                })
                .fold(empty, |counts, (px, py)| MaskSampleCounts {
                    sampled_pixels: counts.sampled_pixels + 1,
                    foreground_pixels: counts.foreground_pixels
                        + usize::from(is_foreground(px, py)),
                })
        }
        _ => empty,
    }
}

/// Ground area of one pixel of a `width` × `height` raster on `bounds`, in m². Pure.
pub fn pixel_area_m2(bounds: [f64; 4], width: usize, height: usize) -> f64 {
    let (width_m, height_m) = aap_geo::ground_size_m(bounds);
    match width * height {
        0 => 0.0,
        pixels => width_m * height_m / pixels as f64,
    }
}

/// Per-plot metrics measured from the mask, plus the run settings that hold
/// for every plot. Whole-run statistics in `run_metrics` are left out. Pure.
pub fn plot_metrics_from_mask(
    run_metrics: &Value,
    counts: MaskSampleCounts,
    pixel_area_m2: f64,
) -> Value {
    let coverage = match counts.sampled_pixels {
        0 => 0.0,
        total => round4(counts.foreground_pixels as f64 / total as f64 * 100.0),
    };
    let had = |key: &str| run_metrics.get(key).is_some();
    let settings = PASSTHROUGH_KEYS.iter().filter_map(|key| {
        run_metrics
            .get(*key)
            .filter(|value| !value.is_null())
            .map(|value| (key.to_string(), value.clone()))
    });
    let measured = [
        ("total_pixels", json!(counts.sampled_pixels)),
        ("vegetation_pixels", json!(counts.foreground_pixels)),
        ("coverage_percentage", json!(coverage)),
        (
            "vegetation_area_sqm",
            json!(round4(counts.foreground_pixels as f64 * pixel_area_m2)),
        ),
        (
            "total_area_sqm",
            json!(round4(counts.sampled_pixels as f64 * pixel_area_m2)),
        ),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value));
    let aliases = COVERAGE_ALIASES
        .iter()
        .filter(|key| had(key))
        .map(|key| (key.to_string(), json!(coverage)))
        // The vegetation detection plugin names its vegetation pixel count `green_coverage`.
        .chain(had("green_coverage").then(|| {
            (
                "green_coverage".to_string(),
                json!(counts.foreground_pixels),
            )
        }));
    Value::Object(settings.chain(measured).chain(aliases).collect())
}

/// Scalar metrics of a run for display. Pure.
pub fn summarise_metrics(metrics: &Value) -> Vec<MetricSummaryItem> {
    normalise_indicators(metrics)
        .into_iter()
        .map(|item| {
            let (value, text_value) = match &item.value {
                Value::Number(number) => (number.as_f64(), None),
                Value::String(text) => (None, Some(text.clone())),
                Value::Bool(flag) => (Some(f64::from(u8::from(*flag))), Some(flag.to_string())),
                _ => (None, None),
            };
            MetricSummaryItem {
                key: item.key,
                value,
                text_value,
                unit: item.unit,
            }
        })
        .collect()
}

/// A source belongs to the requested project, or one of them is unknown. Pure.
fn same_project(expected: Option<&str>, actual: Option<&str>) -> bool {
    match (expected, actual) {
        (Some(expected), Some(actual)) => expected == actual,
        _ => true,
    }
}

/// The picker entry for `result`, when its mask overlaps any of `plots`. Pure.
fn matching_result(
    result: ImagePluginResult,
    mask: &MaskArtifact,
    source: ResultSource,
    plots: &[PlotRecord],
) -> Option<MatchingPluginResult> {
    let placement = mask_placement(mask, source.footprint, source.frame)?;
    let matching_plot_ids: Vec<String> = plots
        .iter()
        .filter(|plot| plot_overlaps_placement(plot, &placement))
        .map(|plot| plot.id.clone())
        .collect();
    (!matching_plot_ids.is_empty()).then(|| MatchingPluginResult {
        metrics_summary: summarise_metrics(&result.metrics),
        id: result.id,
        plugin_id: result.plugin_id,
        image_id: result.image_id,
        source_name: source.name,
        source_kind: source.kind,
        created_at: result.created_at,
        execution_id: result.execution_id,
        matching_plot_ids,
    })
}

fn is_foreground(pixel: &LumaA<u8>) -> bool {
    let [luma, alpha] = pixel.0;
    alpha > 0 && luma > 0
}

/// Per-plot metrics from the decoded mask, or a skip message when no mask
/// pixel centre falls inside the plot. Pure.
fn measure_plot(
    plot: &PlotRecord,
    mask: &GrayAlphaImage,
    placement: &MaskPlacement,
    run_metrics: &Value,
) -> Result<Value, String> {
    let (width, height) = (mask.width() as usize, mask.height() as usize);
    let counts = sample_mask_in_polygons(
        width,
        height,
        placement.bounds,
        &plot_polygons(plot, placement),
        |px, py| is_foreground(mask.get_pixel(px as u32, py as u32)),
    );
    match counts.sampled_pixels {
        0 => Err(format!(
            "{}: not covered by this result {SKIPPED_SUFFIX}",
            plot.name
        )),
        _ => Ok(plot_metrics_from_mask(
            run_metrics,
            counts,
            pixel_area_m2(placement.bounds, width, height),
        )),
    }
}

// ============================================================================
// 2. IMPERATIVE SHELL (SQLite through Diesel and SessionStore, mask file)
// ============================================================================

fn command_error(code: &str, message: impl Into<String>) -> CommandError {
    CommandError {
        code: code.to_string(),
        message: message.into(),
    }
}

fn db_error(error: PlotError) -> CommandError {
    command_error("DB_ERROR", error.to_string())
}

fn lock_error() -> CommandError {
    command_error(
        "STATE_ERROR",
        "Database lock poisoned while reading plugin results",
    )
}

/// Every stored run, newest first. Impure.
fn load_results(db: &mut SqliteConnection) -> Result<Vec<ImagePluginResult>, PlotError> {
    Ok(plugin_image_result::table
        .order(plugin_image_result::created_at.desc())
        .select(PluginResultRow::as_select())
        .load(db)?
        .into_iter()
        .map(PluginResultRow::into_result)
        .collect())
}

/// One stored run by id. Impure.
fn load_result(
    db: &mut SqliteConnection,
    id: &str,
) -> Result<Option<ImagePluginResult>, PlotError> {
    Ok(plugin_image_result::table
        .find(id)
        .select(PluginResultRow::as_select())
        .first(db)
        .optional()?
        .map(PluginResultRow::into_result))
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .map_or_else(|| path.to_string(), str::to_string)
}

/// The turn of a flight photo about its centre, when it has a position and a
/// heading. Pure.
pub(crate) fn photo_frame(image: &Image) -> Option<PhotoFrame> {
    image
        .location_lon
        .zip(image.location_lat)
        .zip(image.heading_deg)
        .map(|((center_lon, center_lat), rotation_deg)| PhotoFrame {
            center_lon,
            center_lat,
            rotation_deg,
        })
}

/// Project of a Module 1 session; `None` once the session is gone. Impure.
fn session_project_id(store: &SessionStore, session_id: Uuid) -> Result<Option<String>, PlotError> {
    match store.get_session(session_id) {
        Ok(session) => Ok(Some(session.project_id.to_string())),
        Err(SessionError::NotFound { .. }) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// The flight photo `image_id` names, with its Module 1 footprint and frame,
/// read through Module 1's [`SessionStore`]. Impure.
fn image_source(store: &SessionStore, image_id: &str) -> Result<Option<ResultSource>, PlotError> {
    match Uuid::parse_str(image_id).ok().map(|id| store.get_image(id)) {
        None | Some(Err(SessionError::ImageNotFound { .. })) => Ok(None),
        Some(Err(error)) => Err(error.into()),
        Some(Ok(image)) => session_project_id(store, image.session_id).map(|project_id| {
            Some(ResultSource {
                name: file_name(&image.file_path),
                kind: SourceKind::Image,
                project_id,
                footprint: footprint_for(&image),
                frame: photo_frame(&image),
            })
        }),
    }
}

/// The orthomosaic `image_id` names, with its stored bounds. Impure.
fn ortho_source(
    db: &mut SqliteConnection,
    image_id: &str,
) -> Result<Option<ResultSource>, PlotError> {
    Ok(ortho_image::table
        .find(image_id)
        .select(OrthoSourceRow::as_select())
        .first(db)
        .optional()?
        .map(|row| ResultSource {
            footprint: row.bounds(),
            name: row.filename,
            kind: SourceKind::Orthomosaic,
            project_id: row.project_id,
            frame: None,
        }))
}

/// The flight photo or, failing that, the orthomosaic a run belongs to. Impure.
fn result_source(
    conn: &Connection,
    store: &SessionStore,
    image_id: &str,
) -> Result<Option<ResultSource>, PlotError> {
    match image_source(store, image_id)? {
        Some(source) => Ok(Some(source)),
        None => with_orm(conn, |db| ortho_source(db, image_id)),
    }
}

/// Stored runs with a vegetation mask whose footprint overlaps at least one of
/// `plot_ids`, newest first. Runs of another project, and runs whose photo or
/// orthomosaic no longer exists, are left out. Impure (SQLite).
pub(crate) fn list_matching_results(
    conn: &Connection,
    store: &SessionStore,
    plot_ids: &[String],
    project_id: Option<&str>,
) -> Result<Vec<MatchingPluginResult>, PlotError> {
    let (plots, results) = with_orm(conn, |db| {
        let plots = plot_ids
            .iter()
            .map(|id| load_plot(db, id))
            .collect::<Result<Vec<_>, _>>()?;
        Ok((
            plots.into_iter().flatten().collect::<Vec<PlotRecord>>(),
            load_results(db)?,
        ))
    })?;
    let candidates = results
        .into_iter()
        .filter_map(|result| vegetation_mask_artifact(&result.artifacts).map(|mask| (result, mask)))
        .map(|(result, mask)| {
            result_source(conn, store, &result.image_id)
                .map(|source| source.map(|source| (result, mask, source)))
        })
        .collect::<Result<Vec<_>, PlotError>>()?;
    Ok(candidates
        .into_iter()
        .flatten()
        .filter(|(_, _, source)| same_project(project_id, source.project_id.as_deref()))
        .filter_map(|(result, mask, source)| matching_result(result, &mask, source, &plots))
        .collect())
}

fn load_analysis_inputs(
    conn: &Connection,
    store: &SessionStore,
    plot_ids: &[String],
    result_id: &str,
) -> Result<AnalysisInputs, CommandError> {
    let result = with_orm(conn, |db| load_result(db, result_id))
        .map_err(db_error)?
        .ok_or_else(|| {
            command_error(
                "RESULT_NOT_FOUND",
                format!("Plugin result '{result_id}' not found"),
            )
        })?;
    let mask = vegetation_mask_artifact(&result.artifacts).ok_or_else(|| {
        command_error(
            "NO_VEGETATION_MASK",
            "This plugin result has no vegetation mask, so it cannot be measured per plot",
        )
    })?;
    let source = result_source(conn, store, &result.image_id)
        .map_err(db_error)?
        .ok_or_else(|| {
            command_error(
                "SOURCE_NOT_FOUND",
                "The photo or orthomosaic of this plugin result no longer exists",
            )
        })?;
    let placement = mask_placement(&mask, source.footprint, source.frame).ok_or_else(|| {
        command_error(
            "NO_FOOTPRINT",
            "This plugin result has no georeferenced footprint",
        )
    })?;
    let plots = with_orm(conn, |db| {
        Ok(plot_ids
            .iter()
            .map(|id| match load_plot(db, id) {
                Ok(Some(plot)) => Ok(plot),
                Ok(None) => Err(format!("{id}: plot not found")),
                Err(error) => Err(format!("{id}: {error}")),
            })
            .collect())
    })
    .map_err(db_error)?;
    Ok(AnalysisInputs {
        result,
        mask_path: mask.file_path,
        placement,
        plots,
    })
}

/// Decodes the mask once as grey + alpha (half the memory of RGBA). Impure.
fn read_mask(path: &Path) -> Result<GrayAlphaImage, CommandError> {
    image::open(path)
        .map(|decoded| decoded.into_luma_alpha8())
        .map_err(|error| {
            command_error(
                "MASK_UNREADABLE",
                format!(
                    "Cannot read the vegetation mask '{}': {error}",
                    path.display()
                ),
            )
        })
}

/// Measures every plot on the vegetation mask of stored run `result_id` and
/// saves the indicators as the latest values of that run's plugin. Plots the
/// mask does not reach are reported as skipped. The database lock is held
/// only while reading and while saving, not while the mask is decoded and
/// sampled. Impure (SQLite + mask file).
pub(crate) fn analyse_plots_from_existing_result_impl(
    db: &Mutex<Connection>,
    store: &SessionStore,
    plot_ids: &[String],
    result_id: &str,
) -> Result<PlotAnalysisOutcome, CommandError> {
    let inputs = db
        .lock()
        .map_err(|_| lock_error())
        .and_then(|conn| load_analysis_inputs(&conn, store, plot_ids, result_id))?;
    let mask = read_mask(Path::new(&inputs.mask_path))?;
    let measured: Vec<Result<(PlotRecord, Value), String>> = inputs
        .plots
        .into_iter()
        .map(|plot| {
            plot.and_then(|plot| {
                measure_plot(&plot, &mask, &inputs.placement, &inputs.result.metrics)
                    .map(|metrics| (plot, metrics))
            })
        })
        .collect();
    let result = inputs.result;
    let outcomes: Vec<Result<(), String>> = db.lock().map_err(|_| lock_error()).map(|conn| {
        measured
            .into_iter()
            .map(|entry| {
                entry.and_then(|(plot, metrics)| {
                    save_indicators(
                        &conn,
                        &plot.id,
                        &result.plugin_id,
                        result.execution_id.as_deref(),
                        &normalise_indicators(&metrics),
                    )
                    .map(|_| ())
                    .map_err(|error| format!("{}: {error}", plot.name))
                })
            })
            .collect()
    })?;
    let successful_plots = outcomes.iter().filter(|outcome| outcome.is_ok()).count();
    Ok(PlotAnalysisOutcome {
        successful_plots,
        failed_plots: outcomes.into_iter().filter_map(Result::err).collect(),
        // One masked window per measured plot.
        total_slices_processed: successful_plots,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::module_01::flight_session::{init_schema, insert_image};
    use crate::modules::module_01::test_support::{seed_project, seed_session};
    use crate::modules::module_09::indicators::{list_indicators, migrate_indicator_schema};
    use crate::modules::module_09::plots::{
        insert_plot, migrate_plot_schema, polygon_from_geometry,
    };
    use crate::plugin_manager::result_store::{migrate_result_schema, upsert_result};

    const ORTHO_DDL: &str = "CREATE TABLE ortho_image (
        id TEXT PRIMARY KEY,
        project_id TEXT,
        filename TEXT NOT NULL,
        bounds_west REAL,
        bounds_south REAL,
        bounds_east REAL,
        bounds_north REAL
    )";

    fn square(min_lon: f64, min_lat: f64, max_lon: f64, max_lat: f64) -> Value {
        json!({
            "type": "Polygon",
            "coordinates": [[
                [min_lon, min_lat],
                [max_lon, min_lat],
                [max_lon, max_lat],
                [min_lon, max_lat],
                [min_lon, min_lat]
            ]]
        })
    }

    fn polygons(geometry: &Value) -> Vec<aap_geo::Polygon> {
        aap_geo::geometry_polygons(geometry).unwrap_or_default()
    }

    /// A temporary database file (Module 9 storage needs a file; see `db_io`).
    fn setup_db() -> crate::modules::module_09::db_io::TestDb {
        let conn = crate::modules::module_09::db_io::test_db();
        init_schema(&conn).unwrap();
        migrate_plot_schema(&conn).unwrap();
        migrate_indicator_schema(&conn).unwrap();
        migrate_result_schema(&conn).unwrap();
        conn.execute(ORTHO_DDL, []).unwrap();
        conn
    }

    /// Module 1's store on the same database file as `conn`.
    fn store_for(conn: &Connection) -> SessionStore {
        SessionStore::new(conn.path().expect("test database file").into())
    }

    fn add_plot(conn: &Connection, project: &str, name: &str, geometry: Value) -> PlotRecord {
        let polygon = polygon_from_geometry(&geometry).unwrap();
        insert_plot(conn, Some(project.into()), None, name, &polygon, None).unwrap()
    }

    /// 10×10 mask whose left half (x < 5) is vegetation, in the tinted RGBA
    /// style of the coverage plugin (clear pixels fully transparent).
    fn left_half_mask(dir: &Path) -> String {
        let path = dir.join("mask.png");
        image::RgbaImage::from_fn(10, 10, |x, _| match x < 5 {
            true => image::Rgba([42, 160, 70, 210]),
            false => image::Rgba([0, 0, 0, 0]),
        })
        .save(&path)
        .unwrap();
        path.to_string_lossy().into_owned()
    }

    fn mask_artifacts(path: &str, bounds: [f64; 4]) -> Value {
        json!({
            "vegetation_mask": { "file_path": path, "format": "image/png", "bounds": bounds }
        })
    }

    fn coverage_of(conn: &Connection, plot: &PlotRecord) -> Option<f64> {
        list_indicators(conn, Some(&plot.id), None)
            .unwrap()
            .into_iter()
            .find(|indicator| indicator.indicator == "coverage_percentage")
            .and_then(|indicator| indicator.value)
    }

    #[test]
    fn polygon_overlap_detects_inside_disjoint_containing_and_crossing() {
        let bounds = [100.0, 0.0, 100.01, 0.01];
        let inside = polygons(&square(100.002, 0.002, 100.005, 0.005));
        assert!(polygons_overlap_bounds(&inside, bounds));
        let disjoint = polygons(&square(101.0, 0.0, 101.01, 0.01));
        assert!(!polygons_overlap_bounds(&disjoint, bounds));
        let containing = polygons(&square(99.99, -0.01, 100.02, 0.02));
        assert!(polygons_overlap_bounds(&containing, bounds));
        // A strip across the box: no vertex inside it, no box corner inside the strip.
        let crossing = polygons(&square(99.99, 0.004, 100.02, 0.006));
        assert!(polygons_overlap_bounds(&crossing, bounds));
    }

    #[test]
    fn mask_sampling_clips_to_the_plot() {
        let bounds = [100.0, 0.0, 100.01, 0.01];
        let left = polygons(&square(100.0, 0.0, 100.005, 0.01));
        let counts = sample_mask_in_polygons(10, 10, bounds, &left, |px, _| px < 5);
        assert_eq!(counts.sampled_pixels, 50);
        assert_eq!(counts.foreground_pixels, 50);
        let full = polygons(&square(100.0, 0.0, 100.01, 0.01));
        let counts = sample_mask_in_polygons(10, 10, bounds, &full, |px, _| px < 5);
        assert_eq!(counts.sampled_pixels, 100);
        assert_eq!(counts.foreground_pixels, 50);
    }

    #[test]
    fn plot_metrics_keep_settings_and_drop_whole_run_statistics() {
        let run = json!({
            "green_coverage": 9999,
            "mean_green": 120.5,
            "classification": "dense",
            "fill_color": "#10b981",
            "method_used": "ExG",
            "threshold_used": 0.1,
            "vegetation_coverage_pct": 12.0,
        });
        let counts = MaskSampleCounts {
            sampled_pixels: 40,
            foreground_pixels: 10,
        };
        let metrics = plot_metrics_from_mask(&run, counts, 2.0);
        assert_eq!(metrics["coverage_percentage"], json!(25.0));
        assert_eq!(metrics["vegetation_coverage_pct"], json!(25.0));
        assert_eq!(metrics["green_coverage"], json!(10));
        assert_eq!(metrics["vegetation_area_sqm"], json!(20.0));
        assert_eq!(metrics["total_area_sqm"], json!(80.0));
        assert_eq!(metrics["method_used"], json!("ExG"));
        assert!(metrics.get("mean_green").is_none());
        assert!(metrics.get("classification").is_none());
        // The run's colour belongs to the whole image: the plot stays in the
        // layer's default style (`layer::plot_fill_color`).
        assert!(metrics.get("fill_color").is_none());
    }

    #[test]
    fn only_the_vegetation_mask_is_measurable() {
        let landcover = json!({ "mask_raster": { "file_path": "m.png", "format": "image/png" } });
        assert_eq!(vegetation_mask_artifact(&landcover), None);
        let condition = json!({ "browning_mask": { "file_path": "b.png", "format": "image/png" } });
        assert_eq!(vegetation_mask_artifact(&condition), None);
        let coverage = mask_artifacts("v.png", [100.0, 0.0, 100.01, 0.01]);
        assert_eq!(
            vegetation_mask_artifact(&coverage),
            Some(MaskArtifact {
                file_path: "v.png".into(),
                bounds: Some([100.0, 0.0, 100.01, 0.01]),
            })
        );
    }

    #[test]
    fn ortho_result_is_listed_and_measured_per_plot() {
        let (conn, _dir) = setup_db().into_parts();
        let inside = add_plot(&conn, "p1", "Plot A", square(100.0, 0.0, 100.005, 0.01));
        let outside = add_plot(&conn, "p1", "Plot B", square(102.0, 0.0, 102.01, 0.01));
        conn.execute(
            "INSERT INTO ortho_image (id, project_id, filename, bounds_west, bounds_south, bounds_east, bounds_north)
             VALUES ('ortho_1', 'p1', 'field.tif', 100.0, 0.0, 100.01, 0.01)",
            [],
        )
        .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mask = left_half_mask(dir.path());
        let stored = upsert_result(
            &conn,
            "ortho_1",
            None,
            "vegetation-coverage",
            Some("exec_1"),
            &json!({ "coverage_percentage": 50.0, "mean_green": 1.0 }),
            &mask_artifacts(&mask, [100.0, 0.0, 100.01, 0.01]),
        )
        .unwrap();
        // A landcover run on the same orthomosaic has no vegetation mask.
        upsert_result(
            &conn,
            "ortho_1",
            None,
            "landcover",
            Some("exec_2"),
            &json!({ "water_pct": 3.0 }),
            &json!({ "mask_raster": { "file_path": mask, "format": "image/png" } }),
        )
        .unwrap();
        let plot_ids = [inside.id.clone(), outside.id.clone()];
        let store = store_for(&conn);

        let matches = list_matching_results(&conn, &store, &plot_ids, Some("p1")).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].id, stored.id);
        assert_eq!(matches[0].source_name, "field.tif");
        assert_eq!(matches[0].source_kind, SourceKind::Orthomosaic);
        assert_eq!(matches[0].matching_plot_ids, vec![inside.id.clone()]);
        assert!(list_matching_results(&conn, &store, &plot_ids, Some("p2"))
            .unwrap()
            .is_empty());

        let db = Mutex::new(conn);
        let outcome =
            analyse_plots_from_existing_result_impl(&db, &store, &plot_ids, &stored.id).unwrap();
        assert_eq!(outcome.successful_plots, 1);
        assert_eq!(outcome.failed_plots.len(), 1);
        assert!(outcome.failed_plots[0].starts_with("Plot B"));
        assert!(outcome.failed_plots[0].ends_with(SKIPPED_SUFFIX));

        let conn = db.into_inner().unwrap();
        assert_eq!(coverage_of(&conn, &inside), Some(100.0));
        let saved = list_indicators(&conn, Some(&inside.id), None).unwrap();
        assert!(saved
            .iter()
            .all(|i| i.execution_id.as_deref() == Some("exec_1")));
        assert!(saved.iter().all(|i| i.indicator != "mean_green"));
    }

    #[test]
    fn turned_photo_mask_is_sampled_in_the_photo_frame() {
        let (conn, _dir) = setup_db().into_parts();
        let project = seed_project(&conn, "P".into(), None).unwrap();
        let session = seed_session(&conn, project.id, None).unwrap();
        // The photo is turned 90° clockwise, so the mask's west half lies north on the map.
        let image = Image {
            id: Uuid::new_v4(),
            session_id: session.id,
            file_path: "/library/DJI_0001.JPG".into(),
            location_lat: Some(0.0),
            location_lon: Some(100.0),
            captured_at: None,
            gps_altitude_m: None,
            width: Some(10),
            height: Some(10),
            format: Some("jpeg".into()),
            make: None,
            camera_model: None,
            source_path: None,
            content_hash: None,
            file_size: None,
            raw_sibling_id: None,
            analysis_ready: Some(true),
            blur_score: None,
            is_blurry: None,
            heading_deg: Some(90.0),
            exposure_status: None,
            focal_length_mm: None,
            focal_length_35mm: None,
            relative_altitude_m: None,
            gsd_m: None,
            gsd_source: None,
            footprint_bounds: None,
        };
        insert_image(&conn, &image).unwrap();
        let project_id = project.id.to_string();
        let north = add_plot(
            &conn,
            &project_id,
            "North",
            square(99.995, 0.0, 100.005, 0.005),
        );
        let south = add_plot(
            &conn,
            &project_id,
            "South",
            square(99.995, -0.005, 100.005, 0.0),
        );
        let dir = tempfile::tempdir().unwrap();
        let mask = left_half_mask(dir.path());
        let stored = upsert_result(
            &conn,
            &image.id.to_string(),
            Some(&session.id.to_string()),
            "rgb-vegetation-detection",
            Some("exec_photo"),
            &json!({ "green_coverage": 50 }),
            &mask_artifacts(&mask, [99.995, -0.005, 100.005, 0.005]),
        )
        .unwrap();
        let plot_ids = [north.id.clone(), south.id.clone()];
        let store = store_for(&conn);

        let matches = list_matching_results(&conn, &store, &plot_ids, Some(&project_id)).unwrap();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].source_kind, SourceKind::Image);
        assert_eq!(matches[0].source_name, "DJI_0001.JPG");

        let db = Mutex::new(conn);
        let outcome =
            analyse_plots_from_existing_result_impl(&db, &store, &plot_ids, &stored.id).unwrap();
        assert_eq!(outcome.successful_plots, 2);
        let conn = db.into_inner().unwrap();
        assert_eq!(coverage_of(&conn, &north), Some(100.0));
        assert_eq!(coverage_of(&conn, &south), Some(0.0));
    }

    #[test]
    fn a_result_without_vegetation_mask_is_refused() {
        let (conn, _dir) = setup_db().into_parts();
        let plot = add_plot(&conn, "p1", "Plot A", square(100.0, 0.0, 100.005, 0.01));
        let stored = upsert_result(
            &conn,
            "ortho_x",
            None,
            "tree-detection",
            None,
            &json!({ "tree_count": 12 }),
            &json!({}),
        )
        .unwrap();
        let store = store_for(&conn);
        let db = Mutex::new(conn);
        let error = analyse_plots_from_existing_result_impl(
            &db,
            &store,
            std::slice::from_ref(&plot.id),
            &stored.id,
        )
        .unwrap_err();
        assert_eq!(error.code, "NO_VEGETATION_MASK");
    }
}
