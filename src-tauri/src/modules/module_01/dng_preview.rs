//! DNG Preview Image Reader (Module 1.3).
//!
//! Reads the JPEG a DNG already stores, so a browser can display a DNG
//! without any raw-decoding machinery. A browser cannot put a `.dng` in an
//! `<img>` tag; the JPEG embedded in the file is the same preview the file
//! manager shows.
//!
//! This module does **not** demosaic Bayer pixels and does not decode a
//! full-resolution image. It only locates a stored JPEG and hands back its
//! bytes. A DNG that carries only sensor data has no preview, and that is
//! reported as [`MetadataError::PreviewUnavailable`] rather than as a
//! failure to read the file.
//!
//! ## Purity Boundary
//!
//! This module separates a thin imperative I/O shell from a pure core:
//! - **Impure shell**: [`read_dng_preview`] and its private file-reading
//!   helper `read_file_capped` (filesystem metadata and reads).
//! - **Pure core**: `collect_candidates` and every TIFF/IFD traversal helper
//!   below it operate solely on in-memory values with no I/O or mutation, so
//!   the candidate search can be exercised with fixtures and no file on disk.
//!
//! ## Module Contracts
//!
//! | Function | Direction | Purpose |
//! |----------|-----------|---------|
//! | `read_dng_preview` | Module 1 → other modules | The stored JPEG preview of one DNG |

use std::path::Path;

use crate::modules::module_01::error::MetadataError;

use super::metadata_extractor::{
    blob_at, find_entry, parse_ifd, read_u32_val, require_dng_file, tiff_header, u32_at, IfdEntry,
    TiffEndian,
};

/// DNG `PreviewImageStart` — offset of the stored preview image.
const PREVIEW_IMAGE_START: u16 = 50981;

/// DNG `PreviewImageLength` — length of the stored preview image.
const PREVIEW_IMAGE_LENGTH: u16 = 50982;

/// TIFF `JPEGInterchangeFormat` — offset of an embedded JPEG.
const JPEG_INTERCHANGE_FORMAT: u16 = 513;

/// TIFF `JPEGInterchangeFormatLength` — length of an embedded JPEG.
const JPEG_INTERCHANGE_FORMAT_LENGTH: u16 = 514;

/// TIFF `SubIFDs` — IFDs holding reduced-resolution images.
const SUB_IFD_TAG: u16 = 0x014A;

/// The largest embedded JPEG this reader will return, in bytes.
const MAX_PREVIEW_BYTES: usize = 8 * 1024 * 1024;

/// The largest DNG this reader will load into memory, in bytes.
///
/// A DNG is read whole because its IFD offsets can point anywhere in the
/// file. The cap keeps a huge file from turning into a huge allocation.
const MAX_FILE_BYTES: u64 = 80 * 1024 * 1024;

/// The largest SubIFD offset table this reader will follow, in bytes.
const MAX_SUB_IFD_TABLE_BYTES: usize = 64 * 1024;

/// Reads the JPEG preview stored inside a DNG.
///
/// # Purity
///
/// Impure — opens and reads the file.
///
/// # Arguments
///
/// * `path` — filesystem path to a DNG aerial image.
///
/// # Returns
///
/// `Ok(Vec<u8>)` holding the bytes of the embedded JPEG. The bytes always
/// begin with the JPEG start-of-image marker `FF D8`.
///
/// The largest usable preview wins. Candidates are searched in this order:
/// the DNG `PreviewImageStart`/`PreviewImageLength` pair on IFD0, then
/// `JPEGInterchangeFormat` on IFD1, then the same pair on IFD0, then the
/// SubIFDs. Every candidate that is not a standalone JPEG — a raw strip or a
/// tiled payload — is ignored.
///
/// # Errors
///
/// [`MetadataError::UnsupportedFormat`] if the file is not a DNG,
/// [`MetadataError::MagicMismatch`] if a `.dng` does not start with TIFF
/// magic, [`MetadataError::Io`] if the file cannot be read or is larger
/// than 80 MiB, and [`MetadataError::PreviewUnavailable`] if the DNG holds
/// no embedded JPEG.
///
/// # Module Contract
///
/// **Module 1.3 → other modules (DNG preview)**.
pub(crate) fn read_dng_preview(path: &Path) -> Result<Vec<u8>, MetadataError> {
    require_dng_file(path)?;
    let bytes = read_file_capped(path)?;
    let candidates = collect_candidates(&bytes);
    candidates
        .into_iter()
        .max_by_key(|candidate| candidate.len())
        .map(|candidate| candidate.to_vec())
        .ok_or_else(|| MetadataError::PreviewUnavailable {
            path: path.display().to_string(),
        })
}

