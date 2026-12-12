//! Automatic plausibility checks of a recipe's result (pure).
//!
//! A recipe written by an LLM can parse and still be wrong: a heading that
//! is 90° off, an altitude in feet. These checks compare the recipe's
//! output with what the flight itself shows:
//!
//! * **heading vs track** — consecutive GPS positions give the flight
//!   direction; a survey camera faces along it or against it (lawnmower
//!   legs), so the difference is folded to `0..=90°`. Drones flown
//!   sideways on purpose legitimately disagree, so this only warns.
//! * **GSD range** — the ground sample distance the recipe leads to must
//!   look like a drone survey (0.2 to 20 cm/px). Mostly outside means a
//!   unit or reference error: the recipe fails.
//! * **footprint overlap** — consecutive footprints of a survey overlap;
//!   gaps or near-total overlap hint at a wrong altitude or focal length.
//! * **required fields** and **step notes** — what the recipe still could
//!   not fill, and steps that could not act.

use crate::models::drone_profile::{
    CheckCode, CheckStatus, Footprint, FootprintPair, RecipeCheck, ValidationStats,
};
use crate::models::ImageMetadata;

use super::gsd::ASSUMED_HFOV_DEG;

/// GSD considered plausible, metres per pixel.
pub const GSD_PLAUSIBLE_M: (f64, f64) = (0.002, 0.2);
/// Median heading/track difference (degrees) that passes.
const HEADING_PASS_DEG: f64 = 20.0;
/// Forward overlap considered a survey flight.
const OVERLAP_PLAUSIBLE: (f64, f64) = (0.3, 0.95);
/// Shortest hop (metres) used for a flight direction.
const MIN_TRACK_HOP_M: f64 = 2.0;
/// Fewest hops needed before heading or overlap is judged.
const MIN_PAIRS: usize = 3;
/// Most footprints returned for drawing.
const MAX_FOOTPRINTS: usize = 60;

/// One image tried with the recipe.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckSample {
    /// After built-in extraction only.
    pub before: ImageMetadata,
    /// After the recipe.
    pub after: ImageMetadata,
    /// Steps that could not act on this image.
    pub notes: usize,
}

/// Everything the checks produce.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckReport {
    /// Check results, in a fixed order.
    pub checks: Vec<RecipeCheck>,
    /// Footprints for drawing.
    pub footprints: Vec<FootprintPair>,
    /// Numbers for a contribution.
    pub stats: ValidationStats,
}

/// Runs every check. `matched` is how many session images the recipe's
/// drone has; `samples` are the images actually tried.
///
/// Pure, total.
pub fn run_checks(matched: usize, samples: &[CheckSample]) -> CheckReport {
    if matched == 0 || samples.is_empty() {
        return CheckReport {
            checks: vec![check(
                CheckCode::MatchingImages,
                CheckStatus::Fail,
                None,
                0,
                0,
                "No image in this session was taken by the recipe's drone (make, model and firmware must match).".into(),
            )],
            footprints: Vec::new(),
            stats: ValidationStats::default(),
        };
    }
    let ordered = in_capture_order(samples);
    let hops = hops(&ordered);
    let gsd_values: Vec<Option<f64>> = ordered.iter().map(|s| gsd_of(&s.after)).collect();

    let heading = heading_check(&hops, &ordered);
    let gsd = gsd_check(&gsd_values);
    let overlap = overlap_check(&hops, &ordered, &gsd_values);
    let stats = ValidationStats {
        images: samples.len(),
        heading_track_median_deg: heading
            .value
            .filter(|_| heading.status != CheckStatus::Skipped),
        gsd_median_cm: gsd.value,
        overlap_median: overlap
            .value
            .filter(|_| overlap.status != CheckStatus::Skipped),
    };
    CheckReport {
        checks: vec![
            check(
                CheckCode::MatchingImages,
                CheckStatus::Pass,
                None,
                matched,
                matched,
                format!("{matched} session images match the recipe's drone."),
            ),
            required_fields_check(&ordered),
            heading,
            gsd,
            overlap,
            notes_check(&ordered),
        ],
        footprints: footprints(&ordered, &gsd_values),
        stats,
    }
}

