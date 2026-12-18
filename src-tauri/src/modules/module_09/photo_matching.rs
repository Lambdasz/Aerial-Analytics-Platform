//! # Per-plot flight photo matching (Module 9)
//!
//! The Flight Session source runs a plugin once per plot on a single flight
//! photo. Rather than one photo picked by hand for every plot, each plot gets
//! its own photo from the session:
//!
//! 1. **Overlap**: the photo whose footprint covers the largest share of the
//!    plot's area. Ties (a small plot lies wholly inside several overlapping
//!    frames) go to the photo whose centre is nearest the plot, the most
//!    nadir view of it.
//! 2. **Nearest**: when no footprint touches the plot, the photo whose
//!    footprint is nearest. Its coverage is 0 %, so the run reports the plot
//!    as skipped unless the user picks another photo.
//!
//! A photo qualifies when it is analysis-ready and has a footprint (GPS plus a
//! scale: [`footprint_for`], the box plugins receive as `image_bounds`). The
//! footprint is that north-up box turned by the camera heading, as Module 3
//! draws it (`photoFootprintCorners`), so the plot is moved into the photo's
//! frame first ([`polygons_in_placement`]) and measured against the box there.
//!
//! # Functional Core / Imperative Shell
//!
//! Clipping, areas, distances and ranking are pure and work in metres on a
//! local frame centred on the photo. Only `match_plot_photos` reads the
//! database: plots through [`with_orm`], photos through Module 1's
//! [`SessionStore`]. Follows NFR-9.1.6–9.1.7 (`REQUIREMENTS.md`).

use std::cmp::Ordering;
use std::path::Path;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::photo_frame::PhotoFrame;
use crate::models::Image;
use crate::modules::module_01::footprint::footprint_for;
use crate::modules::module_01::orm::SessionStore;
use crate::modules::module_09::db_io::with_orm;
use crate::modules::module_09::existing_results::{
    photo_frame, polygons_in_placement, MaskPlacement,
};
use crate::modules::module_09::plots::{load_plot, PlotError, PlotRecord};

/// Coverage below this fraction counts as no overlap (float noise on an edge).
const MIN_COVERAGE: f64 = 1e-9;

/// A point in metres east and north of the photo centre.
type Metres = (f64, f64);

// ============================================================================
// DTOs
// ============================================================================

/// How a plot's photo was chosen.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MatchMethod {
    /// The footprint covers part or all of the plot.
    Overlap,
    /// No footprint touches the plot; this one is the nearest.
    Nearest,
}

/// The photo chosen for one plot.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MatchedPhoto {
    /// Id of the analysed image.
    pub image_id: String,
    /// File name.
    pub file_name: String,
    /// Share of the plot's area inside the photo footprint, 0–100.
    pub coverage_pct: f64,
    /// Ground gap between the plot and the footprint (0 when they overlap).
    pub distance_m: f64,
    /// How the photo was matched.
    pub method: MatchMethod,
}

/// One selected plot and its photo; `photo` is `None` when the session has
/// no photo with a footprint.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlotPhotoMatch {
    /// Id of the plot.
    pub plot_id: String,
    /// Best matching photo, if any.
    pub photo: Option<MatchedPhoto>,
}

/// A session photo that can be matched: its footprint and frame.
#[derive(Debug, Clone, PartialEq)]
pub struct PhotoCandidate {
    /// Id of the analysed image.
    pub image_id: String,
    /// File name.
    pub file_name: String,
    /// Unrotated north-up footprint `[min_lon, min_lat, max_lon, max_lat]`.
    pub bounds: [f64; 4],
    /// Turn by the camera heading; `None` for a north-up photo.
    pub frame: Option<PhotoFrame>,
}

/// How one candidate relates to one plot.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fit {
    coverage: f64,
    centre_distance_m: f64,
    gap_m: f64,
}

/// One edge of the footprint box: keep the side at or above (`keep_above`)
/// or at or below `limit` on the `x` (east) or `y` (north) axis.
#[derive(Debug, Clone, Copy)]
struct HalfPlane {
    on_x: bool,
    limit: f64,
    keep_above: bool,
}

