#![allow(dead_code)]

//! Pure observation domain models, EXIF adapter, date grouping, and sequential iterators.

use std::collections::BTreeMap;

use chrono::{NaiveDate, NaiveDateTime};
use serde::Serialize;
use uuid::Uuid;

use crate::models::Image;
use crate::modules::module_10::errors::TemporalChangeError;

/// Why an image was left out of temporal analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservationSkipReason {
    /// The image has no capture time.
    MissingCaptureTime,
    /// The image cannot be analysed (for example a DNG without a JPEG sibling).
    NotAnalysisReady,
}

/// An image that could not become an observation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedImage {
    /// Id of the skipped image.
    pub image_id: Uuid,
    /// Path of the skipped image.
    pub file_path: String,
    /// Why it was skipped.
    pub reason: ObservationSkipReason,
}

/// Partitioned mapping of a session's stored images into usable observations and skipped entries.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservationCollection {
    /// Images that can be analysed, ordered by capture time.
    pub observations: Vec<ImageObservation>,
    /// Images left out, with the reason.
    pub skipped: Vec<SkippedImage>,
}

/// Spatial comparability assessment between two geotagged aerial observations.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SpatialComparability {
    /// Both images have positions and lie close enough to compare.
    Comparable {
        /// Distance between the two camera positions, in metres.
        #[serde(rename = "distanceM")]
        distance_m: f64,
    },
    /// Both images have positions but lie too far apart.
    Disjoint {
        /// Distance between the two camera positions, in metres.
        #[serde(rename = "distanceM")]
        distance_m: f64,
    },
    /// At least one image has no position, so the overlap cannot be checked.
    Unverified,
}

/// Pure recursive builder of consecutive pairs `(t_0, t_1), (t_1, t_2), ...`.
pub fn consecutive_pairs<T: Clone>(items: &[T]) -> Vec<(T, T)> {
    match items {
        [first, second, ..] => std::iter::once((first.clone(), second.clone()))
            .chain(consecutive_pairs(&items[1..]))
            .collect(),
        _ => Vec::new(),
    }
}

/// Zero-copy custom iterator yielding borrowed consecutive pairs `(&T, &T)`.
pub struct ConsecutiveWindowIter<'a, T> {
    remaining: &'a [T],
}

impl<'a, T> Iterator for ConsecutiveWindowIter<'a, T> {
    type Item = (&'a T, &'a T);

    fn next(&mut self) -> Option<Self::Item> {
        match self.remaining {
            [first, second, ..] => {
                self.remaining = &self.remaining[1..];
                Some((first, second))
            }
            _ => None,
        }
    }
}

/// Creates a [`ConsecutiveWindowIter`] over a chronological slice. Pure.
pub fn consecutive_windows<T>(items: &[T]) -> ConsecutiveWindowIter<'_, T> {
    ConsecutiveWindowIter { remaining: items }
}

/// Computes great-circle distance in metres between two WGS84 coordinates (Haversine). Pure.
pub fn haversine_distance_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    const EARTH_RADIUS_M: f64 = 6_371_000.0;
    let d_lat = (lat2 - lat1).to_radians();
    let d_lon = (lon2 - lon1).to_radians();
    let r_lat1 = lat1.to_radians();
    let r_lat2 = lat2.to_radians();

    let a = (d_lat / 2.0).sin().powi(2) + r_lat1.cos() * r_lat2.cos() * (d_lon / 2.0).sin().powi(2);
    let c = 2.0 * a.sqrt().clamp(0.0, 1.0).asin();
    ((EARTH_RADIUS_M * c) * 100.0).round_ties_even() / 100.0
}

/// Evaluates whether two observations refer to a comparable geographic area. Pure.
pub fn assess_spatial_comparability(
    before: &ImageObservation,
    after: &ImageObservation,
    max_distance_m: f64,
) -> SpatialComparability {
    match (
        before.latitude.zip(before.longitude),
        after.latitude.zip(after.longitude),
    ) {
        (Some((lat1, lon1)), Some((lat2, lon2))) => {
            let distance_m = haversine_distance_m(lat1, lon1, lat2, lon2);
            if distance_m <= max_distance_m {
                SpatialComparability::Comparable { distance_m }
            } else {
                SpatialComparability::Disjoint { distance_m }
            }
        }
        _ => SpatialComparability::Unverified,
    }
}