/// The worst status of a list (`Pass` for an empty list).
pub fn worst_status(checks: &[RecipeCheck]) -> CheckStatus {
    checks
        .iter()
        .map(|check| check.status)
        .max()
        .unwrap_or(CheckStatus::Pass)
}

fn check(
    code: CheckCode,
    status: CheckStatus,
    value: Option<f64>,
    count: usize,
    total: usize,
    message: String,
) -> RecipeCheck {
    RecipeCheck {
        code,
        status,
        value,
        count,
        total,
        message,
    }
}

fn in_capture_order(samples: &[CheckSample]) -> Vec<&CheckSample> {
    let mut ordered: Vec<&CheckSample> = samples.iter().collect();
    // Stable: images without a time keep their relative order, last.
    ordered.sort_by_key(|sample| {
        (
            sample.after.date_time_original.is_none(),
            sample.after.date_time_original,
        )
    });
    ordered
}

/// A move between two consecutive images: index of the first, distance and
/// bearing (degrees clockwise from north).
struct Hop {
    from: usize,
    distance_m: f64,
    bearing_deg: f64,
}

fn position(metadata: &ImageMetadata) -> Option<(f64, f64)> {
    Some((metadata.gps_latitude?, metadata.gps_longitude?))
}

fn hops(ordered: &[&CheckSample]) -> Vec<Hop> {
    ordered
        .windows(2)
        .enumerate()
        .filter_map(|(index, pair)| {
            let a = position(&pair[0].after)?;
            let b = position(&pair[1].after)?;
            let distance_m = haversine_m(a, b);
            (distance_m >= MIN_TRACK_HOP_M).then(|| Hop {
                from: index,
                distance_m,
                bearing_deg: bearing_deg(a, b),
            })
        })
        .collect()
}

const EARTH_RADIUS_M: f64 = 6_371_008.8;

fn haversine_m((lat1, lon1): (f64, f64), (lat2, lon2): (f64, f64)) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dp = p2 - p1;
    let dl = (lon2 - lon1).to_radians();
    let h = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_M * h.sqrt().asin()
}

fn bearing_deg((lat1, lon1): (f64, f64), (lat2, lon2): (f64, f64)) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dl = (lon2 - lon1).to_radians();
    let y = dl.sin() * p2.cos();
    let x = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos();
    y.atan2(x).to_degrees().rem_euclid(360.0)
}

/// Angle between a heading and a track, ignoring direction: `0..=90`.
fn axis_difference_deg(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(180.0);
    d.min(180.0 - d)
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    Some(if values.len().is_multiple_of(2) {
        (values[mid - 1] + values[mid]) / 2.0
    } else {
        values[mid]
    })
}

/// GSD from relative altitude without the plausibility limits of
/// [`super::gsd::estimate_gsd`]: those limits would hide exactly the gross
/// errors (feet for metres, a sea-level altitude) these checks look for.
/// Uses the same formula and the same assumed field of view.
fn gsd_of(metadata: &ImageMetadata) -> Option<f64> {
    let width = f64::from(metadata.width.filter(|w| *w > 0)?);
    let altitude = metadata
        .relative_altitude_m
        .filter(|a| a.is_finite() && *a > 0.0)?;
    let gsd = match metadata.focal_length_35mm.filter(|f| *f > 0) {
        Some(focal) => altitude * 36.0 / (f64::from(focal) * width),
        None => 2.0 * altitude * (ASSUMED_HFOV_DEG / 2.0).to_radians().tan() / width,
    };
    gsd.is_finite().then_some(gsd)
}

