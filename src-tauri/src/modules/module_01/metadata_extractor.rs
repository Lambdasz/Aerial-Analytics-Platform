//! Image Metadata Extraction (Module 1.3).
//!
//! Extracts GPS coordinates, acquisition date, altitude, resolution, and
//! camera/flight tags from EXIF and XMP DJI data embedded in aerial images,
//! populating [`ImageMetadata`].
//!
//! ## Purity Boundary
//!
//! File entry points read source bytes. Format detection, tag merging and
//! completeness checks operate on in-memory values.
//!
//! `extract_metadata` is defined as the composition:
//!
//! ```text
//! read file bytes
//!   -> detect_format(header, extension)
//!   -> read_dimensions(bytes, format)
//!   -> read_exif(bytes) + from_exif(&exif)
//!   -> parse_xmp_dji(bytes)
//!   -> merge_tags(exif, xmp, dimensions, format)
//! ```
//!
//! The EXIF entities (`read_exif` + `from_exif`) are backed by the
//! `kamadak-exif` library, so the module never hand-parses TIFF IFDs for
//! tags. XMP DJI (`parse_xmp_dji`) and dimension reading
//! (`read_dimensions`) use the same source bytes.
//!
//! A missing individual tag is not an error: fields are simply left as
//! `None` in [`ImageMetadata`]. A malformed XMP DJI packet counts as a
//! missing tag, not a failure — optional telemetry never discards the rest
//! of the extraction. An EXIF block that is absent or too broken to
//! salvage also leaves the tags default (`None`), not an error.
//! [`MetadataError`] is reserved for cases where the file itself cannot
//! be read, is not a supported image format, or has an unparseable
//! dimension header.
//!
//! ## Module Contracts
//!
//! | Function | Direction | Purpose |
//! |----------|-----------|---------|
//! | `to_plugin_metadata` | Module 1 → Module 2 | Pre-flight image metadata for `plugin_manager::payload::preflight_check` |
//! | [`describe_completeness`] | Module 1 → Module 1.5 | Missing-tag report feeding Image Quality Checking |
//! | [`read_dng`] | Module 1 → other modules | Reads one DNG into `ImageMetadata` without exposing the TIFF parsers |
//! | `super::dng_preview::read_dng_preview` | Module 1 → other modules | The stored JPEG preview of one DNG, so a browser can display it |

use crate::models::drone_profile::RawTags;
use crate::models::image::{ImageFormat, ImageMetadata};
use crate::modules::module_01::error::MetadataError;
use chrono::NaiveDateTime;
use exif::{In, Reader, Tag, Value};
use serde::{Deserialize, Serialize};
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// Raw EXIF tags read from a JPEG APP1 segment or DNG IFD0, prior to being
/// merged into [`ImageMetadata`].
///
/// Field presence mirrors [`ImageMetadata`]'s EXIF-sourced fields; a `None`
/// means the tag was absent from the file, not that parsing failed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct RawExifTags {
    /// Raw `GPSLatitude` + `GPSLatitudeRef` as a signed decimal-degree value.
    pub gps_latitude: Option<f64>,
    /// Raw `GPSLongitude` + `GPSLongitudeRef` as a signed decimal-degree value.
    pub gps_longitude: Option<f64>,
    /// Raw `GPSAltitude` + `GPSAltitudeRef` in metres.
    pub gps_altitude_m: Option<f64>,
    /// Raw `GPSImgDirection` in degrees clockwise from true north.
    pub gps_img_direction: Option<f64>,
    /// Raw `DateTimeOriginal` tag, unparsed (EXIF format `YYYY:MM:DD HH:MM:SS`).
    pub date_time_original_raw: Option<String>,
    /// `Make` tag.
    pub make: Option<String>,
    /// `Model` tag.
    pub camera_model_name: Option<String>,
    /// `ExposureTime` tag in seconds.
    pub exposure_time_s: Option<f64>,
    /// `FNumber` tag.
    pub f_number: Option<f32>,
    /// `ISOSpeedRatings` tag.
    pub iso: Option<u32>,
    /// `FocalLength` tag in millimetres.
    pub focal_length_mm: Option<f32>,
    /// `FocalLengthIn35mmFilm` tag.
    pub focal_length_35mm: Option<u16>,
    /// `Flash` tag (raw bitfield).
    pub flash: Option<u16>,
    /// `WhiteBalance` tag (raw code).
    pub white_balance: Option<u16>,
    /// `MeteringMode` tag (raw code).
    pub metering_mode: Option<u16>,
    /// `ExposureMode` tag (raw code).
    pub exposure_mode: Option<u16>,
    /// `DigitalZoomRatio` tag.
    pub digital_zoom_ratio: Option<f32>,
    /// `ColorSpace` tag (raw code).
    pub color_space: Option<u16>,
    /// `Orientation` tag.
    pub orientation: Option<u16>,
}

/// Raw XMP DJI drone-telemetry tags read from a JPEG APP1 XMP packet.
///
/// `None` for any tag when the file has no DJI XMP packet (e.g. non-DJI
/// drones) or the specific tag is absent.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct RawXmpTags {
    /// `drone-dji:AbsoluteAltitude`.
    pub absolute_altitude_m: Option<f64>,
    /// `drone-dji:RelativeAltitude`.
    pub relative_altitude_m: Option<f64>,
    /// `drone-dji:GimbalRollDegree`.
    pub gimbal_roll_degree: Option<f32>,
    /// `drone-dji:GimbalYawDegree`.
    pub gimbal_yaw_degree: Option<f32>,
    /// `drone-dji:GimbalPitchDegree`.
    pub gimbal_pitch_degree: Option<f32>,
    /// `drone-dji:FlightRollDegree`.
    pub flight_roll_degree: Option<f32>,
    /// `drone-dji:FlightYawDegree`.
    pub flight_yaw_degree: Option<f32>,
    /// `drone-dji:FlightPitchDegree`.
    pub flight_pitch_degree: Option<f32>,
    /// `drone-dji:FlightXSpeed`.
    pub flight_x_speed: Option<f32>,
    /// `drone-dji:FlightYSpeed`.
    pub flight_y_speed: Option<f32>,
    /// `drone-dji:FlightZSpeed`.
    pub flight_z_speed: Option<f32>,
}

/// Pixel dimensions read from a JPEG SOF0 segment or DNG IFD0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct PixelDimensions {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
}

/// Report of which [`ImageMetadata`] fields could and could not be
/// populated from a source image, consumed by Image Quality Checking (M1.5).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MetadataCompleteness {
    /// Names of fields that were successfully populated.
    pub present: Vec<String>,
    /// Names of fields that are `None` in the extracted metadata.
    pub missing: Vec<String>,
}

/// Extracts complete metadata for a single aerial image from disk.
///
/// # Purity
///
/// Impure — the only function in this module that performs file I/O. It is
/// defined as reading the file's bytes and then composing
/// [`detect_format`], `read_dimensions`, `read_exif`/`from_exif`,
/// `parse_xmp_dji`, and [`merge_tags`] (see module-level docs for the
/// exact pipeline).
///
/// # Arguments
///
/// * `path` — filesystem path to a JPEG or DNG aerial image.
///
/// # Returns
///
/// `Ok(ImageMetadata)` with every field populated that could be read; absent
/// tags are `None`, not an error.
///
/// # Errors
///
/// Returns [`MetadataError`] if the file cannot be read
/// ([`MetadataError::Io`]), is not a supported format
/// ([`MetadataError::UnsupportedFormat`], [`MetadataError::MagicMismatch`]),
/// or has an unparseable dimension header
/// ([`MetadataError::MalformedExif`]). A missing, present-but-corrupt or
/// partially salvageable EXIF block is never an error: it composes into
/// the tags that could be read (see `read_exif`). A malformed XMP DJI
/// packet is not an error: it leaves the flight-telemetry fields `None`
/// like a missing tag.
pub(crate) fn extract_metadata(path: &Path) -> Result<ImageMetadata, MetadataError> {
    extract_with_diagnostic(path).map(|(metadata, _)| metadata)
}