/// Reads the whole file, refusing anything over [`MAX_FILE_BYTES`].
///
/// # Purity
///
/// Impure — queries filesystem metadata and reads the file.
fn read_file_capped(path: &Path) -> Result<Vec<u8>, MetadataError> {
    let length = std::fs::metadata(path)?.len();
    if length > MAX_FILE_BYTES {
        return Err(MetadataError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "file is {} MiB, over the {} MiB preview limit",
                length / (1024 * 1024),
                MAX_FILE_BYTES / (1024 * 1024)
            ),
        )));
    }
    Ok(std::fs::read(path)?)
}

/// Collects every embedded-JPEG candidate in the container, in search order.
///
/// # Purity
///
/// Pure.
fn collect_candidates(tiff: &[u8]) -> Vec<&[u8]> {
    let Some((endian, ifd0_offset)) = tiff_header(tiff) else {
        return Vec::new();
    };
    let Ok(ifd0) = parse_ifd(tiff, endian, ifd0_offset) else {
        return Vec::new();
    };

    // 1. The DNG's own preview tags on IFD0.
    let ifd0_preview = preview_tag_blob(tiff, &ifd0, endian);

    // 2. The thumbnail IFD.
    let ifd1_preview = next_ifd(tiff, endian, ifd0_offset, ifd0.len())
        .and_then(|ifd1| parse_ifd(tiff, endian, ifd1).ok())
        .and_then(|entries| interchange_blob(tiff, &entries, endian));

    // 3. The same tags on IFD0.
    let ifd0_interchange = interchange_blob(tiff, &ifd0, endian);

    // 4. The reduced-resolution SubIFDs.
    let sub_ifd_previews = sub_ifd_offsets(tiff, &ifd0, endian)
        .into_iter()
        .filter_map(|sub| parse_ifd(tiff, endian, sub).ok())
        .filter_map(|entries| interchange_blob(tiff, &entries, endian));

    [ifd0_preview, ifd1_preview, ifd0_interchange]
        .into_iter()
        .flatten()
        .chain(sub_ifd_previews)
        .collect()
}

/// Returns the blob named by a `PreviewImageStart`/`PreviewImageLength` pair.
fn preview_tag_blob<'a>(
    tiff: &'a [u8],
    entries: &[IfdEntry],
    endian: TiffEndian,
) -> Option<&'a [u8]> {
    tagged_blob(
        tiff,
        entries,
        endian,
        PREVIEW_IMAGE_START,
        PREVIEW_IMAGE_LENGTH,
    )
}

/// Returns the blob named by a `JPEGInterchangeFormat`/`Length` pair.
fn interchange_blob<'a>(
    tiff: &'a [u8],
    entries: &[IfdEntry],
    endian: TiffEndian,
) -> Option<&'a [u8]> {
    tagged_blob(
        tiff,
        entries,
        endian,
        JPEG_INTERCHANGE_FORMAT,
        JPEG_INTERCHANGE_FORMAT_LENGTH,
    )
}

/// Reads the blob an offset/length tag pair points at.
///
/// Only a standalone JPEG is accepted. A strip or a tiled payload starts
/// with sensor data, not with the JPEG marker, and is dropped here.
fn tagged_blob<'a>(
    tiff: &'a [u8],
    entries: &[IfdEntry],
    endian: TiffEndian,
    offset_tag: u16,
    length_tag: u16,
) -> Option<&'a [u8]> {
    let offset = read_u32_val(tiff, entries, endian, offset_tag)? as usize;
    let length = read_u32_val(tiff, entries, endian, length_tag)? as usize;
    let blob = blob_at(tiff, offset, length, MAX_PREVIEW_BYTES)?;
    is_jpeg(blob).then_some(blob)
}

/// Whether `bytes` start with the JPEG start-of-image marker.
fn is_jpeg(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xD8])
}

/// The offset of the IFD that follows the one at `ifd_offset`.
///
/// # Purity
///
/// Pure.
fn next_ifd(
    tiff: &[u8],
    endian: TiffEndian,
    ifd_offset: usize,
    entry_count: usize,
) -> Option<usize> {
    let position = ifd_offset + 2 + entry_count * 12;
    let offset = u32_at(tiff, position, endian)? as usize;
    (offset != 0).then_some(offset)
}

/// The offsets of the SubIFDs listed by the `SubIFDs` tag of `entries`.
///
/// # Purity
///
/// Pure.
fn sub_ifd_offsets(tiff: &[u8], entries: &[IfdEntry], endian: TiffEndian) -> Vec<usize> {
    let Some(entry) = find_entry(entries, SUB_IFD_TAG) else {
        return Vec::new();
    };
    if entry.typ != 4 || entry.count == 0 {
        return Vec::new();
    }
    let count = entry.count as usize;
    let total = count * 4;
    let data: &[u8] = if total <= 4 {
        &entry.val_bytes[..total]
    } else {
        match blob_at(tiff, entry.val_u32 as usize, total, MAX_SUB_IFD_TABLE_BYTES) {
            Some(data) => data,
            None => return Vec::new(),
        }
    };
    (0..count)
        .filter_map(|index| u32_at(data, index * 4, endian))
        .map(|offset| offset as usize)
        .collect()
}

#[cfg(test)]
mod tests;
