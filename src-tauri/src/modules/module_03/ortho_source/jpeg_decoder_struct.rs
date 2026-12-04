//! Berkas ini mendefinisikan struktur hasil dekompresi JPEG berskala IDCT.
//!
//! Komponen yang didefinisikan dalam berkas ini:
//! - `JpegIdctDecoded`: Struktur dimensi dan buffer piksel RGB hasil dekode IDCT.

/// Hasil dekompresi JPEG pada domain DCT berskala.
pub struct JpegIdctDecoded {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}