// ============================================================================
// 1. FUNCTIONAL CORE (Pure Functions, Zero I/O)
// ============================================================================

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .map_or_else(|| path.to_string(), str::to_string)
}

/// The photo as a match candidate, when it is analysis-ready and has a
/// footprint. Pure.
pub fn photo_candidate(image: &Image) -> Option<PhotoCandidate> {
    footprint_for(image)
        .filter(|_| image.analysis_ready != Some(false))
        .map(|bounds| PhotoCandidate {
            image_id: image.id.to_string(),
            file_name: file_name(&image.file_path),
            bounds,
            frame: photo_frame(image),
        })
}

fn axis(point: Metres, on_x: bool) -> f64 {
    match on_x {
        true => point.0,
        false => point.1,
    }
}

fn inside(plane: HalfPlane, point: Metres) -> bool {
    match plane.keep_above {
        true => axis(point, plane.on_x) >= plane.limit,
        false => axis(point, plane.on_x) <= plane.limit,
    }
}

/// Where segment `a-b` crosses the plane's line. Pure.
fn crossing(plane: HalfPlane, a: Metres, b: Metres) -> Metres {
    let t = (plane.limit - axis(a, plane.on_x)) / (axis(b, plane.on_x) - axis(a, plane.on_x));
    (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1))
}

/// Consecutive point pairs of a ring, the last joined to the first. Pure.
fn edges(ring: &[Metres]) -> impl Iterator<Item = (Metres, Metres)> + '_ {
    ring.iter()
        .copied()
        .zip(ring.iter().copied().cycle().skip(1))
}

/// One Sutherland–Hodgman step: the part of `ring` on the kept side. Pure.
fn clip_by(ring: Vec<Metres>, plane: HalfPlane) -> Vec<Metres> {
    edges(&ring)
        .flat_map(|(a, b)| match (inside(plane, a), inside(plane, b)) {
            (true, true) => vec![b],
            (true, false) => vec![crossing(plane, a, b)],
            (false, true) => vec![crossing(plane, a, b), b],
            (false, false) => Vec::new(),
        })
        .collect()
}

/// The four edges of a `[min_x, min_y, max_x, max_y]` box. Pure.
fn box_planes([min_x, min_y, max_x, max_y]: [f64; 4]) -> [HalfPlane; 4] {
    [
        HalfPlane {
            on_x: true,
            limit: min_x,
            keep_above: true,
        },
        HalfPlane {
            on_x: true,
            limit: max_x,
            keep_above: false,
        },
        HalfPlane {
            on_x: false,
            limit: min_y,
            keep_above: true,
        },
        HalfPlane {
            on_x: false,
            limit: max_y,
            keep_above: false,
        },
    ]
}

/// The part of `ring` inside the box (any simple ring against a convex box).
/// Pure.
pub fn clip_ring_to_box(ring: &[Metres], area_box: [f64; 4]) -> Vec<Metres> {
    box_planes(area_box)
        .into_iter()
        .fold(ring.to_vec(), clip_by)
}

/// Shoelace area of a ring, in square metres. Pure.
pub fn ring_area(ring: &[Metres]) -> f64 {
    (edges(ring).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f64>() / 2.0).abs()
}

/// Area of polygons (outer ring minus holes) after `shape` is applied to
/// every ring. Pure.
fn polygons_area(polygons: &[Vec<Vec<Metres>>], shape: impl Fn(&[Metres]) -> Vec<Metres>) -> f64 {
    polygons
        .iter()
        .map(|rings| {
            rings
                .iter()
                .enumerate()
                .map(|(index, ring)| match index {
                    0 => ring_area(&shape(ring)),
                    _ => -ring_area(&shape(ring)),
                })
                .sum::<f64>()
                .max(0.0)
        })
        .sum()
}

/// Share (0–1) of the polygons' area inside the box. Pure.
pub fn coverage_fraction(polygons: &[Vec<Vec<Metres>>], area_box: [f64; 4]) -> f64 {
    let total = polygons_area(polygons, <[Metres]>::to_vec);
    match total > 0.0 {
        true => (polygons_area(polygons, |ring| clip_ring_to_box(ring, area_box)) / total).min(1.0),
        false => 0.0,
    }
}

