use super::*;

fn checkerboard(size: u32) -> GrayImage {
    GrayImage::from_fn(size, size, |x, y| {
        if (x / 2 + y / 2) % 2 == 0 {
            image::Luma([0])
        } else {
            image::Luma([255])
        }
    })
}

fn uniform(size: u32, value: u8) -> GrayImage {
    GrayImage::from_pixel(size, size, image::Luma([value]))
}

#[test]
fn sharp_checkerboard_scores_higher_than_uniform_fill() {
    let sharp = compute_blur_score(&checkerboard(32));
    let blurred = compute_blur_score(&uniform(32, 128));
    assert!(
        sharp > blurred,
        "sharp={sharp} should exceed blurred={blurred}"
    );
    assert_eq!(blurred, 0.0, "a flat image has zero Laplacian response");
}

/// Reference (intentionally naive) re-implementation of the original
/// two-pass, per-pixel-`Vec` algorithm, to pin the refactored one-pass
/// [`Welford`] version to the same numbers.
fn brute_force_blur_score(gray: &GrayImage) -> f64 {
    let (width, height) = gray.dimensions();
    if width == 0 || height == 0 {
        return 0.0;
    }
    let pixel = |x: i64, y: i64| -> f64 {
        let x = x.clamp(0, width as i64 - 1) as u32;
        let y = y.clamp(0, height as i64 - 1) as u32;
        f64::from(gray.get_pixel(x, y).0[0])
    };
    let mut responses = Vec::new();
    for y in 0..height as i64 {
        for x in 0..width as i64 {
            responses.push(
                pixel(x, y - 1) + pixel(x, y + 1) + pixel(x - 1, y) + pixel(x + 1, y)
                    - 4.0 * pixel(x, y),
            );
        }
    }
    if responses.len() < 2 {
        return 0.0;
    }
    let mean = responses.iter().sum::<f64>() / responses.len() as f64;
    responses.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / responses.len() as f64
}

#[test]
fn compute_blur_score_matches_brute_force_across_shapes() {
    // Non-uniform, non-symmetric gradients of various shapes, to
    // exercise every interior/border path in both implementations:
    // too-small-for-an-interior (1x1, 2x2, 1x5, 5x1), a shape with an
    // interior, and one right at a kernel-sized edge.
    for (w, h) in [(1, 1), (2, 2), (1, 5), (5, 1), (3, 3), (7, 5), (12, 9)] {
        let image = GrayImage::from_fn(w, h, |x, y| image::Luma([(x * 17 + y * 31) as u8]));
        let expected = brute_force_blur_score(&image);
        let actual = compute_blur_score(&image);
        assert!(
            (actual - expected).abs() < 1e-9,
            "{w}x{h}: actual={actual} expected={expected}"
        );
    }
}

#[test]
fn compute_blur_score_handles_degenerate_sizes() {
    assert_eq!(compute_blur_score(&GrayImage::new(0, 0)), 0.0);
    assert_eq!(compute_blur_score(&uniform(1, 200)), 0.0);
}

#[test]
fn leave_one_out_stats_empty_is_empty() {
    assert_eq!(leave_one_out_stats(&[]), vec![]);
}

#[test]
fn leave_one_out_stats_single_value_has_no_baseline() {
    // Nothing else to compare it against.
    assert_eq!(
        leave_one_out_stats(&[42.0]),
        vec![SessionBlurStats {
            mean: 0.0,
            stddev: 0.0,
            sample_count: 0,
        }]
    );
}

#[test]
fn leave_one_out_stats_known_values() {
    let stats = leave_one_out_stats(&[10.0, 20.0, 30.0]);
    assert_eq!(stats.len(), 3);
    // Index 0 (score 10.0) is judged against [20.0, 30.0].
    assert_eq!(stats[0].sample_count, 2);
    assert_eq!(stats[0].mean, 25.0);
    assert!((stats[0].stddev - 5.0).abs() < 1e-9);
    // Index 1 (score 20.0) is judged against [10.0, 30.0].
    assert_eq!(stats[1].mean, 20.0);
    assert!((stats[1].stddev - 10.0).abs() < 1e-9);
    // Index 2 (score 30.0) is judged against [10.0, 20.0].
    assert_eq!(stats[2].mean, 15.0);
    assert!((stats[2].stddev - 5.0).abs() < 1e-9);
}

