//! Struktur data domain inti, konfigurasi hiperparameter, konteks pinjaman, serta luaran pipeline.
//!
//! Atribut derive standar sengaja dibatasi hanya pada tipe data nilai dan keluaran yang
//! memerlukan perbandingan uji atau penyalinan, sementara pembungkus konteks referensi
//! dibiarkan murni tanpa makro turunan.

use std::path::PathBuf;

use crate::models::constants::{
    DEFAULT_BROWNING_MIN_RBVI, DEFAULT_BROWNING_R_G_RATIO, DEFAULT_EXG_THRESHOLD,
    DEFAULT_GRID_SIZE, DEFAULT_MAX_BRIGHTNESS, DEFAULT_MIN_BRIGHTNESS, DEFAULT_MODULE4_METHOD,
    DEFAULT_MODULE4_THRESHOLD, DEFAULT_VARI_MODERATE, DEFAULT_VARI_VIGOROUS,
    DEFAULT_YELLOWING_HUE_MAX, DEFAULT_YELLOWING_HUE_MIN, DEFAULT_YELLOWING_SAT_MIN,
};
use crate::models::spatial::{GeoBounds, GridCell, PlotRequest, PlotResult, PlotRingEntry};

/// Citra RGB ternormalisasi `[0.0, 1.0]` berurutan *row-major*.
#[derive(Debug, Clone, PartialEq)]
pub struct NormalizedRgb {
    /// Lebar citra dalam piksel.
    pub width: usize,
    /// Tinggi citra dalam piksel.
    pub height: usize,
    /// Daftar piksel `[r, g, b]` dalam rentang `[0.0, 1.0]`.
    pub pixels: Vec<[f64; 3]>,
}

impl NormalizedRgb {
    /// Mengembalikan jumlah total piksel pada citra.
    pub fn len(&self) -> usize {
        self.pixels.len()
    }

    /// Memeriksa apakah citra tidak memiliki piksel.
    pub fn is_empty(&self) -> bool {
        self.pixels.is_empty()
    }
}

/// Komponen ruang warna HSL (*Hue, Saturation, Lightness*) bagi satu piksel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HslPixel {
    /// Sudut rona warna (*Hue*) dalam derajat `[0.0, 360.0)`.
    pub hue_deg: f64,
    /// Saturasi kromatik dalam rentang `[0.0, 1.0]`.
    pub saturation: f64,
    /// Luminansi (*Lightness*) dalam rentang `[0.0, 1.0]`.
    pub lightness: f64,
}

/// Masker biner kanopi vegetasi (`0` = non-vegetasi, `1` = kanopi aktif).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinaryMask {
    /// Lebar mask dalam piksel.
    pub width: usize,
    /// Tinggi mask dalam piksel.
    pub height: usize,
    /// Larik nilai biner per piksel (`0` atau `1`).
    pub data: Vec<u8>,
}

impl BinaryMask {
    /// Menghitung total piksel aktif (`data[i] != 0`) secara fungsional murni.
    pub fn count_active(&self) -> usize {
        self.data.iter().filter(|&&v| v != 0).count()
    }

    /// Mengembalikan jumlah total piksel pada mask.
    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// Memeriksa apakah mask tidak memiliki piksel.
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }
}

/// Kelas kondisi fisiologis kanopi vegetasi tiga tingkat pada Submodul M6.3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ConditionClass {
    /// Latar belakang di luar kanopi vegetasi (`0`).
    NonVegetation = 0,
    /// Stres fisiologis berat (`1`, $\text{VARI} < \theta_{\text{moderate}}$).
    SevereStress = 1,
    /// Stres moderat (`2`, $\theta_{\text{moderate}} \le \text{VARI} < \theta_{\text{vigorous}}$).
    ModerateStress = 2,
    /// Kanopi sehat prima (`3`, $\text{VARI} \ge \theta_{\text{vigorous}}$).
    Vigorous = 3,
}