/// One aerial observation: a stored image plus the metadata Module 10 needs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageObservation {
    /// Image id.
    pub image_id: Uuid,
    /// Path of the image.
    pub file_path: String,
    /// Capture time.
    pub captured_at: NaiveDateTime,
    /// Latitude in decimal degrees, if known.
    pub latitude: Option<f64>,
    /// Longitude in decimal degrees, if known.
    pub longitude: Option<f64>,
    /// Altitude in metres, if known.
    pub altitude_m: Option<f64>,
    /// Width in pixels, if known.
    pub width: Option<u32>,
    /// Height in pixels, if known.
    pub height: Option<u32>,
    /// Module 1's ground sample distance (m/px); the footprint uses it
    /// before the assumed field of view.
    pub gsd_m: Option<f64>,
    /// Module 1's camera heading, degrees clockwise from north: the footprint
    /// is turned by it.
    pub heading_deg: Option<f64>,
    /// The north-up footprint `[min_lon, min_lat, max_lon, max_lat]` from
    /// [`aap_geo::photo_bounds`], kept in step by every builder below so the
    /// frontend draws the box the backend analyses.
    pub footprint_bounds: Option<[f64; 4]>,
}

impl ImageObservation {
    /// Creates an observation without position or size metadata.
    pub fn new(image_id: Uuid, file_path: impl Into<String>, captured_at: NaiveDateTime) -> Self {
        Self {
            image_id,
            file_path: file_path.into(),
            captured_at,
            latitude: None,
            longitude: None,
            altitude_m: None,
            width: None,
            height: None,
            gsd_m: None,
            heading_deg: None,
            footprint_bounds: None,
        }
    }

    /// What [`aap_geo::photo_bounds`] needs from this observation. Pure.
    pub fn footprint_input(&self) -> aap_geo::FootprintInput {
        aap_geo::FootprintInput {
            lat: self.latitude,
            lon: self.longitude,
            width_px: self.width,
            height_px: self.height,
            gsd_m: self.gsd_m,
            altitude_m: self.altitude_m,
        }
    }

    /// Recomputes [`Self::footprint_bounds`] after a field it reads changed.
    fn with_footprint(self) -> Self {
        let footprint_bounds = aap_geo::photo_bounds(&self.footprint_input());
        Self {
            footprint_bounds,
            ..self
        }
    }

    /// Attaches Module 1's camera heading.
    pub fn with_heading(self, heading_deg: Option<f64>) -> Self {
        Self {
            heading_deg,
            ..self
        }
    }

    /// Attaches Module 1's per-image GSD.
    pub fn with_gsd(self, gsd_m: Option<f64>) -> Self {
        Self { gsd_m, ..self }.with_footprint()
    }

    /// Adds position, altitude and size metadata.
    pub fn with_metadata(
        self,
        latitude: Option<f64>,
        longitude: Option<f64>,
        altitude_m: Option<f64>,
        width: Option<u32>,
        height: Option<u32>,
    ) -> Self {
        Self {
            latitude,
            longitude,
            altitude_m,
            width,
            height,
            ..self
        }
        .with_footprint()
    }

    /// Calendar date of the capture.
    pub fn acquisition_date(&self) -> NaiveDate {
        self.captured_at.date()
    }

    /// Whether both latitude and longitude are known.
    pub fn has_location(&self) -> bool {
        self.latitude.is_some() && self.longitude.is_some()
    }
}

/// Converts one stored Module 1.4 [`Image`] into an [`ImageObservation`]. Pure.
pub fn observation_from_image(image: &Image) -> Result<ImageObservation, ObservationSkipReason> {
    if image.analysis_ready == Some(false) {
        return Err(ObservationSkipReason::NotAnalysisReady);
    }

    let captured_at = image
        .captured_at
        .ok_or(ObservationSkipReason::MissingCaptureTime)?;

    Ok(
        ImageObservation::new(image.id, image.file_path.clone(), captured_at)
            .with_metadata(
                image.location_lat,
                image.location_lon,
                // Height above take-off when recorded; sea-level GPS altitude
                // is only a fallback.
                image.relative_altitude_m.or(image.gps_altitude_m),
                image.width,
                image.height,
            )
            .with_gsd(image.gsd_m)
            .with_heading(image.heading_deg),
    )
}