/// Reference (intentionally naive) O(n²) re-implementation: for each
/// index, collects every *other* score into a fresh slice and computes
/// mean/stddev over it directly. Pins [`leave_one_out_stats`]'s O(n)
/// algebraic version to the same numbers.
fn brute_force_leave_one_out_stats(scores: &[f64]) -> Vec<SessionBlurStats> {
    scores
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let others: Vec<f64> = scores
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, s)| *s)
                .collect();
            let sample_count = others.len();
            if sample_count == 0 {
                return SessionBlurStats {
                    mean: 0.0,
                    stddev: 0.0,
                    sample_count: 0,
                };
            }
            let mean = others.iter().sum::<f64>() / sample_count as f64;
            let variance =
                others.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / sample_count as f64;
            SessionBlurStats {
                mean,
                stddev: variance.sqrt(),
                sample_count,
            }
        })
        .collect()
}

#[test]
fn leave_one_out_stats_matches_brute_force() {
    let cases: &[&[f64]] = &[
        &[],
        &[42.0],
        &[10.0, 20.0],
        &[10.0, 20.0, 30.0],
        &[100.0, 120.0, 80.0, 110.0, 90.0, 76.0],
        &[5.0, 5.0, 5.0, 5.0, 5.0],
    ];
    for scores in cases {
        let expected = brute_force_leave_one_out_stats(scores);
        let actual = leave_one_out_stats(scores);
        assert_eq!(actual.len(), expected.len(), "{scores:?}");
        for (a, e) in actual.iter().zip(expected.iter()) {
            assert!(
                (a.mean - e.mean).abs() < 1e-9,
                "{scores:?}: mean actual={a:?} expected={e:?}"
            );
            assert!(
                (a.stddev - e.stddev).abs() < 1e-9,
                "{scores:?}: stddev actual={a:?} expected={e:?}"
            );
            assert_eq!(a.sample_count, e.sample_count, "{scores:?}");
        }
    }
}

#[test]
fn classify_blur_extreme_outlier_is_blurry_via_z_score_not_the_floor() {
    // Far enough below the mean to be blurry on the z-score alone —
    // this is not testing the floor (see
    // `classify_blur_does_not_floor_a_consistent_low_texture_session`
    // for why the floor is not consulted once a baseline exists).
    let stats = SessionBlurStats {
        mean: 500.0,
        stddev: 50.0,
        sample_count: 50,
    };
    assert!(classify_blur(5.0, &stats, 20.0, -1.5));
}

#[test]
fn classify_blur_does_not_floor_a_consistent_low_texture_session() {
    // A sharp but low-texture session (e.g. farmland, open water) where
    // every genuine score sits below the absolute hard floor, but
    // they're all mutually consistent — no real outlier. Once a
    // baseline exists, the floor must not override the relative check,
    // or every image in a session like this would be wrongly flagged.
    let stats = SessionBlurStats {
        mean: 15.0,
        stddev: 1.0,
        sample_count: 10,
    };
    assert!(!classify_blur(15.0, &stats, 20.0, -1.5));
    // Even a couple of standard deviations below this low-texture
    // session's own mean (so a genuine relative outlier) is still
    // flagged entirely via the z-score, with the floor playing no part.
    assert!(classify_blur(12.0, &stats, 20.0, -1.5));
}

#[test]
fn classify_blur_below_min_sample_falls_back_to_hard_floor_only() {
    let stats = SessionBlurStats {
        mean: 100.0,
        stddev: 10.0,
        sample_count: MIN_SESSION_SAMPLE_FOR_RELATIVE - 1,
    };
    // Far below the mean, but not enough session data for a relative
    // judgment and above the hard floor.
    assert!(!classify_blur(50.0, &stats, 20.0, -1.5));
}

#[test]
fn classify_blur_zero_stddev_falls_back_to_hard_floor_only() {
    let stats = SessionBlurStats {
        mean: 50.0,
        stddev: 0.0,
        sample_count: 10,
    };
    assert!(!classify_blur(10.0, &stats, 5.0, -1.5));
}

