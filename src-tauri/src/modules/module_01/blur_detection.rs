//! Blur Detection (Module 1.5): Laplacian-variance sharpness scoring,
//! classified relative to the flight session an image belongs to.
//!
//! Operates on decoded images and scores. The background task handles file
//! reads and decoding. `compute_blur_score` applies a 3x3 Laplacian to a
//! grayscale buffer and computes the variance of the response.
//!
//! # Why only downscale, never upscale
//!
//! Interpolating a small source up to `BLUR_SCORE_LONG_EDGE_PX` smooths
//! away exactly the high-frequency edges the Laplacian measures, so an
//! upscaled image scores as falsely blurry regardless of its real
//! sharpness. Small JPEGs hit this. A source already below the cap is
//! therefore left unscored (`None`) rather than upscaled into a misleading
//! number.
//!
//! # DNG is never decoded here
//!
//! The background task scores JPEGs. A DNG's score is either mirrored
//! from its paired JPEG sibling during session blur finalization
//! (`super::orm::SessionStore::finalize_blur_session`) or, for a standalone
//! DNG with no sibling, left absent entirely — see
//! `super::orm::SessionStore::standalone_dng_count`, which reports the skip
//! to the background-task UI.
//!
//! # Why session-relative, not a single global threshold
//!
//! Laplacian variance alone can't tell a sharp, low-texture aerial photo
//! (farmland, open water) from a genuinely blurry one — both have few sharp
//! edges. But images from the same flight session share similar terrain and
//! altitude, so comparing a score against the mean/stddev of its own
//! session's other scores (`classify_blur`) is a self-calibrating
//! baseline. `HARD_FLOOR_BLUR_SCORE` only steps in before that baseline
//! exists (a session's first few images) — once there's enough of a
//! baseline to compare against, the floor is not consulted, specifically so
//! it cannot override the relative check for a low-texture-but-sharp
//! session. See `HARD_FLOOR_BLUR_SCORE`'s own docs for the trade-off that
//! accepts.
//!
//! # Why classification is a whole-session pass, not per-image at insert time
//!
//! A background worker scores each queued JPEG once. After scoring,
//! `SessionStore::finalize_blur_session` reclassifies the flags
//! from the session's current scores so import order cannot affect them.

use image::GrayImage;

/// Long edge (px) images are downscaled to before scoring, so raw variance
/// is comparable across source resolutions. Sources smaller than this are
/// not scored at all: upscaling smooths away the edges the score measures.
pub(crate) const BLUR_SCORE_LONG_EDGE_PX: u32 = 1280;

/// Fallback floor used only when a session has no meaningful baseline yet
/// (fewer than [`MIN_SESSION_SAMPLE_FOR_RELATIVE`] other scored images, or a
/// degenerate zero-stddev baseline) — see `classify_blur`. Once a baseline
/// exists, this is *not* consulted: a low-texture session (farmland, open
/// water) can have every genuine score sit below this value while being
/// mutually consistent (no real outlier), and applying an absolute floor on
/// top of the relative check would flag every image in exactly the session
/// the relative design exists to get right. The trade-off this accepts: a
/// whole session that is uniformly, catastrophically blurry (e.g. a fogged
/// lens for an entire flight) has no internal outlier to compare against and
/// will not be flagged once it clears the minimum sample size — a session
/// cannot tell "uniformly blurry" from "uniformly sharp but low-texture"
/// from score statistics alone. Not independently calibrated per format:
/// the same floor applies to JPEG and DNG-preview scores alike. Tune against
/// real sample flight sessions, not a generic value — this is the value
/// below which even a few early images of any session should be flagged.
pub(crate) const HARD_FLOOR_BLUR_SCORE: f64 = 20.0;

/// How many standard deviations below its session's mean a score must fall
/// to be classified as a relative outlier (blurry). More negative is
/// stricter (fewer images flagged).
pub(crate) const BLUR_Z_THRESHOLD: f64 = -1.5;

