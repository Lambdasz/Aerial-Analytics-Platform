//! Blur Detection (Module 1.5): Laplacian-variance sharpness scoring,
//! classified relative to the flight session an image belongs to.
//!
//! `compute_blur_score` is pure: a 3x3 Laplacian convolution over a
//! grayscale buffer, followed by the variance of the response. Scoring a
//! file end-to-end (`blur_score_for_copy`) downscales first (never
//! upscales — see below) so the score is comparable across source
//! resolutions, and never fails its caller — a corrupt or undecodable file
//! simply yields `None`, the same fallback philosophy
//! `super::import_io::metadata_from_copy` uses for EXIF extraction
//! failures.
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
//! Only JPEGs reach `blur_score_for_copy`: no raw decoder exists in this
//! codebase, so a DNG's score is either mirrored from its paired JPEG
//! sibling (`SessionStore::finalize_session`) or, for a
//! standalone DNG with no sibling, left absent entirely — see
//! `SessionStore::finalize_session` and
//! `super::blur_queue::standalone_dng_count`, which reports the skip to
//! the background-task UI.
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
//! `SessionStore::finalize_session` derives the flags
//! from the session's current scores so import order cannot affect them.

use std::path::Path;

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
    let (width, height) = gray.dimensions();
    if width == 0 || height == 0 {
        return 0.0;
    }
    let buf = gray.as_raw();
    let w = width as usize;
    let h = height as usize;

    // Clamped lookup for the border, where a neighbour can run off the edge.
    let pixel = |x: i64, y: i64| -> f64 {
        let x = x.clamp(0, width as i64 - 1) as usize;
        let y = y.clamp(0, height as i64 - 1) as usize;
        f64::from(buf[y * w + x])
    };
    // Standard 3x3 Laplacian kernel: [[0,1,0],[1,-4,1],[0,1,0]].
    let laplacian_at = |x: i64, y: i64| -> f64 {
        pixel(x, y - 1) + pixel(x, y + 1) + pixel(x - 1, y) + pixel(x + 1, y) - 4.0 * pixel(x, y)
    };

    let mut stats = Welford::default();

    // Interior: every neighbour is in bounds, so index the raw buffer
    // directly instead of going through the clamped closure above.
    if w >= 3 && h >= 3 {
        for y in 1..h - 1 {
            let row = y * w;
            for x in 1..w - 1 {
                let response = f64::from(buf[row - w + x])
                    + f64::from(buf[row + w + x])
                    + f64::from(buf[row + x - 1])
                    + f64::from(buf[row + x + 1])
                    - 4.0 * f64::from(buf[row + x]);
                stats.push(response);
            }
        }
    }

    // Border: top and bottom rows in full, then the left/right columns of
    // whatever rows weren't already covered by those two.
    for x in 0..width as i64 {
        stats.push(laplacian_at(x, 0));
        if height > 1 {
            stats.push(laplacian_at(x, height as i64 - 1));
        }
    }
    if height > 2 {
        for y in 1..height as i64 - 1 {
            stats.push(laplacian_at(0, y));
            if width > 1 {
                stats.push(laplacian_at(width as i64 - 1, y));
            }
        }
    }

    stats.population_variance()
}

/// One-pass mean/variance accumulator (Welford's algorithm), so scoring an
/// image never materialises a per-pixel buffer of intermediate values.
#[derive(Default)]
struct Welford {
    count: u64,
    mean: f64,
    m2: f64,
}

impl Welford {
    fn push(&mut self, value: f64) {
        self.count += 1;
        let delta = value - self.mean;
        self.mean += delta / self.count as f64;
        let delta2 = value - self.mean;
        self.m2 += delta * delta2;
    }

