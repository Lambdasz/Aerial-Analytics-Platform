//! Submodul M6.3: Klasifikasi Tingkat Kondisi Kanopi Tiga Tingkat.

use crate::models::{
    BinaryMask, ConditionAccumulator, ConditionClass, ConditionStats, ConditionThresholds,
};
use crate::utils::safe_percentage;

/// Membuat *closure* pengklasifikasi kondisi kanopi murni melalui teknik *currying*.
///
/// # Arguments
/// * `thresholds` - Pasangan ambang batas VARI ([`ConditionThresholds`]).
///
/// # Returns
/// *Closure* murni `impl Fn((u8, f64)) -> ConditionClass` yang memetakan `(mask_flag, vari)`.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::make_condition_classifier;
/// use vegetation_condition::models::{ConditionClass, ConditionThresholds};
///
/// let classify = make_condition_classifier(ConditionThresholds::canonical());
/// assert_eq!(classify((1, 0.30)), ConditionClass::Vigorous);
/// assert_eq!(classify((1, 0.15)), ConditionClass::ModerateStress);
/// assert_eq!(classify((1, 0.01)), ConditionClass::SevereStress);
/// assert_eq!(classify((0, 0.80)), ConditionClass::NonVegetation);
/// ```
pub fn make_condition_classifier(
    thresholds: ConditionThresholds,
) -> impl Fn((u8, f64)) -> ConditionClass {
    move |(is_canopy, vari_val)| match is_canopy {
        0 => ConditionClass::NonVegetation,
        _ if vari_val >= thresholds.vigorous => ConditionClass::Vigorous,
        _ if vari_val >= thresholds.moderate => ConditionClass::ModerateStress,
        _ => ConditionClass::SevereStress,
    }
}

/// Memetakan irisan VARI dan masker kanopi menjadi larik kode kelas kondisi diskrit (`0..=3`).
///
/// Menggunakan aritas biner: `grid_and_canopy` menerima `(&[f64], &BinaryMask)`.
///
/// # Arguments
/// * `grid_and_canopy` - Pasangan irisan nilai VARI dan referensi masker kanopi.
/// * `thresholds` - Ambang batas klasifikasi kondisi ([`ConditionThresholds`]).
///
/// # Returns
/// Vektor `Vec<u8>` berisi kode kelas (`0..=3`).
///
/// # Examples
/// ```
/// use vegetation_condition::domain::classify_condition_grid;
/// use vegetation_condition::models::{BinaryMask, ConditionThresholds};
///
/// let grid = [0.30, 0.10, 0.01, 0.50];
/// let canopy = BinaryMask { width: 4, height: 1, data: vec![1, 1, 1, 0] };
/// assert_eq!(
///     classify_condition_grid((&grid, &canopy), ConditionThresholds::canonical()),
///     vec![3, 2, 1, 0]
/// );
/// ```
pub fn classify_condition_grid(
    grid_and_canopy: (&[f64], &BinaryMask),
    thresholds: ConditionThresholds,
) -> Vec<u8> {
    let (vari_grid, canopy) = grid_and_canopy;
    let classifier = make_condition_classifier(thresholds);
    canopy
        .data
        .iter()
        .copied()
        .zip(vari_grid.iter().copied())
        .map(classifier)
        .map(ConditionClass::code)
        .collect()
}

/// Mengonversi sebuah [`ConditionAccumulator`] menjadi [`ConditionStats`] tanpa duplikasi rumus.
///
/// Dipakai bersama oleh M6.3 [`summarize_condition_stats`] dan M6.7 `evaluate_plot`.
///
/// # Arguments
/// * `acc` - Referensi pencacah kondisi [`ConditionAccumulator`].
///
/// # Returns
/// Ringkasan statistik [`ConditionStats`].
///
/// # Examples
/// ```
/// use vegetation_condition::domain::stats_from_accumulator;
/// use vegetation_condition::models::ConditionAccumulator;
///
/// let acc = ConditionAccumulator::ZERO.next((1, 3)).next((1, 2));
/// let stats = stats_from_accumulator(&acc);
/// assert_eq!(stats.total_vegetation_pixels, 2);
/// assert!((stats.vigorous_pct - 50.0).abs() < 1e-9);
/// ```
pub fn stats_from_accumulator(acc: &ConditionAccumulator) -> ConditionStats {
    if acc.canopy == 0 {
        return ConditionStats::empty();
    }
    ConditionStats {
        total_vegetation_pixels: acc.canopy,
        vigorous_pixels: acc.vigorous,
        moderate_pixels: acc.moderate,
        severe_pixels: acc.severe,
        vigorous_pct: safe_percentage(acc.vigorous, acc.canopy),
        moderate_pct: safe_percentage(acc.moderate, acc.canopy),
        severe_pct: safe_percentage(acc.severe, acc.canopy),
    }
}