/// Minimum number of *other* scored images in the session (excluding the one
/// being classified — see `classify_blur`) before relative (z-score)
/// classification applies. Below this, only the hard floor applies: a
/// mean/stddev computed from too few points is not a meaningful baseline.
pub(crate) const MIN_SESSION_SAMPLE_FOR_RELATIVE: usize = 5;

/// Laplacian-variance sharpness score. Higher means sharper (more and/or
/// stronger edges); lower means blurrier.
///
/// The response is the sum of the four neighbouring pixel values minus four
/// times the centre pixel. The score is the population variance of those
/// signed responses. See OpenCV's Laplacian-based focus measure.
/// <https://opencv.org/blog/autofocus-using-opencv-a-comparative-study-of-focus-measures-for-sharpness-assessment/>
///
/// Edge pixels are handled by clamping the 3x3 window to the image bounds
/// (nearest-neighbour extension), so every pixel — including the border —
/// contributes one response value.
///
/// # Purity
///
/// Pure, total (never fails).
///
/// Accumulates mean/variance in one pass with [`Welford`] rather than
/// materialising a `width * height`-element `Vec<f64>` of responses and
/// sweeping it twice (once for the mean, once for the sum of squares) — for
/// a 1280x960 buffer that Vec alone is ~10MB, paid per scored image.
/// Interior pixels (whose 3x3 window is always in bounds) are read by
/// direct, unclamped indexing into the raw buffer; only the border actually
/// needs the clamped lookup, since its window can run off the edge.
pub(crate) fn compute_blur_score(gray: &GrayImage) -> f64 {
    match gray.dimensions() {
        (0, _) | (_, 0) => 0.0,
        (width, height) => {
            let buf = gray.as_raw();
            let w = width as usize;
            let h = height as usize;

            // Clamped lookup for the border, where a neighbour can run off the edge.
            let pixel = |x: i64, y: i64| -> f64 {
                let x = x.clamp(0, i64::from(width) - 1) as usize;
                let y = y.clamp(0, i64::from(height) - 1) as usize;
                f64::from(buf[y * w + x])
            };
            // Standard 3x3 Laplacian kernel: [[0,1,0],[1,-4,1],[0,1,0]].
            let laplacian_at = |x: i64, y: i64| -> f64 {
                pixel(x, y - 1) + pixel(x, y + 1) + pixel(x - 1, y) + pixel(x + 1, y)
                    - 4.0 * pixel(x, y)
            };

            // The interior can index the raw buffer directly, without clamping.
            let interior = (1..h.saturating_sub(1)).flat_map(|y| {
                let row = y * w;
                (1..w.saturating_sub(1)).map(move |x| {
                    f64::from(buf[row - w + x])
                        + f64::from(buf[row + w + x])
                        + f64::from(buf[row + x - 1])
                        + f64::from(buf[row + x + 1])
                        - 4.0 * f64::from(buf[row + x])
                })
            });

            // Visit each border pixel once, including on single-row or single-column images.
            let horizontal_edges = (0..i64::from(width)).flat_map(|x| {
                let top = laplacian_at(x, 0);
                let bottom = (height > 1).then(|| laplacian_at(x, i64::from(height) - 1));
                std::iter::once(top).chain(bottom)
            });
            let vertical_edges = (1..i64::from(height) - 1).flat_map(|y| {
                let left = laplacian_at(0, y);
                let right = (width > 1).then(|| laplacian_at(i64::from(width) - 1, y));
                std::iter::once(left).chain(right)
            });

            interior
                .chain(horizontal_edges)
                .chain(vertical_edges)
                .fold(Welford::default(), Welford::with_sample)
                .population_variance()
        }
    }
}

/// Welford's one-pass variance updates the mean for each sample and adds
/// `(value - old_mean) * (value - new_mean)` to the corrected sum of squares.
/// <https://doi.org/10.1080/00401706.1962.10490022>
#[derive(Default)]
struct Welford {
    count: u64,
    mean: f64,
    m2: f64,
}