fn heading_check(hops: &[Hop], ordered: &[&CheckSample]) -> RecipeCheck {
    let diffs: Vec<f64> = hops
        .iter()
        .filter_map(|hop| {
            ordered[hop.from]
                .after
                .heading_deg
                .map(|heading| axis_difference_deg(heading, hop.bearing_deg))
        })
        .collect();
    let total = diffs.len();
    if total < MIN_PAIRS {
        return check(
            CheckCode::HeadingVsTrack,
            CheckStatus::Skipped,
            None,
            0,
            total,
            "Not enough images with GPS and heading to compare the heading with the flight direction.".into(),
        );
    }
    let aligned = diffs.iter().filter(|d| **d <= HEADING_PASS_DEG).count();
    let value = median(diffs);
    let median_deg = value.unwrap_or_default();
    let (status, message) = if median_deg <= HEADING_PASS_DEG {
        (
            CheckStatus::Pass,
            format!("Heading follows the flight direction (median difference {median_deg:.0}°)."),
        )
    } else {
        (
            CheckStatus::Warn,
            format!(
                "Heading differs from the flight direction by a median {median_deg:.0}°. Fine if the drone flew sideways on purpose; otherwise the heading reference or offset is wrong."
            ),
        )
    };
    check(
        CheckCode::HeadingVsTrack,
        status,
        value,
        aligned,
        total,
        message,
    )
}

fn gsd_check(values: &[Option<f64>]) -> RecipeCheck {
    let known: Vec<f64> = values.iter().flatten().copied().collect();
    let total = values.len();
    if known.is_empty() {
        return check(
            CheckCode::GsdRange,
            CheckStatus::Warn,
            None,
            0,
            total,
            "Ground sample distance cannot be computed: relative altitude or image width is missing.".into(),
        );
    }
    let (low, high) = GSD_PLAUSIBLE_M;
    let in_range = known.iter().filter(|g| (low..=high).contains(*g)).count();
    let value = median(known.clone()).map(|g| g * 100.0);
    let share = in_range as f64 / known.len() as f64;
    let status = if share < 0.5 {
        CheckStatus::Fail
    } else if share < 0.9 || known.len() < total {
        CheckStatus::Warn
    } else {
        CheckStatus::Pass
    };
    let message = format!(
        "Median GSD {:.2} cm/px; {in_range} of {} images within {:.1}–{:.0} cm/px ({} without GSD). Far outside means a unit or altitude reference error.",
        value.unwrap_or_default(),
        known.len(),
        low * 100.0,
        high * 100.0,
        total - known.len(),
    );
    check(CheckCode::GsdRange, status, value, in_range, total, message)
}

/// Ground extent of a footprint along a direction (rectangle projection).
fn extent_along(footprint: &Footprint, direction_deg: f64) -> f64 {
    let angle = (direction_deg - footprint.heading_deg).to_radians();
    footprint.width_m * angle.sin().abs() + footprint.height_m * angle.cos().abs()
}

fn footprint_of(metadata: &ImageMetadata, gsd: Option<f64>) -> Option<Footprint> {
    let gsd = gsd?;
    Some(Footprint {
        width_m: gsd * f64::from(metadata.width?),
        height_m: gsd * f64::from(metadata.height?),
        heading_deg: metadata.heading_deg.unwrap_or(0.0),
    })
}

