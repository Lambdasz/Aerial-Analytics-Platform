use vegetation_condition::domain::{
    classify_vegetation_condition, detect_browning, detect_yellowing, dominant_condition,
    make_browning_predicate, make_yellowing_predicate, stats_from_accumulator,
};
use vegetation_condition::models::{
    BinaryMask, BrowningFilter, CanopyView, ConditionAccumulator, ConditionStats,
    ConditionThresholds, NormalizedRgb, YellowingFilter,
};

#[test]
fn condition_split_respects_threshold_boundary_equality() {
    let grid = [0.25, 0.05, 0.049, 0.50];
    let canopy = BinaryMask {
        width: 4,
        height: 1,
        data: vec![1, 1, 1, 0],
    };
    let (classes, stats) =
        classify_vegetation_condition((&grid, &canopy), ConditionThresholds::canonical());
    assert_eq!(classes, vec![3, 2, 1, 0]);
    assert_eq!(stats.total_vegetation_pixels, 3);
    assert_eq!(stats.vigorous_pixels, 1);
    assert_eq!(stats.moderate_pixels, 1);
    assert_eq!(stats.severe_pixels, 1);
}

#[test]
fn dominant_condition_picks_largest_share_or_none_when_empty() {
    let acc = ConditionAccumulator::ZERO
        .next((1, 3))
        .next((1, 2))
        .next((1, 2))
        .next((1, 1));
    let stats = stats_from_accumulator(&acc);
    assert_eq!(dominant_condition(&stats), "moderate_stress");
    assert_eq!(dominant_condition(&ConditionStats::empty()), "none");
}

#[test]
fn yellowing_detects_chlorosis_and_rejects_low_saturation_gray() {
    let pred = make_yellowing_predicate(YellowingFilter::canonical());
    assert_eq!(pred((1, &[0.8, 0.8, 0.2])), 1);
    assert_eq!(pred((1, &[0.5, 0.5, 0.5])), 0);
    assert_eq!(pred((0, &[0.8, 0.8, 0.2])), 0);

    let rgb = NormalizedRgb {
        width: 3,
        height: 1,
        pixels: vec![[0.8, 0.8, 0.2], [0.5, 0.5, 0.5], [0.2, 0.8, 0.2]],
    };
    let canopy = BinaryMask {
        width: 3,
        height: 1,
        data: vec![1, 1, 1],
    };
    let view = CanopyView {
        rgb: &rgb,
        canopy: &canopy,
    };
    let (mask, pct) = detect_yellowing(&view, &YellowingFilter::canonical());
    assert_eq!(mask.data, vec![1, 0, 0]);
    assert!((pct - (100.0 / 3.0)).abs() < 1e-6);
}

#[test]
fn browning_detects_necrosis_and_ignores_background_pixels() {
    let pred = make_browning_predicate(BrowningFilter::canonical());
    assert_eq!(pred((1, &[0.6, 0.4, 0.2])), 1);
    assert_eq!(pred((0, &[0.6, 0.4, 0.2])), 0);

    let rgb = NormalizedRgb {
        width: 3,
        height: 1,
        pixels: vec![[0.6, 0.4, 0.2], [0.6, 0.4, 0.2], [0.2, 0.6, 0.2]],
    };
    let canopy = BinaryMask {
        width: 3,
        height: 1,
        data: vec![0, 1, 1],
    };
    let view = CanopyView {
        rgb: &rgb,
        canopy: &canopy,
    };
    let (mask, pct) = detect_browning(&view, &BrowningFilter::canonical());
    assert_eq!(mask.data, vec![0, 1, 0]);
    assert!((pct - 50.0).abs() < 1e-6);
}