    /// Population variance (divide by `n`, matching the old two-pass
    /// `variance` helper this replaces). `0.0` for fewer than 2 samples.
    fn population_variance(&self) -> f64 {
        if self.count < 2 {
            0.0
        } else {
            self.m2 / self.count as f64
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

/// Reads, decodes, and scores one imported JPEG copy, downscaling first when
/// the source is larger than `BLUR_SCORE_LONG_EDGE_PX`.
///
/// Never fails its caller: any read or decode error is logged and yields
/// `None` so import always proceeds.
///
/// A source whose long edge is already below the cap is left unscored
/// (`None`) rather than upscaled — see the module-level "why only
/// downscale" note.
///
/// # Purity
///
/// Impure — reads a file from disk.
pub(crate) fn blur_score_for_copy(path: &Path) -> ImageScores {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!("warning: could not read '{name}' for blur scoring: {err}");
            return ImageScores::default();
        }
    };
    let decoded = match image::load_from_memory(&bytes) {
        Ok(decoded) => decoded,
        Err(err) => {
            // `load_from_memory` was never given a path, so `err` cannot
            // carry one — safe to log as-is.
            eprintln!("warning: could not decode '{name}' for blur scoring: {err}");
            return ImageScores::default();
        }
    };
    // Exposure needs no minimum size, unlike blur.
    let exposure = super::exposure_detection::classify_exposure(&decoded.to_luma8());
    if !meets_scoring_size(decoded.width(), decoded.height()) {
        return ImageScores {
            blur: None,
            exposure,
        };
    }
    let resized = decoded.resize(
        BLUR_SCORE_LONG_EDGE_PX,
        BLUR_SCORE_LONG_EDGE_PX,
        image::imageops::FilterType::Triangle,
    );
    ImageScores {
        blur: Some(compute_blur_score(&resized.to_luma8())),
        exposure,
    }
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
    /// Mean sharpness score.
    pub mean: f64,
    /// Standard deviation of the sharpness scores.
    pub stddev: f64,
    /// Number of images measured.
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
/// build of `SessionStore::finalize_session`, run under
/// its write lock on every import.
///
/// The shifted-data technique (subtracting the overall mean before summing)
/// keeps intermediate values near zero and eliminates catastrophic cancellation
/// when scores are large and mutually close.
///
/// # Purity
///
/// Pure, total (never fails).
pub(crate) fn leave_one_out_stats(scores: &[f64]) -> Vec<SessionBlurStats> {
    if scores.is_empty() {
        return Vec::new();
    }
    let shift = scores.iter().sum::<f64>() / scores.len() as f64;
    let (count, sum_shifted, sum_sq_shifted) =
        scores
            .iter()
            .fold((0f64, 0f64, 0f64), |(n, sum, sum_sq), score| {
                let delta = score - shift;
                (n + 1.0, sum + delta, sum_sq + delta * delta)
            });
    scores
        .iter()
        .map(|score| {
            let others_count = count - 1.0;
            if others_count < 1.0 {
                // No other scored image to compare against.
                SessionBlurStats {
                    mean: 0.0,
                    stddev: 0.0,
                    sample_count: 0,
                }
            } else {
                let delta = score - shift;
                let mean_shifted = (sum_shifted - delta) / others_count;
                let variance = ((sum_sq_shifted - delta * delta) / others_count
                    - mean_shifted * mean_shifted)
                    .max(0.0);
                SessionBlurStats {
                    mean: mean_shifted + shift,
                    stddev: variance.sqrt(),
                    sample_count: others_count as usize,
                }
            }
        })
        .collect()
}

/// Classifies one raw score as blurry, given its session's baseline stats.
///
/// `stats` must be built from the *other* scored images in the session,
/// excluding `raw_score` itself — see
/// `SessionStore::finalize_session`, which computes this
/// leave-one-out baseline for every row. Folding the candidate into its own
/// mean/stddev caps how far its z-score can ever
/// read (a population stddev including the point bounds `|z|` at
/// `(n-1)/sqrt(n)`), which quietly under-flags real outliers in small
/// sessions.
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
pub(crate) fn classify_blur(
    raw_score: f64,
    stats: &SessionBlurStats,
    hard_floor: f64,
    z_threshold: f64,
) -> bool {
    if stats.sample_count < MIN_SESSION_SAMPLE_FOR_RELATIVE
        || stats.stddev <= stats.mean.abs() * 1e-9
    {
        // No meaningful baseline yet: the absolute floor is the only signal
        // available.
        return raw_score < hard_floor;
    }
    (raw_score - stats.mean) / stats.stddev < z_threshold
}

/// Classifies `score` against already-computed baseline stats with the
/// module's thresholds. Thin wrapper around `classify_blur` for callers
/// that already have a [`SessionBlurStats`] on hand — the session-wide
/// reclassification pass in
/// `SessionStore::finalize_session` derives its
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
