//! Data structure for IDCT-scaled JPEG decompression results.
//!
//! Components defined in this file:
//! - `JpegIdctDecoded`: Dimensions and RGB pixel buffer produced by IDCT decoding.

/// Result of JPEG decompression in the scaled DCT domain.
pub struct JpegIdctDecoded {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixel bytes, row by row.
    pub pixels: Vec<u8>,
}