/// Extracts usable tags together with a diagnostic if an embedded EXIF block
/// was damaged. An image with no EXIF block has no diagnostic.
pub(super) fn extract_with_diagnostic(
    path: &Path,
) -> Result<(ImageMetadata, Option<&'static str>), MetadataError> {
    extract_with_raw_tags(path).map(|(metadata, _, diagnostic)| (metadata, diagnostic))
}

/// Reads every EXIF and XMP tag of an image as text, keyed
/// `EXIF:<TagName>` / `XMP:<prefix>:<Name>` (see `raw_tags`).
///
/// Used to show what a drone writes and to run drone recipes. The result
/// includes GPS tags: redact them before anything leaves the app.
///
/// # Errors
///
/// The same as `extract_metadata`: only an unreadable or unsupported file.
pub fn read_raw_tags(path: &Path) -> Result<RawTags, MetadataError> {
    extract_with_raw_tags(path).map(|(_, tags, _)| tags)
}

/// [`extract_with_diagnostic`] plus every raw tag, from one read of the file.
pub(super) fn extract_with_raw_tags(
    path: &Path,
) -> Result<(ImageMetadata, RawTags, Option<&'static str>), MetadataError> {
    let mut file = std::fs::File::open(path)?;
    let extension = path
        .extension()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let mut header = Vec::with_capacity(16);
    file.by_ref().take(16).read_to_end(&mut header)?;
    // detect_format has no path, so its errors carry an empty one; fill in
    // the file that actually failed.
    let format = detect_format(&header, extension).map_err(|err| match err {
        MetadataError::UnsupportedFormat { extension, .. } => MetadataError::UnsupportedFormat {
            path: path.display().to_string(),
            extension,
        },
        MetadataError::MagicMismatch { .. } => MetadataError::MagicMismatch {
            path: path.display().to_string(),
        },
        other => other,
    })?;
    file.seek(SeekFrom::Start(0))?;
    // A JPEG keeps everything this module reads before the scan data, so
    // only that prefix is loaded. A DNG is a TIFF container whose parsers
    // index the whole file, so it is read in full.
    let bytes = match format {
        // `read_jpeg_head` reads byte by byte; buffer so that is not a syscall each.
        ImageFormat::Jpeg => read_jpeg_head(&mut BufReader::with_capacity(1 << 16, &mut file))?,
        ImageFormat::Dng => {
            let mut all = Vec::with_capacity(file.metadata()?.len() as usize + 1);
            file.read_to_end(&mut all)?;
            all
        }
    };
    let dimensions = read_dimensions(&bytes, format)?;
    // Absent, corrupt or partially salvageable EXIF never fails the
    // extraction (see `read_exif`): whatever was recovered composes into
    // the tags, the rest stay `None`.
    let (exif, diagnostic) = read_exif(&bytes);
    let packet = xmp_packet(&bytes, format);
    let raw_tags = raw_tags::collect_raw_tags(exif.as_ref(), packet);
    let exif = exif.map(|exif| from_exif(&exif)).unwrap_or_default();
    // Never fails: a malformed XMP packet leaves flight telemetry unset
    // instead of discarding the EXIF, GPS and dimensions above.
    let xmp = packet.map(parse_xmp_dji).unwrap_or_default();
    Ok((
        merge_tags(exif, xmp, dimensions, format),
        raw_tags,
        diagnostic,
    ))
}

/// Reads a single DNG file from disk and returns its metadata.
///
/// This is the entry point other modules use to read a DNG. It exists so
/// callers never have to reach into the TIFF/IFD machinery of this module:
/// the DNG container is parsed here, and the caller receives the same
/// [`ImageMetadata`] an import would produce.
///
/// The file is sniffed before it is parsed. A file that is not a DNG is
/// rejected as the wrong format, not as a broken one: a JPEG handed to this
/// function reports [`MetadataError::UnsupportedFormat`] rather than the
/// [`MetadataError::MalformedExif`] that parsing it as a DNG would produce.
/// The one exception is a `.dng` whose header is not TIFF at all, which
/// reports [`MetadataError::MagicMismatch`] — the extension promised a DNG
/// and the bytes did not deliver one.
///
/// A plain TIFF named `.dng` is accepted, because the format sniff cannot
/// tell a DNG from a TIFF and this module treats them the same. No DNG
/// version check is performed.
///
/// # Purity
///
/// Impure — it opens the file to sniff the header, then delegates the read
/// to `extract_metadata`.
///
/// # Arguments
///
/// * `path` — filesystem path to a DNG aerial image.
///
/// # Returns
///
/// `Ok(ImageMetadata)` with every field populated that could be read; absent
/// tags are `None`, not an error. An absent or unsalvageable EXIF block
/// composes into default tags the same way `extract_metadata` treats a
/// JPEG, so it is not an error either.
///
/// # Errors
///
/// [`MetadataError::UnsupportedFormat`] if the file is not a DNG,
/// [`MetadataError::MagicMismatch`] if a `.dng` does not start with TIFF
/// magic, and [`MetadataError::Io`] if it cannot be read. Parsing a present
/// EXIF segment that is broken does not fail the read; whatever kamadak
/// recovers composes into the tags and the rest stay `None`.
///
/// # Module Contract
///
/// **Module 1.3 → other modules (DNG read)**.
pub fn read_dng(path: &Path) -> Result<ImageMetadata, MetadataError> {
    require_dng_file(path)?;
    extract_metadata(path)
}

/// Checks that `path` really is a DNG before anything tries to parse it.
///
/// This is the shared gate for every DNG reader in Module 1, so a reader
/// cannot disagree with another about what counts as a DNG.
///
/// # Purity
///
/// Impure — opens the file to read its header.
///
/// # Arguments
///
/// * `path` — filesystem path to the candidate file.
///
/// # Returns
///
/// `Ok(())` when the file is a DNG.
///
/// # Errors
///
/// [`MetadataError::UnsupportedFormat`] when the file is not a DNG at all,
/// and [`MetadataError::MagicMismatch`] when a `.dng` does not start with
/// TIFF magic. A `.dng` whose header is not TIFF is reported as a mismatch
/// rather than an unsupported format: the extension promised a DNG and the
/// bytes did not deliver one.
pub(super) fn require_dng_file(path: &Path) -> Result<(), MetadataError> {
    let extension = normalized_extension(path);
    let mut file = std::fs::File::open(path)?;
    let mut header = Vec::with_capacity(16);
    file.by_ref().take(16).read_to_end(&mut header)?;
    match detect_format(&header, &extension) {
        Ok(ImageFormat::Dng) => Ok(()),
        Err(MetadataError::MagicMismatch { .. }) if extension == "dng" => {
            Err(MetadataError::MagicMismatch {
                path: path.display().to_string(),
            })
        }
        _ => Err(MetadataError::UnsupportedFormat {
            path: path.display().to_string(),
            extension,
        }),
    }
}

/// The file's extension, lowercased and without a leading dot, matching how
/// [`detect_format`] normalizes it.
fn normalized_extension(path: &Path) -> String {
    path.extension()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .trim_start_matches('.')
        .to_ascii_lowercase()
}

