//! Data structure for IDCT-scaled JPEG decompression results.
//!
//! Components defined in this file:
//! - `JpegIdctDecoded`: Dimensions and RGB pixel buffer produced by IDCT decoding.

/// Result of JPEG decompression in the scaled DCT domain.
pub struct JpegIdctDecoded {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}