fn point_box_distance((x, y): Metres, [min_x, min_y, max_x, max_y]: [f64; 4]) -> f64 {
    (min_x - x)
        .max(0.0)
        .max(x - max_x)
        .hypot((min_y - y).max(0.0).max(y - max_y))
}

fn point_segment_distance(point: Metres, (a, b): (Metres, Metres)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length_sq = dx * dx + dy * dy;
    let t = match length_sq > 0.0 {
        true => (((point.0 - a.0) * dx + (point.1 - a.1) * dy) / length_sq).clamp(0.0, 1.0),
        false => 0.0,
    };
    (point.0 - (a.0 + t * dx)).hypot(point.1 - (a.1 + t * dy))
}

/// Gap between polygons and a box they do not overlap: the shortest of every
/// vertex-to-box and corner-to-edge distance. Pure.
pub fn gap_to_box(polygons: &[Vec<Vec<Metres>>], area_box: [f64; 4]) -> f64 {
    let [min_x, min_y, max_x, max_y] = area_box;
    let corners = [
        (min_x, min_y),
        (max_x, min_y),
        (max_x, max_y),
        (min_x, max_y),
    ];
    let rings = || polygons.iter().flat_map(|rings| rings.iter());
    let vertex_gaps = rings()
        .flat_map(|ring| ring.iter())
        .map(|&point| point_box_distance(point, area_box));
    let corner_gaps = rings().flat_map(|ring| {
        edges(ring).flat_map(move |edge| {
            corners
                .into_iter()
                .map(move |corner| point_segment_distance(corner, edge))
        })
    });
    vertex_gaps.chain(corner_gaps).fold(f64::INFINITY, f64::min)
}

/// Mean of the outer rings' vertices. Pure.
fn centroid(polygons: &[Vec<Vec<Metres>>]) -> Option<Metres> {
    let points: Vec<Metres> = polygons
        .iter()
        .filter_map(|rings| rings.first())
        .flat_map(|ring| ring.iter().copied())
        .collect();
    let count = points.len() as f64;
    (!points.is_empty()).then(|| {
        let (x, y) = points
            .iter()
            .fold((0.0, 0.0), |(x, y), point| (x + point.0, y + point.1));
        (x / count, y / count)
    })
}

/// How the plot fits the candidate, measured in metres around the photo
/// centre after moving the plot into the photo's frame. Pure.
fn fit(plot_polygons: &[aap_geo::Polygon], candidate: &PhotoCandidate) -> Option<Fit> {
    let centre = aap_geo::bounds_center(candidate.bounds);
    let to_metres = |position: aap_geo::Position| aap_geo::lon_lat_to_offset_m(centre, position);
    let placement = MaskPlacement {
        bounds: candidate.bounds,
        frame: candidate.frame.filter(PhotoFrame::is_turned),
    };
    let polygons: Vec<Vec<Vec<Metres>>> = polygons_in_placement(plot_polygons, &placement)
        .iter()
        .map(|rings| {
            rings
                .iter()
                .map(|ring| ring.iter().copied().map(to_metres).collect())
                .collect()
        })
        .collect();
    let (min_x, min_y) = to_metres((candidate.bounds[0], candidate.bounds[1]));
    let (max_x, max_y) = to_metres((candidate.bounds[2], candidate.bounds[3]));
    let area_box = [min_x, min_y, max_x, max_y];
    let coverage = coverage_fraction(&polygons, area_box);
    centroid(&polygons).map(|(x, y)| Fit {
        coverage,
        centre_distance_m: x.hypot(y),
        gap_m: match coverage > MIN_COVERAGE {
            true => 0.0,
            false => gap_to_box(&polygons, area_box),
        },
    })
}

fn round_to(value: f64, step: f64) -> f64 {
    (value / step).round() * step
}