/// Determines the image format from the file extension and leading bytes.
///
/// # Purity
///
/// Pure.
///
/// # Arguments
///
/// * `header` — first bytes of the file, sufficient to check a magic number.
/// * `extension` — file extension without the leading dot (e.g. `"jpg"`).
///
/// # Returns
///
/// `Ok(ImageFormat)` matching both the extension and the magic bytes.
///
/// # Errors
///
/// [`MetadataError::UnsupportedFormat`] if the extension is not `jpg`/`jpeg`/`dng`.
/// [`MetadataError::MagicMismatch`] if the extension is supported but `header`
/// does not match its magic number.
///
/// A `.dng` file is a TIFF container, so the sniff accepts either TIFF magic
/// (little- or big-endian). A plain TIFF passes as DNG — a ≥16-byte header
/// cannot tell them apart. `path` in the returned errors is always empty:
/// this function has no path, and callers that have one (e.g.
/// `image_importer::classify_file`) overwrite it.
/// SOURCE 1 (MAIN) : https://garykessler.net/library/file_sigs_GCK_latest.html
/// SOURCE 2 (JPEG-JPG) : https://loc.gov/preservation/digital/formats/fdd/fdd000018.shtml  
/// SOURCE 3 (DNG) : https://helpx.adobe.com/content/dam/help/en/camera-raw/digital-negative/jcr_content/root/content/flex/items/position/position-par/download_section_1690056821/download-1/TIFF6.pdf
pub(crate) fn detect_format(header: &[u8], extension: &str) -> Result<ImageFormat, MetadataError> {
    let extension = extension.trim_start_matches('.').to_ascii_lowercase();
    match extension.as_str() {
        "jpg" | "jpeg" => {
            if header.starts_with(&[0xFF, 0xD8, 0xFF]) {
                Ok(ImageFormat::Jpeg)
            } else {
                Err(MetadataError::MagicMismatch {
                    path: String::new(),
                })
            }
        }
        "dng" => {
            if header.starts_with(&[0x49, 0x49, 0x2A, 0x00])
                || header.starts_with(&[0x4D, 0x4D, 0x00, 0x2A])
            {
                Ok(ImageFormat::Dng)
            } else {
                Err(MetadataError::MagicMismatch {
                    path: String::new(),
                })
            }
        }
        _ => Err(MetadataError::UnsupportedFormat {
            path: String::new(),
            extension,
        }),
    }
}

/// Byte order of an embedded TIFF header (EXIF in JPEG APP1, or a DNG file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TiffEndian {
    Little,
    Big,
}

impl TiffEndian {
    fn decode_u16(self, bytes: [u8; 2]) -> u16 {
        match self {
            Self::Little => u16::from_le_bytes(bytes),
            Self::Big => u16::from_be_bytes(bytes),
        }
    }

    fn decode_u32(self, bytes: [u8; 4]) -> u32 {
        match self {
            Self::Little => u32::from_le_bytes(bytes),
            Self::Big => u32::from_be_bytes(bytes),
        }
    }
}

fn u16_at(data: &[u8], off: usize, endian: TiffEndian) -> Option<u16> {
    let b = data.get(off..off.checked_add(2)?)?;
    Some(endian.decode_u16([b[0], b[1]]))
}

pub(super) fn u32_at(data: &[u8], off: usize, endian: TiffEndian) -> Option<u32> {
    let b = data.get(off..off.checked_add(4)?)?;
    Some(endian.decode_u32([b[0], b[1], b[2], b[3]]))
}

/// One 12-byte IFD entry. `val_bytes` holds the raw 4-byte value field so
/// inline values (total size <= 4) can be read without endian confusion;
/// `val_u32` holds the same field decoded as an offset when the value is
/// stored out-of-line.
pub(super) struct IfdEntry {
    pub(super) tag: u16,
    pub(super) typ: u16,
    pub(super) count: u32,
    pub(super) val_bytes: [u8; 4],
    pub(super) val_u32: u32,
}

fn type_size(typ: u16) -> Option<u64> {
    match typ {
        1 | 2 | 7 => Some(1), // BYTE, ASCII, UNDEFINED
        3 => Some(2),         // SHORT
        4 | 9 => Some(4),     // LONG, SLONG
        5 | 10 => Some(8),    // RATIONAL, SRATIONAL
        _ => None,
    }
}

fn parse_ifd_entry(entry_bytes: &[u8; 12], endian: TiffEndian) -> IfdEntry {
    let val_bytes = [
        entry_bytes[8],
        entry_bytes[9],
        entry_bytes[10],
        entry_bytes[11],
    ];
    IfdEntry {
        tag: endian.decode_u16([entry_bytes[0], entry_bytes[1]]),
        typ: endian.decode_u16([entry_bytes[2], entry_bytes[3]]),
        count: endian.decode_u32([
            entry_bytes[4],
            entry_bytes[5],
            entry_bytes[6],
            entry_bytes[7],
        ]),
        val_bytes,
        val_u32: endian.decode_u32(val_bytes),
    }
}

pub(super) fn parse_ifd(
    tiff: &[u8],
    endian: TiffEndian,
    ifd_offset: usize,
) -> Result<Vec<IfdEntry>, MetadataError> {
    let bad = || MetadataError::MalformedExif("truncated IFD".to_string());
    let count = usize::from(u16_at(tiff, ifd_offset, endian).ok_or_else(bad)?);
    let start = ifd_offset.checked_add(2).ok_or_else(bad)?;
    let end = count
        .checked_mul(12)
        .and_then(|len| start.checked_add(len))
        .ok_or_else(bad)?;

    Ok(tiff
        .get(start..end)
        .ok_or_else(bad)?
        .as_chunks::<12>()
        .0
        .iter()
        .map(|entry_bytes| parse_ifd_entry(entry_bytes, endian))
        .collect())
}

pub(super) fn find_entry(entries: &[IfdEntry], tag: u16) -> Option<&IfdEntry> {
    entries.iter().find(|e| e.tag == tag)
}

/// Reads a blob of `len` bytes at `offset`, refusing anything longer than
/// `max_len`.
///
/// This exists beside [`entry_data`] because that helper caps a value at
/// 1 MB, which is too small for a real aerial preview JPEG. A DNG stores the
/// preview out of line, addressed by an offset and a length, so the two
/// numbers are read separately and the blob is fetched directly.
///
/// # Purity
///
/// Pure.
///
/// # Arguments
///
/// * `tiff` — the whole container.
/// * `offset` — byte offset of the blob within `tiff`.
/// * `len` — length of the blob in bytes.
/// * `max_len` — refuse any blob longer than this.
///
/// # Returns
///
/// `Some(&[u8])` for the blob, or `None` when the range is out of bounds,
/// `len` is zero, or `len` exceeds `max_len`.
pub(super) fn blob_at(tiff: &[u8], offset: usize, len: usize, max_len: usize) -> Option<&[u8]> {
    if len == 0 || len > max_len {
        return None;
    }
    tiff.get(offset..offset.checked_add(len)?)
}

/// Raw value bytes for an entry: inline when they fit in 4 bytes,
/// otherwise the slice at the stored offset.
fn entry_data<'a>(tiff: &'a [u8], entry: &'a IfdEntry) -> Option<&'a [u8]> {
    let size = type_size(entry.typ)?;
    let total = u64::from(entry.count).checked_mul(size)?;
    if total == 0 || total > 1_000_000 {
        return None;
    }
    if total <= 4 {
        // Inline: take the first `total` bytes of the value field in file
        // order (endian-independent for BYTE/ASCII/UNDEFINED; decoded
        // below for SHORT/LONG).
        Some(&entry.val_bytes[..total as usize])
    } else {
        let off = entry.val_u32 as usize;
        tiff.get(off..off.checked_add(total as usize)?)
    }
}

fn read_u16_val(tiff: &[u8], entries: &[IfdEntry], endian: TiffEndian, tag: u16) -> Option<u16> {
    let entry = find_entry(entries, tag)?;
    let data = entry_data(tiff, entry)?;
    match entry.typ {
        3 => u16_at(data, 0, endian),
        // Some writers emit these as LONG.
        4 => read_u32_val(tiff, entries, endian, tag).and_then(|v| u16::try_from(v).ok()),
        _ => None,
    }
}

pub(super) fn read_u32_val(
    tiff: &[u8],
    entries: &[IfdEntry],
    endian: TiffEndian,
    tag: u16,
) -> Option<u32> {
    let entry = find_entry(entries, tag)?;
    let data = entry_data(tiff, entry)?;
    match entry.typ {
        3 => read_u16_val(tiff, entries, endian, tag).map(u32::from),
        4 => u32_at(data, 0, endian),
        _ => None,
    }
}

