//! Streaming check that a JPEG reaches its end-of-image marker. Pure.
//!
//! Import already reads every source once, in chunks, to hash it
//! ([`super::import_io`]). [`JpegIntegrity`] is fed those same chunks, so a
//! file whose data stops early (an interrupted copy or download) is rejected
//! as [`crate::models::ImportError::DamagedImage`] without a second read. The
//! image decoder would otherwise pad such a file with grey and the plugins
//! would analyse the padding as if it were real imagery.
//!
//! The checker walks the marker segments from SOI to EOI. Segment payloads
//! are skipped by their declared length, so an EOI inside an embedded EXIF
//! thumbnail is never mistaken for the real one; entropy-coded scan data is
//! skipped up to the next marker (`FF 00` stuffing and `RSTn` stay inside the
//! scan). Bytes after EOI are ignored.

/// Where the walk currently is.
#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    /// Expecting the two SOI bytes; the value is how many were seen.
    Soi(u8),
    /// Between segments: the next byte must be `0xFF`.
    ExpectMarker,
    /// After `0xFF`: fill bytes or the marker code.
    Marker,
    /// Reading the high byte of a segment length.
    LengthHigh { marker: u8 },
    /// Reading the low byte of a segment length.
    LengthLow { marker: u8, high: u8 },
    /// Skipping a segment payload.
    Skip { marker: u8, remaining: usize },
    /// Inside entropy-coded scan data.
    Scan,
    /// Saw `0xFF` inside scan data.
    ScanFf,
    /// EOI reached; everything after it is ignored.
    Done,
    /// The structure is broken; the message says how.
    Damaged(String),
}

/// Incremental JPEG structure checker. Feed it the file in order with
/// [`Self::feed`], then call [`Self::finish`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JpegIntegrity {
    state: State,
    offset: usize,
}

impl Default for JpegIntegrity {
    fn default() -> Self {
        Self::new()
    }
}

impl JpegIntegrity {
    /// A checker positioned before the first byte of the file.
    pub fn new() -> Self {
        Self {
            state: State::Soi(0),
            offset: 0,
        }
    }

    /// Advances the walk over the next chunk of the file.
    pub fn feed(&mut self, chunk: &[u8]) {
        let mut i = 0;
        while i < chunk.len() {
            match &mut self.state {
                State::Done | State::Damaged(_) => return,
                State::Skip { marker, remaining } => {
                    let step = (*remaining).min(chunk.len() - i);
                    *remaining -= step;
                    i += step;
                    self.offset += step;
                    if *remaining == 0 {
                        self.state = after_segment(*marker);
                    }
                }
                State::Scan => {
                    // Fast path: entropy data up to the next 0xFF.
                    match chunk[i..].iter().position(|&b| b == 0xFF) {
                        Some(pos) => {
                            i += pos + 1;
                            self.offset += pos + 1;
                            self.state = State::ScanFf;
                        }
                        None => {
                            self.offset += chunk.len() - i;
                            i = chunk.len();
                        }
                    }
                }
                _ => {
                    let byte = chunk[i];
                    self.state = self.step(byte);
                    i += 1;
                    self.offset += 1;
                }
            }
        }
    }

    /// `Ok(())` when the EOI marker was reached, otherwise why not.
    pub fn finish(&self) -> Result<(), String> {
        match &self.state {
            State::Done => Ok(()),
            State::Damaged(reason) => Err(reason.clone()),
            _ => Err(
                "the JPEG data ends before its end-of-image marker; the file is incomplete"
                    .to_string(),
            ),
        }
    }

    fn step(&self, byte: u8) -> State {
        let at = self.offset;
        match self.state {
            State::Soi(seen) => match (seen, byte) {
                (0, 0xFF) => State::Soi(1),
                (1, 0xD8) => State::ExpectMarker,
                _ => State::Damaged("the file does not start with a JPEG SOI marker".into()),
            },
            State::ExpectMarker if byte == 0xFF => State::Marker,
            State::ExpectMarker => {
                State::Damaged(format!("a JPEG marker was expected at byte {at}"))
            }
            State::Marker | State::ScanFf => on_marker_byte(self.state == State::ScanFf, byte),
            State::LengthHigh { marker } => State::LengthLow { marker, high: byte },
            State::LengthLow { marker, high } => {
                let length = usize::from(u16::from_be_bytes([high, byte]));
                match length {
                    0 | 1 => State::Damaged(format!(
                        "the JPEG segment ending at byte {at} has an invalid length"
                    )),
                    2 => after_segment(marker),
                    _ => State::Skip {
                        marker,
                        remaining: length - 2,
                    },
                }
            }
            // Handled in `feed`.
            State::Skip { .. } | State::Scan | State::Done | State::Damaged(_) => {
                self.state.clone()
            }
        }
    }
}

/// The byte after `0xFF`, either between segments or inside scan data.
fn on_marker_byte(in_scan: bool, byte: u8) -> State {
    match byte {
        0xFF => State::Marker,
        0x00 if in_scan => State::Scan,
        0xD0..=0xD7 if in_scan => State::Scan,
        0xD9 => State::Done,
        0x01 | 0xD0..=0xD7 => State::ExpectMarker,
        marker => State::LengthHigh { marker },
    }
}

/// Start-of-scan is followed by entropy data; every other segment by a marker.
fn after_segment(marker: u8) -> State {
    if marker == 0xDA {
        State::Scan
    } else {
        State::ExpectMarker
    }
}

/// Convenience wrapper over a complete buffer.
pub fn check_jpeg(bytes: &[u8]) -> Result<(), String> {
    let mut checker = JpegIntegrity::new();
    checker.feed(bytes);
    checker.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x * 5) as u8, (y * 9) as u8, 120])
        });
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85)
            .encode_image(&img)
            .unwrap();
        out
    }

    #[test]
    fn complete_jpeg_passes() {
        assert_eq!(check_jpeg(&jpeg(40, 30)), Ok(()));
    }

    #[test]
    fn every_truncation_fails() {
        let full = jpeg(40, 30);
        for cut in 0..full.len() - 1 {
            assert!(check_jpeg(&full[..cut]).is_err(), "cut at {cut} passed");
        }
    }

    #[test]
    fn result_does_not_depend_on_chunking() {
        let full = jpeg(64, 64);
        for chunk in [1, 2, 3, 7, 64, 4096] {
            let mut checker = JpegIntegrity::new();
            for part in full.chunks(chunk) {
                checker.feed(part);
            }
            assert_eq!(checker.finish(), Ok(()), "chunk size {chunk}");
            let mut cut = JpegIntegrity::new();
            for part in full[..full.len() / 2].chunks(chunk) {
                cut.feed(part);
            }
            assert!(cut.finish().is_err(), "chunk size {chunk}");
        }
    }

    #[test]
    fn trailing_bytes_after_eoi_are_ignored() {
        let mut data = jpeg(8, 8);
        data.extend_from_slice(b"trailer written by some cameras");
        assert_eq!(check_jpeg(&data), Ok(()));
    }

    #[test]
    fn eoi_inside_a_segment_payload_is_not_the_end() {
        // APP1 whose payload contains FF D9, then the file stops.
        let data = [0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x06, 0xFF, 0xD9, 0x00, 0x00];
        assert!(check_jpeg(&data).is_err());
    }

    #[test]
    fn header_only_and_garbage_fail() {
        assert!(check_jpeg(b"\xFF\xD8\xFFnot a jpeg").is_err());
        assert!(check_jpeg(b"").is_err());
        assert!(check_jpeg(b"\x89PNG").is_err());
    }
}