impl ConditionClass {
    /// Mengembalikan kode numerik diskrit (`0..=3`) pada peta klasifikasi.
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// Mengembalikan label string standar sesuai kontrak `outputs` pada `plugin.yaml`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NonVegetation => "none",
            Self::SevereStress => "severe_stress",
            Self::ModerateStress => "moderate_stress",
            Self::Vigorous => "vigorous",
        }
    }

    /// Mengonversi kode numerik `u8` menjadi varian [`ConditionClass`].
    pub const fn from_code(code: u8) -> Self {
        match code {
            3 => Self::Vigorous,
            2 => Self::ModerateStress,
            1 => Self::SevereStress,
            _ => Self::NonVegetation,
        }
    }
}

/// Konfigurasi filter kromatik isolasi kanopi otomatis (`AutoChromatic`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanopyFilterConfig {
    /// Ambang batas minimum *Excess Green* (`2g - r - b`).
    pub exg_threshold: f64,
    /// Ambang batas minimum luminansi rata-rata `(R + G + B) / 3`.
    pub min_brightness: f64,
    /// Ambang batas maksimum luminansi rata-rata `(R + G + B) / 3`.
    pub max_brightness: f64,
}

impl CanopyFilterConfig {
    /// Mengembalikan konfigurasi ambang batas ilmiah baku Peticilă et al. (2025).
    pub const fn canonical() -> Self {
        Self {
            exg_threshold: DEFAULT_EXG_THRESHOLD,
            min_brightness: DEFAULT_MIN_BRIGHTNESS,
            max_brightness: DEFAULT_MAX_BRIGHTNESS,
        }
    }
}

/// Pilihan sumber masker kanopi vegetasi yang terintegrasi dengan Modul 4 (`rgb_vegetation`).
#[derive(Debug, Clone, PartialEq)]
pub enum CanopyMaskSource {
    /// Memanggil langsung `rgb_vegetation::calculate_vegetation_index` dan `apply_threshold`.
    Module4Index {
        /// Nama metode indeks spektral Modul 4 (`"ExG"`, `"ExR"`, atau `"VARI"`).
        method: String,
        /// Ambang batas biner dalam rentang `[0.0, 1.0]`.
        threshold: f64,
    },
    /// Isolasi kanopi kromatik otomatis berbasis ExG + dominansi hijau + rentang luminansi.
    AutoChromatic(CanopyFilterConfig),
    /// Membaca berkas PNG masker biner eksternal hasil plugin Modul 4.
    MaskFile(PathBuf),
}

impl CanopyMaskSource {
    /// Membuat konfigurasi sumber masker baku berbasis mesin indeks Modul 4 (`ExG > 0.10`).
    pub fn module4_default() -> Self {
        Self::Module4Index {
            method: DEFAULT_MODULE4_METHOD.to_string(),
            threshold: DEFAULT_MODULE4_THRESHOLD,
        }
    }
}

/// Pasangan ambang batas indeks VARI pada klasifikasi tiga tingkat M6.3.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConditionThresholds {
    /// Ambang batas minimum VARI bagi kelas *Vigorous* (baku `0.25`).
    pub vigorous: f64,
    /// Ambang batas minimum VARI bagi kelas *Moderate Stress* (baku `0.05`).
    pub moderate: f64,
}

impl ConditionThresholds {
    /// Mengembalikan pasangan ambang batas ilmiah baku Coswosk et al. (2024).
    pub const fn canonical() -> Self {
        Self {
            vigorous: DEFAULT_VARI_VIGOROUS,
            moderate: DEFAULT_VARI_MODERATE,
        }
    }
}

/// Konfigurasi jendela sudut *Hue* dan saturasi pada deteksi klorosis M6.4.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct YellowingFilter {
    /// Batas bawah sudut *Hue* dalam derajat (baku `50.0`).
    pub hue_min: f64,
    /// Batas atas sudut *Hue* dalam derajat (baku `75.0`).
    pub hue_max: f64,
    /// Batas minimum saturasi HSL (baku `0.20`).
    pub sat_min: f64,
}