/// SOURCE 1 (MAIN) : https://garykessler.net/library/file_sigs_GCK_latest.html
/// SOURCE 2 (List) : https://en.wikipedia.org/wiki/List_of_file_signatures
/// Validates the TIFF header and returns `(endian, ifd0_offset)`.
pub(super) fn tiff_header(tiff: &[u8]) -> Option<(TiffEndian, usize)> {
    let magic = tiff.get(0..4)?;
    let endian = match magic {
        [0x49, 0x49, 0x2A, 0x00] => TiffEndian::Little,
        [0x4D, 0x4D, 0x00, 0x2A] => TiffEndian::Big,
        _ => return None,
    };
    let off = u32_at(tiff, 4, endian)? as usize;
    Some((endian, off))
}

fn malformed(msg: &str) -> MetadataError {
    MetadataError::MalformedExif(msg.to_string())
}

/// Markers that stand alone, with no length field: `SOI`, `EOI`, `RSTn`,
/// `TEM`. The one definition both JPEG scanners use.
fn is_standalone_marker(code: u8) -> bool {
    code == 0xD8 || code == 0xD9 || (0xD0..=0xD7).contains(&code) || code == 0x01
}

/// Payload size of a marker segment from its big-endian length field, which
/// counts itself. `None` when the field is below its own 2 bytes.
fn segment_payload_len(length_field: [u8; 2]) -> Option<usize> {
    usize::from(u16::from_be_bytes(length_field)).checked_sub(2)
}

/// Walks the JPEG marker segments after SOI, yielding `(marker, payload)`.
///
/// Padding `0xFF` bytes and standalone markers (`SOI`, `EOI`, `RSTn`, `TEM`)
/// are skipped. The walk ends after the SOS segment (the metadata section is
/// over) or after the first error. Yields nothing when `bytes` is not a JPEG.
fn jpeg_segments(bytes: &[u8]) -> impl Iterator<Item = Result<(u8, &[u8]), MetadataError>> {
    let mut pos = 2;
    let mut done = bytes.len() < 4 || bytes[0..2] != [0xFF, 0xD8];
    std::iter::from_fn(move || {
        while !done && pos + 4 <= bytes.len() {
            if bytes[pos] != 0xFF {
                done = true;
                return Some(Err(malformed("invalid JPEG marker")));
            }
            let mut code_pos = pos + 1;
            while code_pos < bytes.len() && bytes[code_pos] == 0xFF {
                code_pos += 1;
            }
            if code_pos >= bytes.len() {
                break;
            }
            let code = bytes[code_pos];
            if is_standalone_marker(code) {
                pos = code_pos + 1;
                continue;
            }
            if code_pos + 3 > bytes.len() {
                done = true;
                return Some(Err(malformed("truncated JPEG segment header")));
            }
            let Some(payload_len) = segment_payload_len([bytes[code_pos + 1], bytes[code_pos + 2]])
            else {
                done = true;
                return Some(Err(malformed("invalid JPEG segment length")));
            };
            let data_start = code_pos + 3;
            let data_end = data_start + payload_len;
            if data_end > bytes.len() {
                done = true;
                return Some(Err(malformed("truncated JPEG segment")));
            }
            // SOS (start of scan) ends the metadata section.
            done = code == 0xDA;
            pos = data_end;
            return Some(Ok((code, &bytes[data_start..data_end])));
        }
        None
    })
}

// ============================================================================
// The EXIF layer is read by `kamadak-exif` (see `read_exif`); the XMP DJI
// packet and the dimension readers below remain hand-written.
// ============================================================================

/// Whether `code` is a start-of-frame marker (SOF0–SOF15 minus DHT `0xC4`,
/// JPG `0xC8` and DAC `0xCC`), so progressive, extended and arithmetic-coded
/// JPEGs report their dimensions too.
pub(super) fn is_sof_marker(code: u8) -> bool {
    matches!(code, 0xC0..=0xCF) && !matches!(code, 0xC4 | 0xC8 | 0xCC)
}

/// Reads JPEG dimensions by scanning for the first SOF marker.
pub(super) fn jpeg_dimensions(bytes: &[u8]) -> Result<PixelDimensions, MetadataError> {
    if bytes.len() < 4 || bytes[0..2] != [0xFF, 0xD8] {
        return Err(malformed("not a JPEG"));
    }
    let segments: Vec<(u8, &[u8])> = jpeg_segments(bytes).collect::<Result<_, _>>()?;

    segments
        .into_iter()
        .filter(|(code, _)| is_sof_marker(*code))
        .map(|(_, seg)| {
            if seg.len() < 7 {
                return Err(malformed("truncated SOF segment"));
            }
            let height = u16::from_be_bytes([seg[1], seg[2]]) as u32;
            let width = u16::from_be_bytes([seg[3], seg[4]]) as u32;
            if width == 0 || height == 0 {
                return Err(malformed("invalid SOF dimensions"));
            }
            Ok(PixelDimensions { width, height })
        })
        .next()
        .unwrap_or_else(|| Err(malformed("SOF marker not found")))
}

/// `(width, height)` of one IFD, `None` when either is absent or zero.
fn ifd_dimensions(tiff: &[u8], entries: &[IfdEntry], endian: TiffEndian) -> Option<(u32, u32)> {
    let width = read_u32_val(tiff, entries, endian, 256)?;
    let height = read_u32_val(tiff, entries, endian, 257)?;
    (width != 0 && height != 0).then_some((width, height))
}

/// Reads DNG/TIFF dimensions of the full-resolution image.
///
/// Many DNGs store a reduced-resolution preview in IFD0
/// (`NewSubfileType` bit 0 set) and the real image in a SubIFD (tag `0x14A`).
/// Candidates are IFD0 plus every readable SubIFD; the largest one that is
/// not flagged reduced-resolution wins, falling back to the largest overall.
fn tiff_dimensions(tiff: &[u8]) -> Result<PixelDimensions, MetadataError> {
    let (endian, ifd0_off) = tiff_header(tiff).ok_or_else(|| malformed("bad TIFF header"))?;
    let ifd0 = parse_ifd(tiff, endian, ifd0_off)?;
    let ifd0_dims = ifd_dimensions(tiff, &ifd0, endian);

    // (reduced_resolution, width, height)
    let is_reduced = |entries: &[IfdEntry]| {
        read_u32_val(tiff, entries, endian, 254).is_some_and(|kind| kind & 1 == 1)
    };
    let ifd0_candidate = ifd0_dims.map(|(w, h)| (is_reduced(&ifd0), w, h));
    let sub_candidates = find_entry(&ifd0, 0x14A).into_iter().flat_map(|sub| {
        // Offsets are LONG; a lone offset is stored inline in the value field.
        let offsets: Vec<u32> = match entry_data(tiff, sub) {
            Some(data) if sub.typ == 4 => (0..data.len() / 4)
                .filter_map(|i| u32_at(data, i * 4, endian))
                .collect(),
            _ => Vec::new(),
        };
        offsets.into_iter().filter_map(move |off| {
            let entries = parse_ifd(tiff, endian, off as usize).ok()?;
            ifd_dimensions(tiff, &entries, endian).map(|(w, h)| (is_reduced(&entries), w, h))
        })
    });
    let candidates: Vec<(bool, u32, u32)> =
        ifd0_candidate.into_iter().chain(sub_candidates).collect();

    let area = |(_, w, h): &(bool, u32, u32)| u64::from(*w) * u64::from(*h);
    let best = candidates
        .iter()
        .filter(|c| !c.0)
        .max_by_key(|c| area(c))
        .or_else(|| candidates.iter().max_by_key(|c| area(c)));
    match best {
        Some(&(_, width, height)) => Ok(PixelDimensions { width, height }),
        // Nothing usable anywhere: report the most specific IFD0 problem.
        None if read_u32_val(tiff, &ifd0, endian, 256).is_none() => {
            Err(malformed("missing ImageWidth"))
        }
        None if read_u32_val(tiff, &ifd0, endian, 257).is_none() => {
            Err(malformed("missing ImageLength"))
        }
        None => Err(malformed("invalid TIFF dimensions")),
    }
}

// ============================================================================
// The EXIF layer — kamadak-exif reads and parses the EXIF block itself
// (JPEG APP1 or DNG TIFF), and the functions below give the raw fields
// their meaning. XMP DJI and dimension reading stay hand-written: no
// library covers them.
// ============================================================================

