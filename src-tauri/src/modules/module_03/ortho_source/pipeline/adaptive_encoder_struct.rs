//! Berkas ini mendefinisikan struktur data untuk encoder display adaptif (JPEG & PNG).
//!
//! Komponen yang didefinisikan dalam berkas ini:
//! - `AdaptiveEncodeResult`: Hasil akhir loop kompresi adaptif display.
//! - `CancellableWriter`: Wrapper `Write + Seek` yang memeriksa `CancellationToken` di setiap blok I/O.
//! - `PngEncodeSettings`: Parameter kompresi dan filter untuk encoding PNG.

use std::io::{Seek, Write};
use std::path::PathBuf;

use crate::modules::module_03::ortho_source::job_manager::CancellationToken;

/// Hasil dari loop kompresi adaptif display.
#[derive(Debug, Clone)]
pub struct AdaptiveEncodeResult {
    pub display_path: PathBuf,
    pub display_size_bytes: u64,
    pub final_dimensions: [u32; 2],
    pub format: String,
    pub warnings: Vec<String>,
}

/// Wrapper `std::io::Write` + `std::io::Seek` yang memeriksa `CancellationToken` pada setiap blok write.
pub struct CancellableWriter<'a, W: Write> {
    inner: W,
    token: Option<&'a CancellationToken>,
}

impl<'a, W: Write> CancellableWriter<'a, W> {
    /// Membuat `CancellableWriter` baru yang membungkus writer internal dengan token pembatalan opsional.
    pub fn new(inner: W, token: Option<&'a CancellationToken>) -> Self {
        Self { inner, token }
    }
}

impl<'a, W: Write> Write for CancellableWriter<'a, W> {
    /// Menulis buffer ke writer internal dan mengembalikan error jika dibatalkan.
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if let Some(t) = self.token {
            if t.is_cancelled() {
                return Err(std::io::Error::other(
                    "Operasi dibatalkan saat proses kompresi display",
                ));
            }
        }
        self.inner.write(buf)
    }

    /// Melakukan flush ke writer internal dan mengembalikan error jika dibatalkan.
    fn flush(&mut self) -> std::io::Result<()> {
        if let Some(t) = self.token {
            if t.is_cancelled() {
                return Err(std::io::Error::other(
                    "Operasi dibatalkan saat proses kompresi display",
                ));
            }
        }
        self.inner.flush()
    }
}

impl<'a, W: Write + Seek> Seek for CancellableWriter<'a, W> {
    /// Menggeser posisi cursor writer internal dan mengembalikan error jika dibatalkan.
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        if let Some(t) = self.token {
            if t.is_cancelled() {
                return Err(std::io::Error::other(
                    "Operasi dibatalkan saat proses kompresi display",
                ));
            }
        }
        self.inner.seek(pos)
    }
}

/// Parameter encode PNG (kompresi dan filter).
#[derive(Debug, Clone, Copy)]
pub struct PngEncodeSettings {
    pub compression: png::Compression,
    pub filter: png::FilterType,
    pub adaptive: png::AdaptiveFilterType,
}

impl Default for PngEncodeSettings {
    /// Mengembalikan pengaturan default encode PNG (Default compression, Sub filter, Adaptive).
    fn default() -> Self {
        Self {
            compression: png::Compression::Default,
            filter: png::FilterType::Sub,
            adaptive: png::AdaptiveFilterType::Adaptive,
        }
    }
}