impl Welford {
    fn with_sample(self, value: f64) -> Self {
        let count = self.count + 1;
        let delta = value - self.mean;
        let mean = self.mean + delta / count as f64;
        let m2 = self.m2 + delta * (value - mean);
        Self { count, mean, m2 }
    }

    /// Population variance (divide by `n`, matching the old two-pass
    /// `variance` helper this replaces). `0.0` for fewer than 2 samples.
    fn population_variance(&self) -> f64 {
        match self.count {
            0 | 1 => 0.0,
            count => self.m2 / count as f64,
        }
    }
}

/// Quality results of one decoded copy.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ImageScores {
    pub blur: Option<f64>,
    /// See [`super::exposure_detection::classify_exposure`].
    pub exposure: Option<&'static str>,
}

/// Computes quality scores from decoded pixels.
pub(super) fn score_decoded_image(decoded: &image::DynamicImage) -> ImageScores {
    let exposure = super::exposure_detection::classify_exposure(&decoded.to_luma8());
    let blur = meets_scoring_size(decoded.width(), decoded.height()).then(|| {
        let resized = decoded.resize(
            BLUR_SCORE_LONG_EDGE_PX,
            BLUR_SCORE_LONG_EDGE_PX,
            image::imageops::FilterType::Triangle,
        );
        compute_blur_score(&resized.to_luma8())
    });
    ImageScores { blur, exposure }
}

/// Whether a decoded image's long edge is already at or above
/// `BLUR_SCORE_LONG_EDGE_PX`, i.e. scoring it only ever downscales.
///
/// # Purity
///
/// Pure, total.
fn meets_scoring_size(width: u32, height: u32) -> bool {
    width.max(height) >= BLUR_SCORE_LONG_EDGE_PX
}

/// Mean/stddev/count of a set of blur scores, used as a session's relative
/// baseline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SessionBlurStats {
    pub mean: f64,
    pub stddev: f64,
    pub sample_count: usize,
}

/// Leave-one-out baseline stats for every element of `scores`: for index
/// `i` of the returned `Vec`, the mean/population-stddev/count of every
/// *other* element of `scores` (`scores[i]` itself excluded) — see
/// `classify_blur` for why the candidate must be excluded from its own
/// baseline.
///
/// One running sum and sum-of-squares over shifted scores gives every element's
/// leave-one-out mean/variance algebraically in O(1) each, so the whole
/// function is O(n) — unlike recomputing a fresh mean/variance over a
/// freshly collected "every other element" slice per index, which is
/// O(n²). That used to cost ~368ms for a 3000-score session in a debug
/// build of session blur reclassification, run under
/// `SessionStore`'s write lock on every import.
///
/// Centre the scores before summing to reduce cancellation when large scores
/// are close together. Remove the candidate's contribution from both sums,
/// then compute the population variance as `mean(x²) - mean(x)²` for the
/// remaining centred scores. See Chan, Golub and LeVeque (1983) on shifted data.
/// <https://doi.org/10.1080/00031305.1983.10483115>
///
/// # Purity
///
/// Pure, total (never fails).
pub(crate) fn leave_one_out_stats(scores: &[f64]) -> Vec<SessionBlurStats> {
    match scores.len() {
        0 => Vec::new(),
        1 => vec![SessionBlurStats {
            mean: 0.0,
            stddev: 0.0,
            sample_count: 0,
        }],
        len => {
            let shift = scores.iter().sum::<f64>() / len as f64;
            let (sum_shifted, sum_sq_shifted) =
                scores.iter().fold((0.0, 0.0), |(sum, sum_sq), score| {
                    let delta = score - shift;
                    (sum + delta, sum_sq + delta * delta)
                });

            let other_count = len - 1;
            let divisor = other_count as f64;
            scores
                .iter()
                .map(|score| {
                    let delta = score - shift;
                    let mean_shifted = (sum_shifted - delta) / divisor;
                    let variance = ((sum_sq_shifted - delta * delta) / divisor
                        - mean_shifted * mean_shifted)
                        .max(0.0);
                    SessionBlurStats {
                        mean: mean_shifted + shift,
                        stddev: variance.sqrt(),
                        sample_count: other_count,
                    }
                })
                .collect()
        }
    }
}