/// Parses a JPEG EXIF segment or TIFF container without I/O.
///
/// Returns any recoverable fields and a diagnostic when the block is damaged.
/// A JPEG without an EXIF segment returns neither fields nor a diagnostic.
fn read_exif(bytes: &[u8]) -> (Option<exif::Exif>, Option<&'static str>) {
    let mut reader = Reader::new();
    reader.continue_on_error(true);
    let result = if bytes.starts_with(&[0xff, 0xd8]) {
        let packet = jpeg_segments(bytes)
            .filter_map(Result::ok)
            .filter(|(marker, _)| *marker == 0xe1)
            .find_map(|(_, data)| data.strip_prefix(b"Exif\0\0"));
        let Some(packet) = packet else {
            return (None, None);
        };
        reader.read_raw(packet.to_vec())
    } else {
        reader.read_from_container(&mut std::io::Cursor::new(bytes))
    };
    match result {
        Ok(exif) => (Some(exif), None),
        Err(err) => (
            err.distill_partial_result(|_| {}).ok(),
            Some("MALFORMED_EXIF"),
        ),
    }
}

/// Converts raw EXIF fields into normalized camera and GPS values.
///
/// kamadak hands over raw field values — `Rational` pairs, ASCII byte
/// strings, plain integers — so everything that gives a value *meaning*
/// happens here, reusing the module's own helpers: [`dms_magnitude`] +
/// [`apply_hemisphere`] for degree/minute/second GPS coordinates with
/// the hemisphere sign from the reference tag, [`clean_string`] for
/// ASCII padding, and the GPS sanity heuristics established on real
/// drone files:
///
/// * coordinates outside ±90°/±180° are dropped (corrupt data),
/// * exactly (0, 0) is the "no fix" placeholder some cameras write,
///   never a real location,
/// * a `GPSAltitudeRef` of 1 signs the altitude below sea level.
///
/// # Purity
///
/// Pure: no bytes are parsed here (kamadak did that), only composed
/// field values are interpreted. Total (never fails — absent tags stay
/// `None`, badly typed values are skipped).
fn from_exif(exif: &exif::Exif) -> RawExifTags {
    let (latitude, longitude) = exif_gps_pair(exif);
    RawExifTags {
        make: exif_ascii(exif, Tag::Make),
        camera_model_name: exif_ascii(exif, Tag::Model),
        date_time_original_raw: exif_ascii(exif, Tag::DateTimeOriginal),
        exposure_time_s: exif_rational(exif, Tag::ExposureTime),
        f_number: exif_rational(exif, Tag::FNumber).map(|value| value as f32),
        iso: exif_uint(exif, Tag::PhotographicSensitivity),
        focal_length_mm: exif_rational(exif, Tag::FocalLength).map(|value| value as f32),
        focal_length_35mm: exif_u16(exif, Tag::FocalLengthIn35mmFilm),
        flash: exif_u16(exif, Tag::Flash),
        white_balance: exif_u16(exif, Tag::WhiteBalance),
        metering_mode: exif_u16(exif, Tag::MeteringMode),
        exposure_mode: exif_u16(exif, Tag::ExposureMode),
        digital_zoom_ratio: exif_rational(exif, Tag::DigitalZoomRatio).map(|value| value as f32),
        color_space: exif_u16(exif, Tag::ColorSpace),
        orientation: exif_u16(exif, Tag::Orientation),
        gps_latitude: latitude,
        gps_longitude: longitude,
        // 0 = above sea level, 1 = below (only the exact reference byte 1
        // negates).
        gps_altitude_m: exif_rational(exif, Tag::GPSAltitude).map(|altitude| {
            let below = exif_uint(exif, Tag::GPSAltitudeRef) == Some(1);
            altitude_signed(altitude, Some(u8::from(below)))
        }),
        gps_img_direction: exif_rational(exif, Tag::GPSImgDirection)
            .filter(|degrees| (0.0..360.0).contains(degrees)),
    }
}

/// Numerator/denominator → decimal, `None` for a zero denominator or
/// non-finite result.
///
/// # Purity
///
/// Pure, total.
fn rational_to_f64(numerator: u32, denominator: u32) -> Option<f64> {
    if denominator == 0 {
        return None;
    }
    let value = f64::from(numerator) / f64::from(denominator);
    value.is_finite().then_some(value)
}

/// Folds an EXIF ASCII value into one usable string ([`clean_string`]
/// of the design sketch).
///
/// kamadak delivers ASCII as a list of NUL-separated elements, so a
/// padded `"DJI\0\0\0"` arrives as `["DJI", "", ""]`: the first
/// non-empty element after trimming wins, `None` when the field is
/// blank. Takes raw bytes (not `String`) because that is what kamadak
/// yields.
///
/// # Purity
///
/// Pure, total.
fn clean_string(values: &[Vec<u8>]) -> Option<String> {
    values.iter().find_map(|bytes| {
        let text = String::from_utf8_lossy(bytes).trim().to_string();
        (!text.is_empty()).then_some(text)
    })
}

/// Applies a hemisphere reference to a decimal degree value
/// ([`apply_hemisphere`] of the design sketch).
///
/// `reference` is the raw `GPSLatitudeRef`/`GPSLongitudeRef` string
/// (`"N"`/`"S"`/`"E"`/`"W"`). South/west negate the magnitude; every
/// other value — north, east, or garbage — stays positive, so a sign is
/// never flipped on an unknown reference. `None` cannot be interpreted
/// → `None` (the caller never reaches this case: the reference tag is
/// required before a coordinate is accepted).
///
/// # Purity
///
/// Pure, total for `Some`, `None`-valued for `None`.
fn apply_hemisphere(value: f64, reference: Option<&str>) -> Option<f64> {
    let reference = reference?;
    let is_south_or_west = reference
        .chars()
        .next()
        .is_some_and(|character| matches!(character, 'S' | 's' | 'W' | 'w'));
    let signed = if is_south_or_west {
        -value.abs()
    } else {
        value.abs()
    };
    signed.is_finite().then_some(signed)
}

/// Applies the `GPSAltitudeRef` sign ([`altitude_signed`] of the design
/// sketch): reference byte `1` means below sea level, anything else
/// above.
///
/// # Purity
///
/// Pure, total.
fn altitude_signed(value: f64, reference: Option<u8>) -> f64 {
    match reference {
        Some(1) => -value,
        _ => value,
    }
}

/// Unsigned integer at the first position of a field, accepting
/// BYTE/SHORT/LONG uniformly (`Value::get_uint`), which covers the
/// cameras that write `Orientation`/`ISO` as LONG.
///
/// # Purity
///
/// Pure.
fn exif_uint(exif: &exif::Exif, tag: Tag) -> Option<u32> {
    exif.get_field(tag, In::PRIMARY)?.value.get_uint(0)
}

/// [`exif_uint`] narrowed to a `u16` (LONGs beyond the range are
/// dropped, not truncated).
///
/// # Purity
///
/// Pure.
fn exif_u16(exif: &exif::Exif, tag: Tag) -> Option<u16> {
    u16::try_from(exif_uint(exif, tag)?).ok()
}

/// First RATIONAL of a field as a decimal value, `None` for any other
/// value type.
///
/// # Purity
///
/// Pure.
fn exif_rational(exif: &exif::Exif, tag: Tag) -> Option<f64> {
    match &exif.get_field(tag, In::PRIMARY)?.value {
        Value::Rational(ratios) if !ratios.is_empty() => {
            rational_to_f64(ratios[0].num, ratios[0].denom)
        }
        _ => None,
    }
}

/// First usable ASCII string of a field.
///
/// # Purity
///
/// Pure.
fn exif_ascii(exif: &exif::Exif, tag: Tag) -> Option<String> {
    match &exif.get_field(tag, In::PRIMARY)?.value {
        Value::Ascii(values) => clean_string(values),
        _ => None,
    }
}

