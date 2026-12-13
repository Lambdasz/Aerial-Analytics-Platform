//! Data structures for the adaptive display encoder (JPEG & PNG).
//!
//! Components defined in this file:
//! - `AdaptiveEncodeResult`: Final result of the adaptive display compression loop.
//! - `CancellableWriter`: `Write` wrapper that checks `CancellationToken` on every I/O block.
//! - `PngEncodeSettings`: Compression and filter parameters for PNG encoding.

use std::io::Write;

use crate::modules::module_03::ortho_source::job_manager::CancellationToken;

/// Result of the adaptive display compression loop.
#[derive(Debug, Clone)]
pub struct AdaptiveEncodeResult {
    pub display_size_bytes: u64,
    pub final_dimensions: [u32; 2],
    pub format: String,
    pub warnings: Vec<String>,
}

/// `std::io::Write` + `std::io::Seek` wrapper that checks `CancellationToken` on every write block.
pub struct CancellableWriter<'a, W: Write> {
    inner: W,
    token: Option<&'a CancellationToken>,
}

impl<'a, W: Write> CancellableWriter<'a, W> {
    /// Creates a new `CancellableWriter` wrapping the inner writer with an optional cancellation token.
    pub fn new(inner: W, token: Option<&'a CancellationToken>) -> Self {
        Self { inner, token }
    }
}

impl<'a, W: Write> Write for CancellableWriter<'a, W> {
    /// Writes the buffer to the inner writer and returns an error if cancelled.
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if let Some(t) = self.token {
            if t.is_cancelled() {
                return Err(std::io::Error::other(
                    "Operation cancelled during display compression",
                ));
            }
        }
        self.inner.write(buf)
    }

    /// Flushes the inner writer and returns an error if cancelled.
    fn flush(&mut self) -> std::io::Result<()> {
        if let Some(t) = self.token {
            if t.is_cancelled() {
                return Err(std::io::Error::other(
                    "Operation cancelled during display compression",
                ));
            }
        }
        self.inner.flush()
    }
}

/// PNG encoding parameters (compression and filter).
#[derive(Debug, Clone, Copy)]
pub struct PngEncodeSettings {
    pub compression: png::Compression,
    pub filter: png::FilterType,
    pub adaptive: png::AdaptiveFilterType,
}

impl Default for PngEncodeSettings {
    /// Returns the default PNG encoding settings (Default compression, Sub filter, Adaptive).
    fn default() -> Self {
        Self {
            compression: png::Compression::Default,
            filter: png::FilterType::Sub,
            adaptive: png::AdaptiveFilterType::Adaptive,
        }
    }
}