impl YellowingFilter {
    /// Mengembalikan konfigurasi deteksi klorosis baku Coswosk et al. (2024).
    pub const fn canonical() -> Self {
        Self {
            hue_min: DEFAULT_YELLOWING_HUE_MIN,
            hue_max: DEFAULT_YELLOWING_HUE_MAX,
            sat_min: DEFAULT_YELLOWING_SAT_MIN,
        }
    }
}

/// Konfigurasi filter indeks RBVI dan rasio Merah/Hijau pada deteksi nekrosis M6.5.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BrowningFilter {
    /// Ambang batas minimum RBVI (baku `0.15`).
    pub min_rbvi: f64,
    /// Faktor rasio minimum dominansi Merah terhadap Hijau (`R > r_g_ratio * G`, baku `0.90`).
    pub r_g_ratio: f64,
}

impl BrowningFilter {
    /// Mengembalikan konfigurasi deteksi nekrosis baku Matyukira & Mhangara (2025).
    pub const fn canonical() -> Self {
        Self {
            min_rbvi: DEFAULT_BROWNING_MIN_RBVI,
            r_g_ratio: DEFAULT_BROWNING_R_G_RATIO,
        }
    }
}

/// Statistik spektral RGB (mean & std populasi) serta rata-rata Hue/Saturasi HSL pada Submodul M6.2.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorStats {
    /// Rata-rata reflektansi ternormalisasi kanal Merah kanopi `[0.0, 1.0]`.
    pub mean_r: f64,
    /// Rata-rata reflektansi ternormalisasi kanal Hijau kanopi `[0.0, 1.0]`.
    pub mean_g: f64,
    /// Rata-rata reflektansi ternormalisasi kanal Biru kanopi `[0.0, 1.0]`.
    pub mean_b: f64,
    /// Simpangan baku populasi kanal Merah kanopi.
    pub std_r: f64,
    /// Simpangan baku populasi kanal Hijau kanopi.
    pub std_g: f64,
    /// Simpangan baku populasi kanal Biru kanopi.
    pub std_b: f64,
    /// Rata-rata sudut *Hue* HSL kanopi dalam derajat `[0.0, 360.0)`.
    pub mean_hue_deg: f64,
    /// Rata-rata saturasi kromatik HSL kanopi dalam `[0.0, 1.0]`.
    pub mean_saturation: f64,
}

impl ColorStats {
    /// Mengembalikan [`ColorStats`] bernilai nol seluruhnya ketika tidak ada kanopi aktif.
    pub const fn zeros() -> Self {
        Self {
            mean_r: 0.0,
            mean_g: 0.0,
            mean_b: 0.0,
            std_r: 0.0,
            std_g: 0.0,
            std_b: 0.0,
            mean_hue_deg: 0.0,
            mean_saturation: 0.0,
        }
    }
}

/// Statistik distribusi tiga kelas kondisi vegetasi kanopi pada Submodul M6.3.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConditionStats {
    /// Jumlah total piksel kanopi aktif.
    pub total_vegetation_pixels: usize,
    /// Jumlah piksel kanopi kelas *Vigorous*.
    pub vigorous_pixels: usize,
    /// Jumlah piksel kanopi kelas *Moderate Stress*.
    pub moderate_pixels: usize,
    /// Jumlah piksel kanopi kelas *Severe Stress*.
    pub severe_pixels: usize,
    /// Persentase porsi kelas *Vigorous* (`[0.0, 100.0]`).
    pub vigorous_pct: f64,
    /// Persentase porsi kelas *Moderate Stress* (`[0.0, 100.0]`).
    pub moderate_pct: f64,
    /// Persentase porsi kelas *Severe Stress* (`[0.0, 100.0]`).
    pub severe_pct: f64,
}