/// Classifies one raw score as blurry, given its session's baseline stats.
///
/// `stats` must be built from the *other* scored images in the session,
/// excluding `raw_score` itself — see
/// `SessionStore::finalize_blur_session`, which computes this
/// leave-one-out baseline for every row. Including the candidate in its own
/// mean and standard deviation pulls its z-score toward zero and can hide
/// outliers in small sessions. The NIST handbook explains this limitation
/// for z-scores using the sample standard deviation.
/// <https://itl.nist.gov/div898/handbook/eda/section3/eda35h.htm>
///
/// With fewer than [`MIN_SESSION_SAMPLE_FOR_RELATIVE`] other samples or a
/// near-zero stddev (relative to the mean — catches floating-point rounding
/// noise on near-identical scores, not just an exact `0.0`), there is no
/// meaningful baseline yet, so classification falls back to `hard_floor`
/// alone. Once a baseline exists, `hard_floor` is
/// *not* consulted — only a z-score below `z_threshold` standard deviations
/// under the session mean counts as blurry. See `HARD_FLOOR_BLUR_SCORE`
/// for why the floor must not override the relative check once there is a
/// baseline to compare against.
///
/// # Purity
///
/// Pure, total.
/// Rule selected for judging a single image's blur score against its session.
#[derive(Debug, Clone, Copy, PartialEq)]
enum ClassificationRule {
    /// No reliable session baseline yet: compare directly against `hard_floor`.
    HardFloor(f64),
    /// Reliable baseline available: compare the score's z-score to `threshold`.
    RelativeZScore {
        mean: f64,
        stddev: f64,
        threshold: f64,
    },
}

impl ClassificationRule {
    fn for_baseline(stats: &SessionBlurStats, hard_floor: f64, z_threshold: f64) -> Self {
        if stats.sample_count < MIN_SESSION_SAMPLE_FOR_RELATIVE
            || stats.stddev <= stats.mean.abs() * 1e-9
        {
            Self::HardFloor(hard_floor)
        } else {
            Self::RelativeZScore {
                mean: stats.mean,
                stddev: stats.stddev,
                threshold: z_threshold,
            }
        }
    }

    fn is_blurry(self, raw_score: f64) -> bool {
        match self {
            Self::HardFloor(floor) => raw_score < floor,
            Self::RelativeZScore {
                mean,
                stddev,
                threshold,
            } => (raw_score - mean) / stddev < threshold,
        }
    }
}

pub(crate) fn classify_blur(
    raw_score: f64,
    stats: &SessionBlurStats,
    hard_floor: f64,
    z_threshold: f64,
) -> bool {
    ClassificationRule::for_baseline(stats, hard_floor, z_threshold).is_blurry(raw_score)
}

/// Classifies `score` against already-computed baseline stats with the
/// module's thresholds. Thin wrapper around `classify_blur` for callers
/// that already have a [`SessionBlurStats`] on hand — the session-wide
/// reclassification pass in
/// `orm::blur_queue` derives its
/// leave-one-out stats algebraically from a running sum/sum-of-squares
/// rather than collecting a baseline `Vec` per row, so it has no slice to
/// pass to a batch statistics function.
///
/// # Purity
///
/// Pure, total.
pub(crate) fn classify_with_stats(score: f64, stats: &SessionBlurStats) -> bool {
    classify_blur(score, stats, HARD_FLOOR_BLUR_SCORE, BLUR_Z_THRESHOLD)
}

#[cfg(test)]
mod tests;