/// Better first: more coverage (to 0.01 %), then a nearer centre, then the
/// image id so the order never depends on the input order. Pure.
fn by_overlap(a: &(&PhotoCandidate, Fit), b: &(&PhotoCandidate, Fit)) -> Ordering {
    round_to(b.1.coverage, 1e-4)
        .total_cmp(&round_to(a.1.coverage, 1e-4))
        .then(a.1.centre_distance_m.total_cmp(&b.1.centre_distance_m))
        .then_with(|| a.0.image_id.cmp(&b.0.image_id))
}

/// Better first: a smaller gap, then a nearer centre, then the image id. Pure.
fn by_gap(a: &(&PhotoCandidate, Fit), b: &(&PhotoCandidate, Fit)) -> Ordering {
    a.1.gap_m
        .total_cmp(&b.1.gap_m)
        .then(a.1.centre_distance_m.total_cmp(&b.1.centre_distance_m))
        .then_with(|| a.0.image_id.cmp(&b.0.image_id))
}

fn matched((candidate, fit): (&PhotoCandidate, Fit), method: MatchMethod) -> MatchedPhoto {
    MatchedPhoto {
        image_id: candidate.image_id.clone(),
        file_name: candidate.file_name.clone(),
        coverage_pct: round_to(fit.coverage * 100.0, 0.1),
        distance_m: round_to(fit.gap_m, 0.1),
        method,
    }
}

/// The best photo for one plot: highest coverage, failing that the nearest
/// footprint; `None` without candidates or plot geometry. Pure.
pub fn best_photo(plot: &PlotRecord, candidates: &[PhotoCandidate]) -> Option<MatchedPhoto> {
    let polygons = aap_geo::geometry_polygons(&plot.geometry).unwrap_or_default();
    let fits: Vec<(&PhotoCandidate, Fit)> = candidates
        .iter()
        .filter_map(|candidate| fit(&polygons, candidate).map(|fit| (candidate, fit)))
        .collect();
    fits.iter()
        .copied()
        .filter(|(_, fit)| fit.coverage > MIN_COVERAGE)
        .min_by(by_overlap)
        .map(|best| matched(best, MatchMethod::Overlap))
        .or_else(|| {
            fits.iter()
                .copied()
                .min_by(by_gap)
                .map(|nearest| matched(nearest, MatchMethod::Nearest))
        })
}

/// A photo for every plot, in the plots' order. Pure.
pub fn match_plots(plots: &[PlotRecord], candidates: &[PhotoCandidate]) -> Vec<PlotPhotoMatch> {
    plots
        .iter()
        .map(|plot| PlotPhotoMatch {
            plot_id: plot.id.clone(),
            photo: best_photo(plot, candidates),
        })
        .collect()
}

// ============================================================================
// 2. IMPERATIVE SHELL (Database Reads)
// ============================================================================