fn overlap_check(hops: &[Hop], ordered: &[&CheckSample], gsd: &[Option<f64>]) -> RecipeCheck {
    let overlaps: Vec<f64> = hops
        .iter()
        .filter_map(|hop| {
            let footprint = footprint_of(&ordered[hop.from].after, gsd[hop.from])?;
            let extent = extent_along(&footprint, hop.bearing_deg);
            (extent > 0.0).then(|| 1.0 - hop.distance_m / extent)
        })
        .collect();
    let total = overlaps.len();
    if total < MIN_PAIRS {
        return check(
            CheckCode::FootprintOverlap,
            CheckStatus::Skipped,
            None,
            0,
            total,
            "Not enough consecutive images with GPS and GSD to measure footprint overlap.".into(),
        );
    }
    let (low, high) = OVERLAP_PLAUSIBLE;
    let plausible = overlaps
        .iter()
        .filter(|o| (low..=high).contains(*o))
        .count();
    let value = median(overlaps);
    let median_overlap = value.unwrap_or_default();
    let status = if (low..=high).contains(&median_overlap) {
        CheckStatus::Pass
    } else {
        CheckStatus::Warn
    };
    let message = format!(
        "Median forward overlap {:.0}% (a survey usually has {:.0}–{:.0}%). Far off hints at a wrong altitude or focal length.",
        median_overlap * 100.0,
        low * 100.0,
        high * 100.0
    );
    check(
        CheckCode::FootprintOverlap,
        status,
        value,
        plausible,
        total,
        message,
    )
}

fn required_fields_check(ordered: &[&CheckSample]) -> RecipeCheck {
    let total = ordered.len();
    let complete = ordered
        .iter()
        .filter(|s| {
            s.after.heading_deg.is_some()
                && s.after.relative_altitude_m.is_some()
                && s.after.focal_length_35mm.is_some()
        })
        .count();
    let status = if complete * 10 >= total * 9 {
        CheckStatus::Pass
    } else {
        CheckStatus::Warn
    };
    check(
        CheckCode::RequiredFields,
        status,
        Some(complete as f64 / total as f64),
        complete,
        total,
        format!("{complete} of {total} images have heading_deg, relative_altitude_m and focal_length_35mm."),
    )
}

fn notes_check(ordered: &[&CheckSample]) -> RecipeCheck {
    let total = ordered.len();
    let clean = ordered.iter().filter(|s| s.notes == 0).count();
    let status = if clean == total {
        CheckStatus::Pass
    } else {
        CheckStatus::Warn
    };
    check(
        CheckCode::StepNotes,
        status,
        None,
        clean,
        total,
        format!("{} of {total} images had a step that could not act (missing or non-numeric tag, empty field).", total - clean),
    )
}