/// The GPS decimal pair of an EXIF block, with the sanity heuristics
/// established on real drone files: coordinate components outside the
/// legal ranges are dropped, and exactly (0, 0) is rejected as the "no
/// fix" placeholder some cameras write.
///
/// # Purity
///
/// Pure, total.
fn exif_gps_pair(exif: &exif::Exif) -> (Option<f64>, Option<f64>) {
    let latitude = exif_gps_decimal(exif, Tag::GPSLatitudeRef, Tag::GPSLatitude)
        .filter(|value| value.abs() <= 90.0);
    let longitude = exif_gps_decimal(exif, Tag::GPSLongitudeRef, Tag::GPSLongitude)
        .filter(|value| value.abs() <= 180.0);
    if latitude == Some(0.0) && longitude == Some(0.0) {
        (None, None)
    } else {
        (latitude, longitude)
    }
}

/// One GPS coordinate as a signed decimal degree value: the DMS triple
/// of the value tag combined with the hemisphere reference of the
/// reference tag (both required — the reference is the only source of
/// the coordinate's sign, so a coordinate is never accepted without
/// it).
///
/// # Purity
///
/// Pure.
fn exif_gps_decimal(exif: &exif::Exif, reference_tag: Tag, value_tag: Tag) -> Option<f64> {
    let Value::Rational(parts) = &exif.get_field(value_tag, In::PRIMARY)?.value else {
        return None; // GPS coordinates are mandatory DMS triples
    };
    if parts.len() != 3 {
        return None;
    }
    let degrees = rational_to_f64(parts[0].num, parts[0].denom)?;
    let minutes = rational_to_f64(parts[1].num, parts[1].denom)?;
    let seconds = rational_to_f64(parts[2].num, parts[2].denom)?;
    let reference = exif_ascii(exif, reference_tag)?;
    let magnitude = dms_magnitude(degrees, minutes, seconds);
    apply_hemisphere(magnitude, Some(&reference))
}

/// Sums a degrees/minutes/seconds triple into an unsigned decimal-degree
/// magnitude; the hemisphere sign is applied by [`apply_hemisphere`], the
/// single signing point for GPS coordinates.
///
/// # Purity
///
/// Pure, total (absorbs negative components from corrupt writers).
fn dms_magnitude(degrees: f64, minutes: f64, seconds: f64) -> f64 {
    degrees.abs() + minutes.abs() / 60.0 + seconds.abs() / 3_600.0
}

/// Parses a DJI numeric attribute leniently.
///
/// `None` for an empty, non-numeric or non-finite value (`"n/a"`, text, a
/// truncated write, `nan`/`inf`, which `str::parse` would otherwise accept). The field is left unset instead of failing the extraction.
fn parse_dji_f64(value: &str) -> Option<f64> {
    value.trim().parse().ok().filter(|v: &f64| v.is_finite())
}

fn parse_dji_f32(value: &str) -> Option<f32> {
    value.trim().parse().ok().filter(|v: &f32| v.is_finite())
}

/// Merges one parsed `drone-dji:Name="value"` attribute into `tags`.
///
/// Non-numeric values leave the field unchanged; a valid value already read
/// from the same tag is kept when a later repeat fails to parse. Unknown
/// attributes (e.g. new firmware tags) leave `tags` untouched, so newer
/// packets keep parsing.
fn apply_dji_tag(tags: RawXmpTags, (name, value): (&str, &str)) -> RawXmpTags {
    match name {
        "AbsoluteAltitude" => RawXmpTags {
            absolute_altitude_m: parse_dji_f64(value).or(tags.absolute_altitude_m),
            ..tags
        },
        "RelativeAltitude" => RawXmpTags {
            relative_altitude_m: parse_dji_f64(value).or(tags.relative_altitude_m),
            ..tags
        },
        "GimbalRollDegree" => RawXmpTags {
            gimbal_roll_degree: parse_dji_f32(value).or(tags.gimbal_roll_degree),
            ..tags
        },
        "GimbalYawDegree" => RawXmpTags {
            gimbal_yaw_degree: parse_dji_f32(value).or(tags.gimbal_yaw_degree),
            ..tags
        },
        "GimbalPitchDegree" => RawXmpTags {
            gimbal_pitch_degree: parse_dji_f32(value).or(tags.gimbal_pitch_degree),
            ..tags
        },
        "FlightRollDegree" => RawXmpTags {
            flight_roll_degree: parse_dji_f32(value).or(tags.flight_roll_degree),
            ..tags
        },
        "FlightYawDegree" => RawXmpTags {
            flight_yaw_degree: parse_dji_f32(value).or(tags.flight_yaw_degree),
            ..tags
        },
        "FlightPitchDegree" => RawXmpTags {
            flight_pitch_degree: parse_dji_f32(value).or(tags.flight_pitch_degree),
            ..tags
        },
        "FlightXSpeed" => RawXmpTags {
            flight_x_speed: parse_dji_f32(value).or(tags.flight_x_speed),
            ..tags
        },
        "FlightYSpeed" => RawXmpTags {
            flight_y_speed: parse_dji_f32(value).or(tags.flight_y_speed),
            ..tags
        },
        "FlightZSpeed" => RawXmpTags {
            flight_z_speed: parse_dji_f32(value).or(tags.flight_z_speed),
            ..tags
        },
        _ => tags,
    }
}

/// Prefix for DJI XMP telemetry attributes and elements.
const DJI_XMP_PREFIX: &str = "drone-dji:";

fn trim_xml_ws(s: &str) -> &str {
    s.trim_start_matches([' ', '\t', '\n', '\r'])
}

/// Scans the next `drone-dji:` occurrence in `input`, returning any parsed
/// `(name, value)` pair together with the unread suffix, or `None` when no
/// prefix remains.
fn scan_dji_entry(input: &str) -> Option<(Option<(&str, &str)>, &str)> {
    let found = input.find(DJI_XMP_PREFIX)?;
    let after_prefix = &input[found + DJI_XMP_PREFIX.len()..];
    // Every byte matching `is_ascii_alphanumeric` is single-byte ASCII, so
    // `name_len` is always a valid UTF-8 char boundary.
    let name_len = after_prefix
        .bytes()
        .take_while(u8::is_ascii_alphanumeric)
        .count();
    let (name, after_name) = after_prefix.split_at(name_len);
    if name.is_empty() {
        return Some((None, after_prefix));
    }
    let after_ws = trim_xml_ws(after_name);
    if let Some(rhs) = after_ws.strip_prefix('=') {
        // Attribute form: name = "value" | 'value'.
        let rhs = trim_xml_ws(rhs);
        let Some((quote, after_quote)) = rhs
            .strip_prefix('"')
            .map(|rest| ('"', rest))
            .or_else(|| rhs.strip_prefix('\'').map(|rest| ('\'', rest)))
        else {
            // Unquoted value: not an attribute, skip this occurrence.
            return Some((None, after_name));
        };
        // A truncated value ends at the packet end; keep going.
        let (value, rest) = after_quote.split_once(quote).unwrap_or((after_quote, ""));
        Some((Some((name, value)), rest))
    } else if let Some(after_gt) = after_ws.strip_prefix('>') {
        // Element form: <drone-dji:Name>value</drone-dji:Name>.
        let close = format!("</{DJI_XMP_PREFIX}{name}>");
        let value_end = after_gt
            .find(&close)
            .or_else(|| after_gt.find('<'))
            .unwrap_or(after_gt.len());
        let (value, rest) = after_gt.split_at(value_end);
        Some((Some((name, value)), rest))
    } else {
        // Stray text, namespace declarations, or an attribute this parser
        // does not understand: skip it.
        Some((None, after_name))
    }
}

/// Yields every `(name, value)` telemetry entry found inside an XMP packet.
fn dji_xmp_entries(packet: &str) -> impl Iterator<Item = (&str, &str)> {
    std::iter::successors(scan_dji_entry(packet), |&(_, rest)| scan_dji_entry(rest))
        .filter_map(|(entry, _)| entry)
}