/// Matches every plot in `plot_ids` that still exists to a photo of
/// `session_id`. Plots are read with Diesel; photos through Module 1's
/// [`SessionStore`]. The caller holds the shared connection's lock, as Module
/// 1's own image listing does, so a photo move cannot interleave. Impure.
pub(crate) fn match_plot_photos(
    conn: &Connection,
    store: &SessionStore,
    plot_ids: &[String],
    session_id: &str,
) -> Result<Vec<PlotPhotoMatch>, PlotError> {
    let session = Uuid::parse_str(session_id)
        .map_err(|_| PlotError(format!("Invalid session id '{session_id}'")))?;
    let plots: Vec<PlotRecord> = with_orm(conn, |db| {
        plot_ids
            .iter()
            .map(|id| load_plot(db, id))
            .collect::<Result<Vec<_>, _>>()
    })?
    .into_iter()
    .flatten()
    .collect();
    let candidates: Vec<PhotoCandidate> = store
        .get_images_by_session(session)?
        .iter()
        .filter_map(photo_candidate)
        .collect();
    Ok(match_plots(&plots, &candidates))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const LON: f64 = 110.0;
    const LAT: f64 = -7.0;
    /// About 11 m of latitude.
    const STEP: f64 = 0.0001;

    fn square(west: f64, south: f64, size: f64) -> serde_json::Value {
        json!({
            "type": "Polygon",
            "coordinates": [[
                [west, south],
                [west + size, south],
                [west + size, south + size],
                [west, south + size],
                [west, south]
            ]]
        })
    }

    fn plot(id: &str, geometry: serde_json::Value) -> PlotRecord {
        PlotRecord {
            id: id.to_string(),
            project_id: None,
            session_id: None,
            name: id.to_string(),
            geometry,
            source_aoi_id: None,
            area_m2: 0.0,
            area_ha: 0.0,
            perimeter_m: 0.0,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn photo(id: &str, bounds: [f64; 4], rotation_deg: Option<f64>) -> PhotoCandidate {
        PhotoCandidate {
            image_id: id.to_string(),
            file_name: format!("{id}.JPG"),
            bounds,
            frame: rotation_deg.map(|rotation_deg| PhotoFrame {
                center_lon: (bounds[0] + bounds[2]) / 2.0,
                center_lat: (bounds[1] + bounds[3]) / 2.0,
                rotation_deg,
            }),
        }
    }

    fn unit_square(x: f64, y: f64, size: f64) -> Vec<Metres> {
        vec![(x, y), (x + size, y), (x + size, y + size), (x, y + size)]
    }

    #[test]
    fn clipping_keeps_the_part_inside_the_box() {
        let ring = unit_square(0.0, 0.0, 10.0);
        let clipped = clip_ring_to_box(&ring, [5.0, -5.0, 20.0, 5.0]);
        assert!((ring_area(&clipped) - 25.0).abs() < 1e-9);
        assert!(clip_ring_to_box(&ring, [20.0, 20.0, 30.0, 30.0]).is_empty());
    }

    #[test]
    fn coverage_subtracts_holes_and_is_capped_at_one() {
        let with_hole = vec![vec![
            unit_square(0.0, 0.0, 10.0),
            unit_square(2.0, 2.0, 2.0),
        ]];
        assert!((coverage_fraction(&with_hole, [-1.0, -1.0, 11.0, 11.0]) - 1.0).abs() < 1e-12);
        // Left half of the 100 m² square, holding the whole 4 m² hole: 46 / 96.
        let half = coverage_fraction(&with_hole, [-1.0, -1.0, 5.0, 11.0]);
        assert!((half - 46.0 / 96.0).abs() < 1e-9);
    }

    #[test]
    fn gap_is_zero_free_and_measured_to_the_nearest_side() {
        let polygons = vec![vec![unit_square(0.0, 0.0, 2.0)]];
        assert!((gap_to_box(&polygons, [5.0, 0.0, 9.0, 2.0]) - 3.0).abs() < 1e-12);
        // A box corner nearest the middle of a plot edge.
        let diamond = vec![vec![vec![(0.0, 0.0), (4.0, 4.0), (8.0, 0.0), (4.0, -4.0)]]];
        let gap = gap_to_box(&diamond, [5.0, 5.0, 9.0, 9.0]);
        assert!((gap - std::f64::consts::SQRT_2).abs() < 1e-9);
    }

    #[test]
    fn the_photo_covering_most_of_the_plot_wins() {
        let target = plot("p", square(LON, LAT, STEP));
        let candidates = [
            // Covers the west quarter of the plot.
            photo(
                "edge",
                [
                    LON - 3.0 * STEP,
                    LAT - STEP,
                    LON + STEP / 4.0,
                    LAT + 2.0 * STEP,
                ],
                None,
            ),
            // Covers the whole plot.
            photo(
                "full",
                [LON - STEP, LAT - STEP, LON + 2.0 * STEP, LAT + 2.0 * STEP],
                None,
            ),
        ];
        let best = best_photo(&target, &candidates).expect("a match");
        assert_eq!(best.image_id, "full");
        assert_eq!(best.method, MatchMethod::Overlap);
        assert!((best.coverage_pct - 100.0).abs() < 1e-9);
        assert_eq!(best.distance_m, 0.0);
        assert_eq!(best.file_name, "full.JPG");
    }

    #[test]
    fn equal_coverage_goes_to_the_photo_centred_nearest_the_plot() {
        let target = plot("p", square(LON, LAT, STEP));
        let candidates = [
            photo(
                "off_centre",
                [
                    LON - 4.0 * STEP,
                    LAT - 4.0 * STEP,
                    LON + 2.0 * STEP,
                    LAT + 2.0 * STEP,
                ],
                None,
            ),
            photo(
                "centred",
                [
                    LON - 2.0 * STEP,
                    LAT - 2.0 * STEP,
                    LON + 3.0 * STEP,
                    LAT + 3.0 * STEP,
                ],
                None,
            ),
        ];
        assert_eq!(
            best_photo(&target, &candidates).expect("a match").image_id,
            "centred"
        );
        // Input order does not matter.
        let reversed = [candidates[1].clone(), candidates[0].clone()];
        assert_eq!(
            best_photo(&target, &reversed).expect("a match").image_id,
            "centred"
        );
    }

    #[test]
    fn a_turned_footprint_is_matched_in_the_photo_frame() {
        // A long thin plot running north from the photo centre. Unturned, the
        // narrow box covers half of it; turned 90° the box lies east–west and
        // covers only the slice next to the centre.
        let plot_geometry = json!({
            "type": "Polygon",
            "coordinates": [[
                [LON - STEP / 10.0, LAT],
                [LON + STEP / 10.0, LAT],
                [LON + STEP / 10.0, LAT + 4.0 * STEP],
                [LON - STEP / 10.0, LAT + 4.0 * STEP],
                [LON - STEP / 10.0, LAT]
            ]]
        });
        let target = plot("p", plot_geometry);
        let bounds = [
            LON - STEP / 2.0,
            LAT - 2.0 * STEP,
            LON + STEP / 2.0,
            LAT + 2.0 * STEP,
        ];
        let upright = best_photo(&target, &[photo("a", bounds, None)]).expect("a match");
        let turned = best_photo(&target, &[photo("a", bounds, Some(90.0))]).expect("a match");
        assert!((upright.coverage_pct - 50.0).abs() < 0.2);
        assert!(turned.coverage_pct < 15.0);
        assert!(turned.coverage_pct > 0.0);
    }

    #[test]
    fn without_overlap_the_nearest_footprint_is_chosen() {
        let target = plot("p", square(LON, LAT, STEP));
        let candidates = [
            photo(
                "far",
                [LON + 10.0 * STEP, LAT, LON + 12.0 * STEP, LAT + STEP],
                None,
            ),
            photo(
                "near",
                [LON + 3.0 * STEP, LAT, LON + 5.0 * STEP, LAT + STEP],
                None,
            ),
        ];
        let best = best_photo(&target, &candidates).expect("a match");
        assert_eq!(best.image_id, "near");
        assert_eq!(best.method, MatchMethod::Nearest);
        assert_eq!(best.coverage_pct, 0.0);
        // Two steps of longitude at 7° S, about 22 m.
        let expected = aap_geo::local_distance_m((LON + STEP, LAT), (LON + 3.0 * STEP, LAT));
        assert!((best.distance_m - expected).abs() < 0.1);
    }

    #[test]
    fn every_plot_gets_its_own_photo_and_none_without_candidates() {
        let west = plot("west", square(LON, LAT, STEP));
        let east = plot("east", square(LON + 10.0 * STEP, LAT, STEP));
        let candidates = [
            photo(
                "w",
                [LON - STEP, LAT - STEP, LON + 2.0 * STEP, LAT + 2.0 * STEP],
                None,
            ),
            photo(
                "e",
                [
                    LON + 9.0 * STEP,
                    LAT - STEP,
                    LON + 12.0 * STEP,
                    LAT + 2.0 * STEP,
                ],
                None,
            ),
        ];
        let matches = match_plots(&[west.clone(), east], &candidates);
        let chosen: Vec<Option<&str>> = matches
            .iter()
            .map(|entry| entry.photo.as_ref().map(|photo| photo.image_id.as_str()))
            .collect();
        assert_eq!(chosen, vec![Some("w"), Some("e")]);
        assert_eq!(match_plots(&[west], &[])[0].photo, None);
    }

    /// An analysis-ready 4000×3000 photo at 2 cm/px (an 80 × 60 m footprint).
    fn library_photo(session_id: Uuid, file: &str, lon: f64, lat: f64) -> Image {
        Image {
            id: Uuid::new_v4(),
            session_id,
            file_path: format!("C:/library/{file}"),
            location_lat: Some(lat),
            location_lon: Some(lon),
            captured_at: None,
            gps_altitude_m: None,
            width: Some(4000),
            height: Some(3000),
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
            heading_deg: None,
            exposure_status: None,
            focal_length_mm: None,
            focal_length_35mm: None,
            relative_altitude_m: None,
            gsd_m: Some(0.02),
            gsd_source: None,
            footprint_bounds: None,
        }
    }

    #[test]
    fn plots_are_matched_to_the_session_photos_read_through_module_1() {
        use crate::modules::module_01::flight_session::{init_schema, insert_image};
        use crate::modules::module_01::test_support::{seed_project, seed_session};
        use crate::modules::module_09::plots::{
            insert_plot, migrate_plot_schema, polygon_from_geometry,
        };

        let (conn, _dir) = crate::modules::module_09::db_io::test_db().into_parts();
        init_schema(&conn).unwrap();
        migrate_plot_schema(&conn).unwrap();
        let project = seed_project(&conn, "P".into(), None).unwrap();
        let session = seed_session(&conn, project.id, None).unwrap();
        let west = library_photo(session.id, "WEST.JPG", LON, LAT);
        let east = library_photo(session.id, "EAST.JPG", LON + 0.01, LAT);
        // Nearest to the plot, but not analysis-ready.
        let blurred = Image {
            analysis_ready: Some(false),
            ..library_photo(session.id, "BLUR.JPG", LON + 0.0099, LAT)
        };
        [&west, &east, &blurred]
            .into_iter()
            .for_each(|image| insert_image(&conn, image).unwrap());
        let geometry = square(LON + 0.0099, LAT, STEP);
        let polygon = polygon_from_geometry(&geometry).unwrap();
        let near_east = insert_plot(&conn, None, None, "Near east", &polygon, None).unwrap();
        let store = SessionStore::new(conn.path().expect("test database file").into());

        let matches = match_plot_photos(
            &conn,
            &store,
            &[near_east.id.clone(), "missing".to_string()],
            &session.id.to_string(),
        )
        .unwrap();

        assert_eq!(matches.len(), 1, "a deleted plot is left out");
        let photo = matches[0].photo.as_ref().expect("a match");
        assert_eq!(photo.file_name, "EAST.JPG");
        assert_eq!(photo.image_id, east.id.to_string());
        assert_eq!(photo.method, MatchMethod::Overlap);
        assert!(match_plot_photos(&conn, &store, &[], "not-a-uuid").is_err());
    }

    #[test]
    fn only_analysis_ready_photos_with_a_footprint_are_candidates() {
        let image = Image {
            id: Uuid::new_v4(),
            session_id: Uuid::new_v4(),
            file_path: "C:/library/DJI_0001.JPG".to_string(),
            location_lat: Some(LAT),
            location_lon: Some(LON),
            captured_at: None,
            gps_altitude_m: None,
            width: Some(4000),
            height: Some(3000),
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
            heading_deg: Some(30.0),
            exposure_status: None,
            focal_length_mm: None,
            focal_length_35mm: None,
            relative_altitude_m: None,
            gsd_m: Some(0.02),
            gsd_source: None,
            footprint_bounds: None,
        };
        let candidate = photo_candidate(&image).expect("a footprint");
        assert_eq!(candidate.file_name, "DJI_0001.JPG");
        assert_eq!(candidate.frame.map(|frame| frame.rotation_deg), Some(30.0));
        let not_ready = Image {
            analysis_ready: Some(false),
            ..image.clone()
        };
        assert_eq!(photo_candidate(&not_ready), None);
        let no_scale = Image {
            gsd_m: None,
            ..image
        };
        assert_eq!(photo_candidate(&no_scale), None);
    }
}
