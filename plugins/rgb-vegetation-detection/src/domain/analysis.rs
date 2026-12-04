//! Fungsi murni untuk indeks, mask, statistik, dan overlay vegetasi.

use rayon::prelude::*;

use super::models::{AnalysisError, GreenStats, Result, RgbArray};

const PIXELS_PER_CHUNK: usize = 4096;

#[derive(Clone, Copy)]
enum VegetationIndex {
    ExG,
    ExR,
    Vari,
}

impl VegetationIndex {
    fn parse(method: &str) -> Result<Self> {
        match method {
            "ExG" => Ok(Self::ExG),
            "ExR" => Ok(Self::ExR),
            "VARI" => Ok(Self::Vari),
            _ => Err(AnalysisError::Value(format!("Unknown method: {method}"))),
        }
    }

    fn threshold(self) -> f64 {
        match self {
            Self::ExG => 0.10,
            Self::ExR => 0.0,
            Self::Vari => 0.03,
        }
    }

    fn evaluate(self, [r, g, b]: [f64; 3]) -> f64 {
        match self {
            Self::ExG | Self::ExR => {
                let sum = r + g + b;
                let total = if sum == 0.0 { 1e-6 } else { sum };
                let (rn, gn, bn) = (r / total, g / total, b / total);
                match self {
                    Self::ExG => 2.0 * gn - rn - bn,
                    _ => gn - 1.4 * rn,
                }
            }
            Self::Vari => {
                let denom = g + r - b;
                if denom.abs() >= 1.0 {
                    ((g - r) / denom).clamp(-1.0, 1.0)
                } else {
                    0.0
                }
            }
        }
    }
}

/// Threshold awal yang disarankan per metode.
pub fn default_threshold(method: &str) -> Option<f64> {
    VegetationIndex::parse(method)
        .ok()
        .map(VegetationIndex::threshold)
}

fn validate_threshold(threshold: f64) -> Result<()> {
    if (0.0..=1.0).contains(&threshold) {
        Ok(())
    } else {
        Err(AnalysisError::Value(format!(
            "threshold_value must be between 0.0 and 1.0, got {threshold:?}"
        )))
    }
}

fn mask_value(index: f64, threshold: f64) -> u8 {
    u8::from(index > threshold)
}

/// Menghitung indeks per piksel dalam urutan citra.
pub fn calculate_vegetation_index(rgb: &RgbArray, method: &str) -> Result<Vec<f64>> {
    let index = VegetationIndex::parse(method)?;
    Ok(rgb
        .pixels
        .par_iter()
        .with_min_len(PIXELS_PER_CHUNK)
        .map(|&pixel| index.evaluate(pixel))
        .collect())
}

/// Mengubah indeks menjadi mask biner 0/1.
pub fn apply_threshold(index: &[f64], threshold: f64) -> Result<Vec<u8>> {
    validate_threshold(threshold)?;
    Ok(index
        .par_iter()
        .with_min_len(PIXELS_PER_CHUNK)
        .map(|&value| mask_value(value, threshold))
        .collect())
}

/// Menghitung indeks dan threshold dalam satu lintasan tanpa buffer indeks.
pub fn detect_vegetation(rgb: &RgbArray, method: &str, threshold: f64) -> Result<Vec<u8>> {
    let index = VegetationIndex::parse(method)?;
    validate_threshold(threshold)?;
    Ok(rgb
        .pixels
        .par_iter()
        .with_min_len(PIXELS_PER_CHUNK)
        .map(|&pixel| mask_value(index.evaluate(pixel), threshold))
        .collect())
}

/// Jumlah mentah piksel bernilai 1 pada mask biner.
pub fn count_green_pixels(mask: &[u8]) -> usize {
    mask.par_iter()
        .with_min_len(PIXELS_PER_CHUNK)
        .map(|&value| usize::from(value))
        .sum()
}

/// Mean, standar deviasi populasi, dan maksimum kanal hijau seluruh citra.
pub fn analyze_green_pixels(rgb: &RgbArray) -> GreenStats {
    if rgb.pixels.is_empty() {
        return GreenStats {
            mean_green: 0.0,
            std_green: 0.0,
            max_green: 0.0,
        };
    }

    let pixels = &rgb.pixels;
    // Gabungkan hasil per blok dalam urutan citra agar hasil float konsisten
    // ketika jumlah thread Rayon berubah.
    let summaries: Vec<_> = pixels
        .par_chunks(PIXELS_PER_CHUNK)
        .map(|pixels| {
            pixels
                .iter()
                .fold((0.0, f64::NEG_INFINITY), |(sum, max), pixel| {
                    (sum + pixel[1], max.max(pixel[1]))
                })
        })
        .collect();
    let (sum, max_green) = summaries.into_iter().fold(
        (0.0, f64::NEG_INFINITY),
        |(sum, max), (chunk_sum, chunk_max)| (sum + chunk_sum, max.max(chunk_max)),
    );
    let count = rgb.pixels.len() as f64;
    let mean_green = sum / count;
    let squared_deviations: Vec<f64> = pixels
        .par_chunks(PIXELS_PER_CHUNK)
        .map(|pixels| {
            pixels
                .iter()
                .map(|pixel| (pixel[1] - mean_green).powi(2))
                .sum()
        })
        .collect();
    let variance = squared_deviations.into_iter().sum::<f64>() / count;

    GreenStats {
        mean_green,
        std_green: variance.sqrt(),
        max_green,
    }
}

/// Membuat overlay hijau dalam bentuk bytes RGB dengan urutan piksel asli.
pub fn visualize_detection(rgb: &RgbArray, mask: &[u8]) -> Result<Vec<u8>> {
    if mask.len() != rgb.pixels.len() {
        return Err(AnalysisError::Value(format!(
            "Mask size {} does not match image size {}",
            mask.len(),
            rgb.pixels.len()
        )));
    }
    const GREEN_TINT: [f64; 3] = [0.0, 255.0, 0.0];
    const ALPHA: f64 = 0.4;

    Ok(rgb
        .pixels
        .par_iter()
        .zip(mask.par_iter())
        .with_min_len(PIXELS_PER_CHUNK)
        .flat_map_iter(|(&pixel, &masked)| {
            std::array::from_fn::<_, 3, _>(|channel| {
                if masked != 0 {
                    (pixel[channel] * (1.0 - ALPHA) + GREEN_TINT[channel] * ALPHA) as u8
                } else {
                    pixel[channel] as u8
                }
            })
        })
        .collect())
}