fn footprints(ordered: &[&CheckSample], gsd_after: &[Option<f64>]) -> Vec<FootprintPair> {
    let Some(origin) = ordered.iter().find_map(|s| position(&s.after)) else {
        return Vec::new();
    };
    let step = ordered.len().div_ceil(MAX_FOOTPRINTS).max(1);
    let metres_per_deg_lon = 111_320.0 * origin.0.to_radians().cos();
    ordered
        .iter()
        .enumerate()
        .step_by(step)
        .filter_map(|(index, sample)| {
            let (lat, lon) = position(&sample.after)?;
            Some(FootprintPair {
                x: (lon - origin.1) * metres_per_deg_lon,
                y: (lat - origin.0) * 110_540.0,
                before: footprint_of(&sample.before, gsd_of(&sample.before)),
                after: footprint_of(&sample.after, gsd_after[index]),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    /// A north-south lawnmower line: images every `spacing_m`, camera
    /// heading `heading`.
    fn flight(heading: Option<f64>, altitude: f64, spacing_m: f64) -> Vec<CheckSample> {
        (0..8)
            .map(|i| {
                let leg_back = i >= 4;
                let n = if leg_back { 7 - i } else { i } as f64;
                let metadata = ImageMetadata {
                    gps_latitude: Some(-6.2 + n * spacing_m / 110_540.0),
                    gps_longitude: Some(106.8 + if leg_back { 0.0005 } else { 0.0 }),
                    date_time_original: NaiveDate::from_ymd_opt(2026, 1, 1)
                        .unwrap()
                        .and_hms_opt(10, 0, i)
                        .map(Some)
                        .unwrap(),
                    heading_deg: heading.map(|h| if leg_back { (h + 180.0) % 360.0 } else { h }),
                    relative_altitude_m: Some(altitude),
                    focal_length_35mm: Some(24),
                    width: Some(4000),
                    height: Some(3000),
                    ..ImageMetadata::default()
                };
                CheckSample {
                    before: ImageMetadata {
                        heading_deg: None,
                        ..metadata.clone()
                    },
                    after: metadata,
                    notes: 0,
                }
            })
            .collect()
    }

    fn status(report: &CheckReport, code: CheckCode) -> CheckStatus {
        report
            .checks
            .iter()
            .find(|c| c.code == code)
            .unwrap()
            .status
    }

    #[test]
    fn a_good_recipe_passes() {
        // 60 m, 24 mm: GSD ≈ 1.8 cm, along-track footprint (3000 px) ≈ 54 m;
        // 15 m spacing gives ≈ 72 % overlap.
        let report = run_checks(8, &flight(Some(0.0), 60.0, 15.0));
        assert_eq!(
            worst_status(&report.checks),
            CheckStatus::Pass,
            "{:#?}",
            report.checks
        );
        assert!(report.stats.gsd_median_cm.unwrap() > 1.5);
        assert!(report.stats.overlap_median.unwrap() > 0.6);
        assert_eq!(report.footprints.len(), 8);
        assert!(report.footprints[0].before.is_some() && report.footprints[0].after.is_some());
    }

    #[test]
    fn a_heading_90_degrees_off_warns() {
        let report = run_checks(8, &flight(Some(90.0), 60.0, 15.0));
        assert_eq!(
            status(&report, CheckCode::HeadingVsTrack),
            CheckStatus::Warn
        );
        assert!((report.stats.heading_track_median_deg.unwrap() - 90.0).abs() < 1.0);
    }

    #[test]
    fn altitude_in_wrong_units_fails_gsd() {
        // 1 m altitude: GSD 0.03 cm/px, implausible.
        let report = run_checks(8, &flight(Some(0.0), 0.2, 15.0));
        assert_eq!(status(&report, CheckCode::GsdRange), CheckStatus::Fail);
        assert_eq!(worst_status(&report.checks), CheckStatus::Fail);
    }

    #[test]
    fn gaps_between_footprints_warn() {
        let report = run_checks(8, &flight(Some(0.0), 60.0, 120.0));
        assert_eq!(
            status(&report, CheckCode::FootprintOverlap),
            CheckStatus::Warn
        );
    }

    #[test]
    fn missing_data_skips_instead_of_failing() {
        let mut samples = flight(None, 60.0, 15.0);
        for sample in &mut samples {
            sample.after.gps_latitude = None;
        }
        let report = run_checks(8, &samples);
        assert_eq!(
            status(&report, CheckCode::HeadingVsTrack),
            CheckStatus::Skipped
        );
        assert_eq!(
            status(&report, CheckCode::FootprintOverlap),
            CheckStatus::Skipped
        );
        assert_eq!(
            status(&report, CheckCode::RequiredFields),
            CheckStatus::Warn
        );
        assert!(report.footprints.is_empty());
    }

    #[test]
    fn no_matching_images_fails() {
        let report = run_checks(0, &[]);
        assert_eq!(worst_status(&report.checks), CheckStatus::Fail);
        assert_eq!(report.checks[0].code, CheckCode::MatchingImages);
    }

    #[test]
    fn geometry_helpers() {
        assert!((axis_difference_deg(350.0, 10.0) - 20.0).abs() < 1e-9);
        assert!((axis_difference_deg(0.0, 180.0)).abs() < 1e-9);
        assert!((axis_difference_deg(0.0, 90.0) - 90.0).abs() < 1e-9);
        let north = bearing_deg((0.0, 0.0), (0.001, 0.0));
        let east = bearing_deg((0.0, 0.0), (0.0, 0.001));
        assert!(north.abs() < 1e-6 && (east - 90.0).abs() < 1e-6);
        assert_eq!(median(vec![3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(vec![]), None);
    }
}