/// Byte span of the XMP packet, or `None` when the file carries none.
///
/// Only the packet is scanned, so a JPEG comment (or any other stray bytes)
/// containing `drone-dji:` cannot be mistaken for DJI telemetry.
fn xmp_packet_span(text: &str) -> Option<(usize, usize)> {
    let start = text.find("<x:xmpmeta").or_else(|| text.find("<?xpacket"))?;
    let rest = &text[start..];
    let end = rest
        .find("</x:xmpmeta>")
        .map(|i| start + i + "</x:xmpmeta>".len())
        .or_else(|| rest.find("<?xpacket end").map(|i| start + i))
        .unwrap_or(text.len());
    Some((start, end.max(start)))
}

/// Reads a JPEG from its start through the SOS segment header, leaving the
/// entropy-coded scan data (the bulk of the file) unread.
///
/// SOF (dimensions), APP1 Exif and APP1 XMP all precede SOS, so this prefix
/// is all the extractor needs. A truncated or invalid structure is not an
/// error here: whatever was read is returned and [`jpeg_segments`] reports
/// the exact problem.
/// SOURCE ABOUT CURSOR : https://doc.rust-lang.org/std/io/trait.Read.html
fn read_jpeg_head<R: Read>(reader: &mut R) -> std::io::Result<Vec<u8>> {
    fn read_byte<R: Read>(reader: &mut R, out: &mut Vec<u8>) -> std::io::Result<Option<u8>> {
        let mut byte = [0u8; 1];
        match reader.read_exact(&mut byte) {
            Ok(()) => {
                out.push(byte[0]);
                Ok(Some(byte[0]))
            }
            Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => Ok(None),
            Err(err) => Err(err),
        }
    }

    let mut out = Vec::new();
    reader.by_ref().take(2).read_to_end(&mut out)?;
    if out != [0xFF, 0xD8] {
        // Not a JPEG start; let the parsers report it from what we have.
        reader.by_ref().take(1 << 16).read_to_end(&mut out)?;
        return Ok(out);
    }
    loop {
        // Marker: 0xFF, optional 0xFF padding, then the code.
        match read_byte(reader, &mut out)? {
            Some(0xFF) => {}
            _ => return Ok(out),
        }
        let code = loop {
            match read_byte(reader, &mut out)? {
                Some(0xFF) => continue,
                Some(code) => break code,
                None => return Ok(out),
            }
        };
        if is_standalone_marker(code) {
            continue;
        }
        let mut len_bytes = Vec::with_capacity(2);
        reader.by_ref().take(2).read_to_end(&mut len_bytes)?;
        out.extend_from_slice(&len_bytes);
        let [hi, lo] = len_bytes[..] else {
            return Ok(out);
        };
        let Some(payload_len) = segment_payload_len([hi, lo]) else {
            return Ok(out);
        };
        let read = reader
            .by_ref()
            .take(payload_len as u64)
            .read_to_end(&mut out)?;
        if read < payload_len || code == 0xDA {
            return Ok(out);
        }
    }
}

/// XMP payload prefix inside a JPEG APP1 segment.
const XMP_APP1_HEADER: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";

/// The XMP packet bytes of an image, or `None` when it carries none.
///
/// JPEG: the APP1 segment starting with the standard XMP namespace header.
/// DNG: the IFD0 `XMP` tag (`0x02BC`). Only this slice is scanned for DJI
/// telemetry, so `drone-dji:` text elsewhere in the file (a JPEG comment,
/// EXIF strings, scan data) is never mistaken for it. A damaged structure
/// simply yields `None`: optional telemetry must not fail extraction.
fn xmp_packet(bytes: &[u8], format: ImageFormat) -> Option<&[u8]> {
    match format {
        ImageFormat::Jpeg => jpeg_segments(bytes)
            .map_while(Result::ok)
            .find_map(|(code, seg)| {
                (code == 0xE1)
                    .then(|| seg.strip_prefix(XMP_APP1_HEADER))
                    .flatten()
            }),
        ImageFormat::Dng => {
            let (endian, ifd0_off) = tiff_header(bytes)?;
            let ifd0 = parse_ifd(bytes, endian, ifd0_off).ok()?;
            // BYTE/UNDEFINED, one byte per count; a packet never fits inline.
            let entry = find_entry(&ifd0, 0x02BC)?;
            let (off, len) = (entry.val_u32 as usize, entry.count as usize);
            bytes.get(off..off.checked_add(len)?)
        }
    }
}

/// Parses the XMP DJI drone-telemetry packet of an image into [`RawXmpTags`].
///
/// # Purity
///
/// Pure.
///
/// # Arguments
///
/// * `bytes` — full contents of the source image file.
///
/// # Returns
///
/// [`RawXmpTags`] with every tag that was present. All-`None` fields (never
/// an error) for non-DJI images with no XMP DJI packet, and for the tags a
/// malformed packet left unread.
///
/// Both serializations are accepted inside the packet:
///
/// * attribute form — `drone-dji:Name="value"` or `'value'`
/// * element form — `<drone-dji:Name>value</drone-dji:Name>`
///
/// An occurrence that is neither (stray text, `xmlns:drone-dji=...`, a
/// value without quotes, a truncated attribute) is skipped, and a
/// non-numeric value leaves its field unset. A quirk in optional telemetry
/// never discards it, so it must never fail this call.
fn parse_xmp_dji(bytes: &[u8]) -> RawXmpTags {
    // XMP packets are UTF-8 text embedded in the file; view the bytes
    // lossily so arbitrary binary cannot break the scan.
    let text = String::from_utf8_lossy(bytes);
    xmp_packet_span(&text)
        .map(|(start, end)| {
            dji_xmp_entries(&text[start..end]).fold(RawXmpTags::default(), apply_dji_tag)
        })
        .unwrap_or_default()
}

/// Reads pixel dimensions from a JPEG SOF0 segment or DNG IFD0.
///
/// # Purity
///
/// Pure.
///
/// # Arguments
///
/// * `bytes` — full contents of the source image file.
/// * `format` — image format, as returned by [`detect_format`].
///
/// # Returns
///
/// `Ok(PixelDimensions)` with the image's width and height in pixels.
///
/// # Errors
///
/// [`MetadataError::MalformedExif`] if the relevant header cannot be located
/// or parsed for the given `format`.
fn read_dimensions(bytes: &[u8], format: ImageFormat) -> Result<PixelDimensions, MetadataError> {
    match format {
        ImageFormat::Jpeg => jpeg_dimensions(bytes),
        ImageFormat::Dng => tiff_dimensions(bytes),
    }
}

/// Parses an EXIF `DateTimeOriginal` string into a [`NaiveDateTime`].
///
/// # Purity
///
/// Pure.
///
/// # Arguments
///
/// * `raw` — EXIF date/time string, format `"YYYY:MM:DD HH:MM:SS"`.
///
/// # Returns
///
/// `Some(NaiveDateTime)` if `raw` matches the expected EXIF format,
/// otherwise `None` (not an error — malformed or missing timestamps are
/// tolerated).
fn parse_exif_datetime(raw: &str) -> Option<NaiveDateTime> {
    let s = raw.trim().trim_matches('\0').trim();
    if s.is_empty() {
        return None;
    }
    // Canonical EXIF form. Anything else (empty, truncated, wrong
    // separators) is tolerated as "no timestamp", not an error.
    NaiveDateTime::parse_from_str(s, "%Y:%m:%d %H:%M:%S").ok()
}

