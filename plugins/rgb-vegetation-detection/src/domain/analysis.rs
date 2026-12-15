//! Fungsi murni untuk indeks, mask, statistik, dan overlay vegetasi.

use rayon::prelude::*;

use super::models::{AnalysisError, GreenStats, Result, RgbArray};

const PIXELS_PER_CHUNK: usize = 4096;

#[derive(Clone, Copy)]
enum VegetationIndex {
    ExG,
    ExR,
    Vari,
    Vdvi,
    Rgri,
    Rgbvi,
}

impl VegetationIndex {
    fn parse(method: &str) -> Result<Self> {
        match method {
            "ExG" => Ok(Self::ExG),
            "ExR" => Ok(Self::ExR),
            "VARI" => Ok(Self::Vari),
            "VDVI" => Ok(Self::Vdvi),
            "RGRI" => Ok(Self::Rgri),
            "RGBVI" => Ok(Self::Rgbvi),
            _ => Err(AnalysisError::Value(format!("Unknown method: {method}"))),
        }
    }

    // Referensi: Anders et al. (2019), Drones 3(3), 61 (hal. 5, Pers. 2: threshold ExG > 0.1);
    // Ye et al. (2025), ISPRS J. Photogramm. Remote Sens. 229, 170-187 (segmentasi threshold ExG).
    fn threshold(self) -> f64 {
        match self {
            // ExG 0.10: Khulal et al. (2026), §2.3 Eq. 1; Štroner et al. (2023), §4 p. 13 (via Anders et al. 2019).
            Self::ExG => 0.10,
            // ExR 0.0: titik netral 1.4*rn - gn; perilaku threshold Otsu negatif/nol dibahas di An et al. (2026), §3.3 Table 10.
            Self::ExR => 0.0,
            // VARI 0.08: Anzar et al. (2025), ISPRS Archives XLVIII-G-2025, p. 169 Table 1 & §4.2-4.3.
            Self::Vari => 0.08,
            // VDVI 0.04: Wang et al. (2025), Plants 14(11):1677, §3.1 (rentang 0.03-0.06, nilai pohon/median = 0.04).
            Self::Vdvi => 0.04,
            // RGRI 0.63: Wang et al. (2025), Plants 14(11):1677, §3.1 (rentang 0.52-0.70, nilai tanaman/tengah = 0.63).
            Self::Rgri => 0.63,
            // RGBVI 0.0: titik netral analitik G^2 > R*B dari Wang et al. (2025) Eq. 4 / Bendig et al. (2015);
            // tabel Wang menulis -20 yang berada di luar rentang matematis rumus [-1, 1] dan validator 0.0..=1.0.
            Self::Rgbvi => 0.0,
        }
    }