#[test]
fn classify_blur_near_zero_stddev_falls_back_to_hard_floor_only() {
    let stats = SessionBlurStats {
        mean: 50.0,
        stddev: 1e-10,
        sample_count: 10,
    };
    // Floor path, not a z-score computed off a near-zero stddev (which
    // would read as an enormous |z| and wrongly flag almost everything).
    assert!(classify_blur(3.0, &stats, 5.0, -1.5));
    assert!(!classify_blur(8.0, &stats, 5.0, -1.5));
}

#[test]
fn classify_blur_z_score_outlier_is_blurry() {
    let stats = SessionBlurStats {
        mean: 100.0,
        stddev: 10.0,
        sample_count: 10,
    };
    assert!(classify_blur(70.0, &stats, 20.0, -1.5)); // z = -3.0
    assert!(!classify_blur(95.0, &stats, 20.0, -1.5)); // z = -0.5
}

#[test]
fn classify_with_stats_excludes_the_candidate_from_its_own_baseline() {
    // Including the candidate in its own mean/stddev caps |z| at
    // (n-1)/sqrt(n) — here that would read z ≈ -1.27 (not blurry),
    // under-flagging a real outlier. Excluding it (the correct
    // behaviour, via `leave_one_out_stats`) reads z ≈ -1.70, past the
    // -1.5 threshold.
    let scores = [76.0, 100.0, 120.0, 80.0, 110.0, 90.0];
    let candidate_stats = &leave_one_out_stats(&scores)[0];
    assert!(classify_with_stats(76.0, candidate_stats));
}

#[test]
fn meets_scoring_size_rejects_a_source_below_the_cap() {
    assert!(!meets_scoring_size(
        BLUR_SCORE_LONG_EDGE_PX - 1,
        BLUR_SCORE_LONG_EDGE_PX - 1
    ));
    // A DNG's embedded preview, or a small JPEG: short on both edges.
    assert!(!meets_scoring_size(960, 540));
}

#[test]
fn meets_scoring_size_accepts_a_source_at_or_above_the_cap() {
    // Exactly at the cap on the long edge is fine — scoring it is a
    // no-op resize, not an upscale.
    assert!(meets_scoring_size(BLUR_SCORE_LONG_EDGE_PX, 480));
    assert!(meets_scoring_size(4000, 3000));
}

/// A sharp (2px checkerboard) JPEG of the given size, on disk.
fn textured_jpeg(dir: &Path, name: &str, width: u32, height: u32) -> std::path::PathBuf {
    let path = dir.join(name);
    image::RgbImage::from_fn(width, height, |x, y| {
        let v = if (x / 2 + y / 2) % 2 == 0 { 0 } else { 255 };
        image::Rgb([v, v, v])
    })
    .save(&path)
    .expect("write jpeg");
    path
}

// Regression coverage for `blur_score_for_copy` itself (not just the
// `meets_scoring_size` predicate it calls): pins the end-to-end
// decode-resize-score pipeline so an upscale-before-scoring bug would
// fail here directly, rather than only surfacing indirectly through an
// `import_io` integration test.
#[test]
fn sources_below_the_long_edge_are_not_scored() {
    let dir = tempfile::tempdir().expect("tempdir");
    let small = textured_jpeg(dir.path(), "small.jpg", 640, 480);
    let scores = blur_score_for_copy(&small);
    assert_eq!(scores.blur, None);
    assert!(scores.exposure.is_some());
}

#[test]
fn sources_at_or_above_the_long_edge_are_scored() {
    let dir = tempfile::tempdir().expect("tempdir");
    let exact = textured_jpeg(dir.path(), "exact.jpg", 1280, 960);
    let large = textured_jpeg(dir.path(), "large.jpg", 2560, 1920);
    assert!(blur_score_for_copy(&exact).blur.is_some());
    assert!(blur_score_for_copy(&large).blur.is_some());
}

#[test]
fn leave_one_out_stats_is_stable_for_large_similar_scores() {
    let scores = [50_000.0, 50_000.1, 49_999.9, 50_000.2, 49_999.8, 50_000.0];
    let stats = leave_one_out_stats(&scores);
    for s in stats {
        assert!(
            s.stddev > 0.0 && s.stddev < 1.0,
            "stddev should be non-zero and small (~0.14), got {}",
            s.stddev
        );
        assert!(
            (s.mean - 50_000.0).abs() < 1.0,
            "mean should be near 50,000, got {}",
            s.mean
        );
    }
}
