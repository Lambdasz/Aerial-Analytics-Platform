//! Berkas ini berisi konstanta terpusat untuk batasan ukuran berkas, dimensi citra, memori buffer, dan resolusi display.
//!
//! Daftar Nilai Batas Konstanta:
//! - `MAX_IMAGE_FILE_SIZE_BYTES`: Batas ukuran berkas citra Opsi A (50 MB).
//! - `MAX_TIFF_FILE_SIZE_BYTES`: Batas ukuran berkas GeoTIFF Opsi B (250 MB).
//! - `MAX_TIFF_STRIP_SIZE_BYTES`: Batas per chunk/strip strip TIFF (30 MB).
//! - `MAX_OPTION_A_PIXELS` / `MAX_OPTION_B_PIXELS`: Batas total megapiksel citra (144 MP / 500 MP).
//! - `MAX_IMAGE_DIMENSION_PX`: Batas maksimal lebar/tinggi citra Opsi A (16.384 piksel).
//! - `MAX_PROGRESSIVE_JPEG_PIXELS`: Batas toleransi progressive JPEG (40 MP).
//! - `MAX_TIFF_DIMENSION_PX`: Batas maksimal lebar/tinggi citra GeoTIFF (25.000 piksel).
//! - `DISPLAY_TARGET_DIMENSION_PX`: Dimensi optimal display WebGL (4.096 piksel).
//! - `DISPLAY_MAX_BYTES_JPEG` / `DISPLAY_MAX_BYTES_PNG_ALPHA`: Batas ukuran byte display (5 MB / 10 MB).
//! - `PNG_DIMENSION_LADDER`: Tangga dimensi adaptif untuk kompresi display PNG ber-alpha.

/// Batas maksimal ukuran berkas citra Opsi A (JPG/PNG): 50 MB (52.428.800 bytes).
pub const MAX_IMAGE_FILE_SIZE_BYTES: u64 = 50 * 1024 * 1024;

/// Batas maksimal ukuran berkas citra Opsi B (TIFF/GeoTIFF): 250 MB (262.144.000 bytes).
pub const MAX_TIFF_FILE_SIZE_BYTES: u64 = 250 * 1024 * 1024;

/// Batas maksimal ukuran per chunk/strip TIFF uncompressed untuk proteksi memori: 30 MB.
pub const MAX_TIFF_STRIP_SIZE_BYTES: u64 = 30 * 1024 * 1024;

/// Batas total megapiksel citra Opsi A (144 Megapiksel).
pub const MAX_OPTION_A_PIXELS: u64 = 144_000_000;

/// Batas total megapiksel citra Opsi B (500 Megapiksel).
pub const MAX_OPTION_B_PIXELS: u64 = 500_000_000;

/// Batas maksimal dimensi citra Opsi A (JPG/PNG) per sisi: 16.384 piksel.
pub const MAX_IMAGE_DIMENSION_PX: u32 = 16_384;

/// Batas maksimal resolusi JPEG progressive: 40 Megapiksel (40.000.000 piksel).
pub const MAX_PROGRESSIVE_JPEG_PIXELS: u64 = 40_000_000;

/// Batas maksimal dimensi citra Opsi B (TIFF/GeoTIFF) per sisi: 25.000 piksel.
pub const MAX_TIFF_DIMENSION_PX: u32 = 25_000;

/// Target resolusi maksimal untuk display (sisi terpanjang): 4.096 piksel.
pub const DISPLAY_TARGET_DIMENSION_PX: u32 = 4_096;

/// Alias untuk kompatibilitas ke belakang.
pub const PREVIEW_TARGET_DIMENSION_PX: u32 = DISPLAY_TARGET_DIMENSION_PX;

/// Batas resolusi minimal saat adaptasi kompresi display: 1.024 piksel.
pub const DISPLAY_MIN_DIMENSION_PX: u32 = 1_024;

/// Batas maksimal ukuran berkas display JPEG: 5 MiB (5.242.880 bytes).
pub const DISPLAY_MAX_BYTES_JPEG: u64 = 5 * 1024 * 1024;

/// Batas maksimal ukuran berkas display PNG ber-alpha: 10 MiB (10.485.760 bytes).
/// Alasan: PNG lossless pada foto udara berentropi tinggi tidak dapat mencapai 2.048 px dalam 5 MiB,
/// sedangkan JPEG bisa.
pub const DISPLAY_MAX_BYTES_PNG_ALPHA: u64 = 10 * 1024 * 1024;

/// Batas maksimal ukuran berkas display default (kompatibilitas mundur).
pub const MAX_DISPLAY_FILE_SIZE_BYTES: u64 = DISPLAY_MAX_BYTES_JPEG;

/// Tangga dimensi target adaptif untuk display PNG ber-alpha (sisi terpanjang).
pub const PNG_DIMENSION_LADDER: [u32; 10] =
    [4096, 3584, 3072, 2560, 2304, 2048, 1792, 1536, 1280, 1024];

/// Jumlah maksimal riwayat job yang dipertahankan pada tabel SQLite `import_job`.
pub const MAX_JOB_HISTORY_RETENTION: usize = 20;