    // Referensi: Stroner et al. (2023), Remote Sensing 15(13), 3254 (hal. 4, Tabel 1: ExG, ExR, VARI);
    // Anzar et al. (2025), ISPRS Archives XLVIII-G-2025 (hal. 5, Pers. 3: VARI = (G - R)/(G + R - B));
    // Peticila et al. (2025), AgriEngineering 7(12), 431; Dong et al. (2025), PLOS ONE 20(5), e0322180.
    // Asal rumus klasik: ExG (Woebbecke 1995), ExR (Meyer 1999/2008), VARI (Gitelson 2002).
    fn evaluate(self, [r, g, b]: [f64; 3]) -> f64 {
        match self {
            Self::ExG | Self::ExR => {
                let sum = r + g + b;
                let total = if sum == 0.0 { 1e-6 } else { sum };
                let (rn, gn, bn) = (r / total, g / total, b / total);
                match self {
                    // ExG: Štroner et al. (2023), Table 1; Khulal et al. (2026), §2.3 Eq. 1.
                    Self::ExG => 2.0 * gn - rn - bn,
                    // ExR: Štroner et al. (2023), Table 1; An, Park & Song (2026), §2.3 Eq. 2.
                    _ => 1.4 * rn - gn,
                }
            }
            // VARI: Štroner et al. (2023), Table 1; Anzar et al. (2025), §3.2.3 Eq. 3 (guard numerik internal).
            Self::Vari => {
                let denom = g + r - b;
                if denom.abs() >= 1.0 {
                    ((g - r) / denom).clamp(-1.0, 1.0)
                } else {
                    0.0
                }
            }
            // VDVI: Wang et al. (2025), Plants 14(11):1677, §2.3.1 Eq. 2.
            Self::Vdvi => {
                let denom = 2.0 * g + r + b;
                if denom == 0.0 {
                    0.0
                } else {
                    (2.0 * g - r - b) / denom
                }
            }
            // RGRI: Wang et al. (2025), Plants 14(11):1677, §2.3.1 Eq. 3 (piksel G == 0 tidak dianggap vegetasi).
            Self::Rgri => {
                if g > 0.0 {
                    r / g
                } else {
                    f64::INFINITY
                }
            }
            // RGBVI: Wang et al. (2025), Plants 14(11):1677, §2.3.1 Eq. 4 / Bendig et al. (2015).
            Self::Rgbvi => {
                let g2 = g * g;
                let rb = r * b;
                let denom = g2 + rb;
                if denom == 0.0 {
                    0.0
                } else {
                    (g2 - rb) / denom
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

/// Mengubah indeks menjadi mask biner 0/1. ExG, VARI, VDVI, dan RGBVI: vegetasi
/// bila indeks di atas threshold. ExR mengukur kelebihan merah, jadi tandanya
/// dibalik (vegetasi bila indeks di bawah `-threshold`). RGRI mengukur rasio
/// merah terhadap hijau, jadi vegetasi bila indeks di bawah `threshold`.
pub fn apply_threshold(index: &[f64], method: &str, threshold: f64) -> Result<Vec<u8>> {
    let is_vegetation: fn(f64, f64) -> bool = match VegetationIndex::parse(method)? {
        VegetationIndex::ExR => |value, threshold| -value > threshold,
        VegetationIndex::Rgri => |value, threshold| value < threshold,
        VegetationIndex::ExG
        | VegetationIndex::Vari
        | VegetationIndex::Vdvi
        | VegetationIndex::Rgbvi => |value, threshold| value > threshold,
    };
    validate_threshold(threshold)?;
    Ok(index
        .par_iter()
        .with_min_len(PIXELS_PER_CHUNK)
        .map(|&value| is_vegetation(value, threshold))
        .map(u8::from)
        .collect())
}

/// Menghitung indeks lalu menerapkan threshold metodenya.
pub fn detect_vegetation(rgb: &RgbArray, method: &str, threshold: f64) -> Result<Vec<u8>> {
    calculate_vegetation_index(rgb, method)
        .and_then(|index| apply_threshold(&index, method, threshold))
}

/// Jumlah mentah piksel bernilai 1 pada mask biner.
pub fn count_green_pixels(mask: &[u8]) -> usize {
    mask.par_iter()
        .with_min_len(PIXELS_PER_CHUNK)
        .copied()
        .map(usize::from)
        .sum()
}

/// Menolkan piksel mask yang berada di luar AOI.
pub fn restrict_mask(mask: Vec<u8>, keep: &[bool]) -> Vec<u8> {
    mask.into_par_iter()
        .zip(keep.par_iter())
        .map(|(value, &inside)| value * u8::from(inside))
        .collect()
}

/// Piksel citra di dalam AOI saja, sebagai satu baris, untuk statistik.
pub fn select_pixels(rgb: &RgbArray, keep: &[bool]) -> RgbArray {
    let pixels: Vec<[f64; 3]> = rgb
        .pixels
        .iter()
        .zip(keep)
        .filter_map(|(&pixel, &inside)| inside.then_some(pixel))
        .collect();
    RgbArray {
        width: pixels.len(),
        height: 1,
        pixels,
    }
}

/// Mean, standar deviasi populasi, dan maksimum kanal hijau citra.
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