impl ConditionStats {
    /// Mengembalikan [`ConditionStats`] kosong seluruhnya saat tidak ada piksel kanopi.
    pub const fn empty() -> Self {
        Self {
            total_vegetation_pixels: 0,
            vigorous_pixels: 0,
            moderate_pixels: 0,
            severe_pixels: 0,
            vigorous_pct: 0.0,
            moderate_pct: 0.0,
            severe_pct: 0.0,
        }
    }
}

/// Metrik pengayaan kanal hijau yang dihitung langsung oleh mesin Modul 4 (`rgb_vegetation`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Module4Metrics {
    /// Jumlah mentah piksel hijau dari `rgb_vegetation::count_green_pixels`.
    pub green_coverage_px: usize,
    /// Rata-rata kanal hijau mentah `[0.0, 255.0]` dari `rgb_vegetation::analyze_green_pixels`.
    pub mean_green: f64,
    /// Simpangan baku populasi kanal hijau mentah dari `rgb_vegetation::analyze_green_pixels`.
    pub std_green: f64,
    /// Nilai maksimum kanal hijau mentah dari `rgb_vegetation::analyze_green_pixels`.
    pub max_green: f64,
}

/// Bundel seluruh konfigurasi hiperparameter pipeline analitik Modul 6 (`arity <= 2`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PipelineConfig {
    /// Ambang batas klasifikasi kondisi tiga tingkat M6.3.
    pub thresholds: ConditionThresholds,
    /// Ambang batas deteksi klorosis M6.4.
    pub yellowing: YellowingFilter,
    /// Ambang batas deteksi nekrosis M6.5.
    pub browning: BrowningFilter,
    /// Dimensi pembagian sel zonasi grid M6.6 (`grid_size x grid_size`).
    pub grid_size: usize,
}

impl PipelineConfig {
    /// Mengembalikan konfigurasi pipeline dengan seluruh parameter ilmiah baku Modul 6.
    pub const fn canonical() -> Self {
        Self {
            thresholds: ConditionThresholds::canonical(),
            yellowing: YellowingFilter::canonical(),
            browning: BrowningFilter::canonical(),
            grid_size: DEFAULT_GRID_SIZE,
        }
    }
}

/// Konteks pinjaman gabungan masker kanopi beserta irisan grid VARI dan citra RGB.
///
/// Sengaja bebas atribut derive makro agar tidak menambah duplikasi kode turunan pada pembungkus aritas.
pub struct CanopyView<'a> {
    /// Referensi citra RGB ternormalisasi `[0.0, 1.0]`.
    pub rgb: &'a NormalizedRgb,
    /// Referensi masker kanopi biner (`0` / `1`).
    pub canopy: &'a BinaryMask,
}

/// Konteks pinjaman terpadu masker kanopi, irisan grid VARI, dan kelas kondisi diskrit.
pub struct CanopyContext<'a> {
    /// Referensi masker kanopi biner.
    pub canopy: &'a BinaryMask,
    /// Irisan nilai VARI per piksel.
    pub vari_grid: &'a [f64],
    /// Irisan kode kelas kondisi per piksel (`0..=3`).
    pub classes: &'a [u8],
}

/// Konteks pinjaman masukan murni menuju orkestrator `domain::pipeline::analyze_vegetation_scene`.
pub struct AnalysisInput<'a> {
    /// Nama citra yang dianalisis.
    pub image_name: &'a str,
    /// Referensi citra RGB mentah Modul 4 (`[0.0, 255.0]`).
    pub raw_rgb: &'a rgb_vegetation::RgbArray,
    /// Masker kanopi biner hasil isolasi pra-pipeline.
    pub canopy: &'a BinaryMask,
    /// Konfigurasi hiperparameter analitik M6.1 s/d M6.7.
    pub config: &'a PipelineConfig,
    /// Batas georeferensi citra apabila tersedia.
    pub bounds: Option<GeoBounds>,
    /// Poligon AOI opsional untuk membatasi ruang evaluasi metrik.
    pub aoi_ring: Option<&'a [(f64, f64)]>,
    /// Daftar plot poligon opsional untuk evaluasi perbandingan M6.7.
    pub plot_requests: &'a [PlotRequest],
}

