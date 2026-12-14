//! Centralized constants for file size limits, image dimensions, memory buffers, and display resolution.
//!
//! Constant Limits:
//! - `MAX_IMAGE_FILE_SIZE_BYTES`: Option A image file size limit (50 MB).
//! - `MAX_TIFF_FILE_SIZE_BYTES`: Option B GeoTIFF file size limit (250 MB).
//! - `MAX_OPTION_A_PIXELS` / `MAX_OPTION_B_PIXELS`: Total image megapixel limits (144 MP / 500 MP).
//! - `MAX_IMAGE_DIMENSION_PX`: Maximum width/height for Option A images (16,384 pixels).
//! - `MAX_PROGRESSIVE_JPEG_PIXELS`: Maximum pixel tolerance for progressive JPEG (40 MP).
//! - `MAX_TIFF_DIMENSION_PX`: Maximum width/height for GeoTIFF images (25,000 pixels).
//! - `DISPLAY_TARGET_DIMENSION_PX`: Optimal WebGL display dimension (4,096 pixels).
//! - `DISPLAY_MAX_BYTES_JPEG` / `DISPLAY_MAX_BYTES_PNG_ALPHA`: Display byte size limits (5 MB / 10 MB).
//! - `PNG_DIMENSION_LADDER`: Adaptive dimension ladder for alpha PNG display compression.

/// Maximum file size for Option A images (JPG/PNG): 50 MB (52,428,800 bytes).
pub const MAX_IMAGE_FILE_SIZE_BYTES: u64 = 50 * 1024 * 1024;

/// Maximum file size for Option B images (TIFF/GeoTIFF): 250 MB (262,144,000 bytes).
pub const MAX_TIFF_FILE_SIZE_BYTES: u64 = 250 * 1024 * 1024;

/// Maximum total pixel count for Option A images (144 Megapixels).
pub const MAX_OPTION_A_PIXELS: u64 = 144_000_000;

/// Maximum total pixel count for Option B images (500 Megapixels).
pub const MAX_OPTION_B_PIXELS: u64 = 500_000_000;

/// Maximum dimension per side for Option A images (JPG/PNG): 16,384 pixels.
pub const MAX_IMAGE_DIMENSION_PX: u32 = 16_384;

/// Maximum resolution for progressive JPEGs: 40 Megapixels (40,000,000 pixels).
pub const MAX_PROGRESSIVE_JPEG_PIXELS: u64 = 40_000_000;

/// Maximum dimension per side for Option B images (TIFF/GeoTIFF): 25,000 pixels.
pub const MAX_TIFF_DIMENSION_PX: u32 = 25_000;

/// Target maximum resolution for display (longest side): 4,096 pixels.
pub const DISPLAY_TARGET_DIMENSION_PX: u32 = 4_096;

/// Minimum resolution floor during adaptive display compression: 1,024 pixels.
pub const DISPLAY_MIN_DIMENSION_PX: u32 = 1_024;

/// Maximum display file size for JPEG: 5 MiB (5,242,880 bytes).
pub const DISPLAY_MAX_BYTES_JPEG: u64 = 5 * 1024 * 1024;

/// Maximum display file size for alpha PNG: 10 MiB (10,485,760 bytes).
/// Reason: Lossless PNG on high-entropy aerial imagery cannot fit 2,048 px within 5 MiB,
/// whereas JPEG can.
pub const DISPLAY_MAX_BYTES_PNG_ALPHA: u64 = 10 * 1024 * 1024;

/// Adaptive target dimension ladder for alpha PNG display output (longest side).
pub const PNG_DIMENSION_LADDER: [u32; 10] =
    [4096, 3584, 3072, 2560, 2304, 2048, 1792, 1536, 1280, 1024];

/// Maximum number of job history records retained in the SQLite `import_job` table.
pub const MAX_JOB_HISTORY_RETENTION: usize = 20;