/// Converts stored images into an [`ObservationCollection`] deterministically. Pure.
pub fn observations_from_images(images: &[Image]) -> ObservationCollection {
    let observations: Vec<ImageObservation> = images
        .iter()
        .filter_map(|image| observation_from_image(image).ok())
        .map(|obs| ((obs.captured_at, obs.image_id), obs))
        .collect::<BTreeMap<_, _>>()
        .into_values()
        .collect();

    let skipped: Vec<SkippedImage> = images
        .iter()
        .filter_map(|image| {
            let reason = observation_from_image(image).err()?;
            Some((
                (image.file_path.clone(), image.id),
                SkippedImage {
                    image_id: image.id,
                    file_path: image.file_path.clone(),
                    reason,
                },
            ))
        })
        .collect::<BTreeMap<_, _>>()
        .into_values()
        .collect();

    ObservationCollection {
        observations,
        skipped,
    }
}

/// All observations acquired on one calendar day.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObservationPeriod {
    /// Capture date shared by the observations.
    pub date: NaiveDate,
    /// Observations taken on that date.
    pub observations: Vec<ImageObservation>,
}

/// 10.1 Multi-Date Image Management: groups observations chronologically by calendar date. Pure.
pub fn group_by_acquisition_date(observations: &[ImageObservation]) -> Vec<ObservationPeriod> {
    let ordered: Vec<ImageObservation> = observations
        .iter()
        .map(|obs| ((obs.captured_at, obs.image_id), obs.clone()))
        .collect::<BTreeMap<_, _>>()
        .into_values()
        .collect();

    let dates: std::collections::BTreeSet<NaiveDate> = ordered
        .iter()
        .map(ImageObservation::acquisition_date)
        .collect();

    dates
        .into_iter()
        .map(|date| ObservationPeriod {
            date,
            observations: ordered
                .iter()
                .filter(|obs| obs.acquisition_date() == date)
                .cloned()
                .collect(),
        })
        .collect()
}

/// Result of a 10.2 before-and-after comparison.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BeforeAfterComparison {
    /// The earlier observation.
    pub before: ImageObservation,
    /// The later observation.
    pub after: ImageObservation,
    /// Days between the two observations.
    pub interval_days: i64,
}

/// 10.2 Validates strict chronological order and computes interval days. Pure.
pub fn compare_before_after(
    before: ImageObservation,
    after: ImageObservation,
) -> Result<BeforeAfterComparison, TemporalChangeError> {
    if after.captured_at <= before.captured_at {
        return Err(TemporalChangeError::NonChronologicalPeriods {
            before: before.captured_at,
            after: after.captured_at,
        });
    }

    Ok(BeforeAfterComparison {
        interval_days: (after.acquisition_date() - before.acquisition_date()).num_days(),
        before,
        after,
    })
}

/// 10.2 Convenience wrapper selecting the two most recent observation dates in a session. Pure.
pub fn latest_before_after(
    observations: &[ImageObservation],
) -> Result<BeforeAfterComparison, TemporalChangeError> {
    if observations.is_empty() {
        return Err(TemporalChangeError::EmptyObservations);
    }

    let periods = group_by_acquisition_date(observations);
    if periods.len() < 2 {
        return Err(TemporalChangeError::InsufficientPeriods {
            found: periods.len(),
        });
    }

    let latest_of = |period: &ObservationPeriod| {
        period
            .observations
            .iter()
            .max_by(|left, right| left.captured_at.cmp(&right.captured_at))
            .cloned()
    };

    let mut recent = periods.iter().rev();
    let after = recent.next().and_then(latest_of);
    let before = recent.next().and_then(latest_of);

    match (before, after) {
        (Some(before), Some(after)) => compare_before_after(before, after),
        _ => Err(TemporalChangeError::EmptyObservations),
    }
}

/// Compares every consecutive pair of chronological observation periods. Pure.
pub fn compare_observation_sequence(
    periods: &[ObservationPeriod],
) -> Result<Vec<BeforeAfterComparison>, TemporalChangeError> {
    if periods.is_empty() {
        return Err(TemporalChangeError::EmptyObservations);
    }
    if periods.len() < 2 {
        return Err(TemporalChangeError::InsufficientPeriods {
            found: periods.len(),
        });
    }

    let latest_in = |period: &ObservationPeriod| {
        period
            .observations
            .iter()
            .max_by(|left, right| left.captured_at.cmp(&right.captured_at))
            .cloned()
            .ok_or(TemporalChangeError::EmptyObservations)
    };

    consecutive_windows(periods)
        .map(|(earlier, later)| compare_before_after(latest_in(earlier)?, latest_in(later)?))
        .collect()
}