/// Menghitung jumlah piksel dan persentase setiap kelas kondisi secara fungsional melalui *fold*.
///
/// # Arguments
/// * `classes` - Irisan kode kelas kondisi diskrit (`0..=3`).
/// * `canopy` - Referensi masker kanopi biner (`0` / `1`).
///
/// # Returns
/// Ringkasan statistik [`ConditionStats`].
///
/// # Examples
/// ```
/// use vegetation_condition::domain::summarize_condition_stats;
/// use vegetation_condition::models::BinaryMask;
///
/// let canopy = BinaryMask { width: 4, height: 1, data: vec![1, 1, 1, 0] };
/// let stats = summarize_condition_stats(&[3, 2, 1, 0], &canopy);
/// assert_eq!(stats.total_vegetation_pixels, 3);
/// ```
pub fn summarize_condition_stats(classes: &[u8], canopy: &BinaryMask) -> ConditionStats {
    let acc = canopy
        .data
        .iter()
        .copied()
        .zip(classes.iter().copied())
        .fold(ConditionAccumulator::ZERO, ConditionAccumulator::next);
    stats_from_accumulator(&acc)
}

/// Mengklasifikasikan kondisi vegetasi sekaligus mengembalikan statistik agregasi kelasnya.
///
/// # Arguments
/// * `grid_and_canopy` - Pasangan irisan nilai VARI dan referensi masker kanopi.
/// * `thresholds` - Ambang batas kondisi ([`ConditionThresholds`]).
///
/// # Returns
/// Pasangan `(classified_grid, condition_stats)`.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::classify_vegetation_condition;
/// use vegetation_condition::models::{BinaryMask, ConditionThresholds};
///
/// let grid = [0.30, 0.25, 0.10, 0.05, 0.0];
/// let canopy = BinaryMask { width: 5, height: 1, data: vec![1, 1, 1, 1, 1] };
/// let (classes, stats) = classify_vegetation_condition((&grid, &canopy), ConditionThresholds::canonical());
/// assert_eq!(classes, vec![3, 3, 2, 2, 1]);
/// assert!((stats.vigorous_pct - 40.0).abs() < 1e-9);
/// ```
pub fn classify_vegetation_condition(
    grid_and_canopy: (&[f64], &BinaryMask),
    thresholds: ConditionThresholds,
) -> (Vec<u8>, ConditionStats) {
    let (_, canopy) = grid_and_canopy;
    let classes = classify_condition_grid(grid_and_canopy, thresholds);
    let stats = summarize_condition_stats(&classes, canopy);
    (classes, stats)
}

/// Menentukan nama kelas kondisi dengan proporsi piksel terbesar pada kanopi aktif.
///
/// # Arguments
/// * `stats` - Referensi ringkasan [`ConditionStats`].
///
/// # Returns
/// Salah satu label `"vigorous"`, `"moderate_stress"`, `"severe_stress"`, atau `"none"`.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::dominant_condition;
/// use vegetation_condition::models::ConditionStats;
///
/// assert_eq!(dominant_condition(&ConditionStats::empty()), "none");
/// ```
pub fn dominant_condition(stats: &ConditionStats) -> &'static str {
    if stats.total_vegetation_pixels == 0 {
        return ConditionClass::NonVegetation.as_str();
    }
    if stats.vigorous_pixels >= stats.moderate_pixels
        && stats.vigorous_pixels >= stats.severe_pixels
    {
        ConditionClass::Vigorous.as_str()
    } else if stats.moderate_pixels >= stats.severe_pixels {
        ConditionClass::ModerateStress.as_str()
    } else {
        ConditionClass::SevereStress.as_str()
    }
}