/// Merges parsed EXIF tags, XMP DJI tags, and pixel dimensions into a single
/// [`ImageMetadata`].
///
/// # Purity
///
/// Pure, total (never fails — inputs are already-parsed values).
///
/// # Arguments
///
/// * `exif` — EXIF tags from `read_exif` + `from_exif`.
/// * `xmp` — XMP DJI tags from `parse_xmp_dji`.
/// * `dimensions` — pixel dimensions from `read_dimensions`.
/// * `format` — image format from [`detect_format`].
///
/// # Returns
///
/// A fully assembled [`ImageMetadata`] combining all inputs.
fn merge_tags(
    exif: RawExifTags,
    xmp: RawXmpTags,
    dimensions: PixelDimensions,
    format: ImageFormat,
) -> ImageMetadata {
    ImageMetadata {
        gps_latitude: exif.gps_latitude,
        gps_longitude: exif.gps_longitude,
        gps_altitude_m: exif.gps_altitude_m,
        heading_deg: exif.gps_img_direction,
        absolute_altitude_m: xmp.absolute_altitude_m,
        date_time_original: exif
            .date_time_original_raw
            .as_deref()
            .and_then(parse_exif_datetime),
        width: Some(dimensions.width),
        height: Some(dimensions.height),
        format: Some(format),
        make: exif.make,
        camera_model_name: exif.camera_model_name,
        exposure_time_s: exif.exposure_time_s,
        f_number: exif.f_number,
        iso: exif.iso,
        focal_length_mm: exif.focal_length_mm,
        focal_length_35mm: exif.focal_length_35mm,
        flash: exif.flash,
        white_balance: exif.white_balance,
        metering_mode: exif.metering_mode,
        exposure_mode: exif.exposure_mode,
        digital_zoom_ratio: exif.digital_zoom_ratio,
        color_space: exif.color_space,
        orientation: exif.orientation,
        relative_altitude_m: xmp.relative_altitude_m,
        gimbal_roll_degree: xmp.gimbal_roll_degree,
        gimbal_yaw_degree: xmp.gimbal_yaw_degree,
        gimbal_pitch_degree: xmp.gimbal_pitch_degree,
        flight_roll_degree: xmp.flight_roll_degree,
        flight_yaw_degree: xmp.flight_yaw_degree,
        flight_pitch_degree: xmp.flight_pitch_degree,
        flight_x_speed: xmp.flight_x_speed,
        flight_y_speed: xmp.flight_y_speed,
        flight_z_speed: xmp.flight_z_speed,
    }
}

/// Required [`ImageMetadata`] fields for the "incomplete metadata" import
/// flag.
///
/// Required fields cover GPS
/// coordinates, acquisition date, altitude, and resolution. XMP DJI flight
/// telemetry is deliberately excluded — a non-DJI drone never carries it,
/// so requiring it would flag every such image.
pub const REQUIRED_METADATA_FIELDS: &[&str] = &[
    "gps_latitude",
    "gps_longitude",
    "gps_altitude_m",
    "date_time_original",
    "width",
    "height",
];

/// One `(name, present)` row per [`ImageMetadata`] field.
///
/// The single source of truth for field names: [`describe_completeness`] and
/// [`missing_required_fields`] both derive from it, so adding a field to
/// [`ImageMetadata`] means editing this table only.
fn field_presence(metadata: &ImageMetadata) -> [(&'static str, bool); 33] {
    [
        ("gps_latitude", metadata.gps_latitude.is_some()),
        ("gps_longitude", metadata.gps_longitude.is_some()),
        ("gps_altitude_m", metadata.gps_altitude_m.is_some()),
        ("heading_deg", metadata.heading_deg.is_some()),
        (
            "absolute_altitude_m",
            metadata.absolute_altitude_m.is_some(),
        ),
        ("date_time_original", metadata.date_time_original.is_some()),
        ("width", metadata.width.is_some()),
        ("height", metadata.height.is_some()),
        ("format", metadata.format.is_some()),
        ("make", metadata.make.is_some()),
        ("camera_model_name", metadata.camera_model_name.is_some()),
        ("exposure_time_s", metadata.exposure_time_s.is_some()),
        ("f_number", metadata.f_number.is_some()),
        ("iso", metadata.iso.is_some()),
        ("focal_length_mm", metadata.focal_length_mm.is_some()),
        ("focal_length_35mm", metadata.focal_length_35mm.is_some()),
        ("flash", metadata.flash.is_some()),
        ("white_balance", metadata.white_balance.is_some()),
        ("metering_mode", metadata.metering_mode.is_some()),
        ("exposure_mode", metadata.exposure_mode.is_some()),
        ("digital_zoom_ratio", metadata.digital_zoom_ratio.is_some()),
        ("color_space", metadata.color_space.is_some()),
        ("orientation", metadata.orientation.is_some()),
        (
            "relative_altitude_m",
            metadata.relative_altitude_m.is_some(),
        ),
        ("gimbal_roll_degree", metadata.gimbal_roll_degree.is_some()),
        ("gimbal_yaw_degree", metadata.gimbal_yaw_degree.is_some()),
        (
            "gimbal_pitch_degree",
            metadata.gimbal_pitch_degree.is_some(),
        ),
        ("flight_roll_degree", metadata.flight_roll_degree.is_some()),
        ("flight_yaw_degree", metadata.flight_yaw_degree.is_some()),
        (
            "flight_pitch_degree",
            metadata.flight_pitch_degree.is_some(),
        ),
        ("flight_x_speed", metadata.flight_x_speed.is_some()),
        ("flight_y_speed", metadata.flight_y_speed.is_some()),
        ("flight_z_speed", metadata.flight_z_speed.is_some()),
    ]
}

/// Reports which [`ImageMetadata`] fields are present versus missing.
///
/// # Integration
///
/// - **Direction**: Module 1.3 → Module 1.5 (Image Quality Checking)
///
/// # Purity
///
/// Pure, total (never fails).
///
/// # Arguments
///
/// * `metadata` — previously extracted image metadata.
///
/// # Returns
///
/// A [`MetadataCompleteness`] listing present and missing field names, used
/// by Image Quality Checking to flag images with missing metadata.
pub fn describe_completeness(metadata: &ImageMetadata) -> MetadataCompleteness {
    let fields = field_presence(metadata);

    let present = fields
        .iter()
        .filter(|(_, is_present)| *is_present)
        .map(|(name, _)| name.to_string())
        .collect();

    let missing = fields
        .iter()
        .filter(|(_, is_present)| !is_present)
        .map(|(name, _)| name.to_string())
        .collect();

    MetadataCompleteness { present, missing }
}

/// Lists the [`REQUIRED_METADATA_FIELDS`] absent from already-extracted
/// metadata.
///
/// Pure, total. Empty means the image counts as fully described for import
/// purposes; non-empty feeds [`IncompleteMetadataFlag`](crate::models::image::IncompleteMetadataFlag)
/// via `image_importer::flag_incomplete_metadata`.
pub fn missing_required_fields(metadata: &ImageMetadata) -> Vec<String> {
    field_presence(metadata)
        .into_iter()
        .filter(|(name, is_present)| REQUIRED_METADATA_FIELDS.contains(name) && !is_present)
        .map(|(name, _)| name.to_string())
        .collect()
}

/// Projects [`ImageMetadata`] into the minimal shape Module 2 needs for
/// plugin pre-flight validation.
///
/// # Integration
///
/// - **Direction**: Module 1.3 → Module 2
/// - **Consumer**: [`crate::plugin_manager::payload::preflight_check`]
///
/// # Purity
///
/// Pure, total (never fails).
///
/// # Arguments
///
/// * `metadata` — previously extracted image metadata.
/// * `path` — filesystem path of the source image, echoed into the payload.
///
/// # Returns
///
/// A [`crate::plugin_manager::payload::ImageMetadata`] with `has_gps` set
/// when both latitude and longitude are present, and `format` rendered as
/// a lowercase string (`"jpeg"` / `"dng"`).
///
/// Missing values use the only total mapping the target shape allows:
/// absent width/height become `0`, absent format becomes `""`. That empty
/// format never matches `allowed_formats`, so a missing format fails
/// pre-flight fail-closed when a format list is required.
///
/// # Module Contract
///
/// This function represents the cross-module contract:
/// **Module 1.3 → Module 2 (pre-flight check)**.
pub(crate) fn to_plugin_metadata(
    metadata: &ImageMetadata,
    path: &Path,
) -> crate::plugin_manager::payload::ImageMetadata {
    crate::plugin_manager::payload::ImageMetadata {
        path: path.display().to_string(),
        has_gps: metadata.gps_latitude.is_some() && metadata.gps_longitude.is_some(),
        width: metadata.width.unwrap_or(0),
        height: metadata.height.unwrap_or(0),
        format: metadata
            .format
            .map_or_else(String::new, |f| f.as_str().to_string()),
    }
}

mod raw_tags;

#[cfg(test)]
mod tests;