/// Hasil keluaran lengkap, deterministik, dan *immutable* dari pipeline analitik Modul 6.
#[derive(Debug, Clone)]
pub struct VegetationAnalysisOutput {
    /// Nama berkas citra masukan.
    pub image_name: String,
    /// Total piksel pada area evaluasi (keseluruhan citra atau himpunan AOI).
    pub total_pixels: usize,
    /// Total piksel kanopi vegetasi aktif terdeteksi.
    pub vegetation_pixels: usize,
    /// Persentase tutupan kanopi aktif terhadap total piksel evaluasi.
    pub vegetation_coverage_pct: f64,
    /// Citra RGB ternormalisasi `[0.0, 1.0]`.
    pub normalized_rgb: NormalizedRgb,
    /// Masker kanopi akhir (sudah dipotong AOI bila AOI aktif).
    pub canopy: BinaryMask,
    /// Grid nilai VARI kontinu `[-1.0, 1.0]` per piksel (M6.1).
    pub vari_grid: Vec<f64>,
    /// Rata-rata nilai VARI di atas piksel kanopi aktif.
    pub mean_vari: f64,
    /// Metrik statistik spektral RGB dan HSL kanopi (M6.2).
    pub color_stats: ColorStats,
    /// Grid kode kelas kondisi diskrit `0..=3` per piksel (M6.3).
    pub classes: Vec<u8>,
    /// Statistik persentase kelas kondisi kanopi (M6.3).
    pub condition_stats: ConditionStats,
    /// Label kelas kondisi dominan pada kanopi aktif.
    pub dominant_condition: &'static str,
    /// Masker biner piksel klorosis/menguning (M6.4).
    pub yellowing_mask: BinaryMask,
    /// Persentase luasan kanopi yang mengalami klorosis.
    pub yellowing_pct: f64,
    /// Masker biner piksel nekrosis/mengering (M6.5).
    pub browning_mask: BinaryMask,
    /// Persentase luasan kanopi yang mengalami nekrosis.
    pub browning_pct: f64,
    /// Metrik pengayaan langsung dari Modul 4 (`rgb_vegetation`).
    pub module4_metrics: Module4Metrics,
    /// Sel zonasi spasial M6.6.
    pub cells: Vec<GridCell>,
    /// Ringkasan per plot M6.7 yang berhasil dievaluasi.
    pub plots: Vec<PlotResult>,
    /// Daftar pasangan `(plot_id, polygon_ring)` dari plot yang beririsan dengan citra.
    pub plot_rings: Vec<PlotRingEntry>,
    /// Pengenal plot dengan nilai rata-rata VARI tertinggi.
    pub highest_plot_id: Option<String>,
    /// Pengenal plot dengan nilai rata-rata VARI terendah.
    pub lowest_plot_id: Option<String>,
    /// Peringatan non-fatal yang terjadi selama resolusi georeferensi/AOI/plot.
    pub warnings: Vec<String>,
}

/// Deskripsi satu berkas artefak keluaran plugin Module 2 beserta batas spasial opsionalnya.
#[derive(Debug, Clone, PartialEq)]
pub struct ArtifactRecord {
    /// Kunci artefak pada objek `artifacts` YAML (`condition_map`, `yellowing_mask`, dll.).
    pub key: String,
    /// Path berkas artefak pada disk.
    pub file_path: String,
    /// Tipe MIME format artefak (`image/png` atau `application/geo+json`).
    pub format: &'static str,
    /// Batas georeferensi WGS84 apabila tersedia.
    pub bounds: Option<GeoBounds>,
}
