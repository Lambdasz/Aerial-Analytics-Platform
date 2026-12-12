//! Cached list thumbnails for stored aerial images (Module 1).
//!
//! The session image list must not decode full frames: `thumbnail_jpeg`
//! reuses a JPEG's own EXIF thumbnail when it is already small enough and
//! has no black letterbox bands (DJI pads a 16:9 preview to 4:3), and
//! re-encodes anything else (including a DNG's embedded preview) to a
//! `THUMB_LONG_EDGE` long edge. Results are cached under
//! `<library_root>/.thumbs`, keyed by the source path, mtime, and size.
//!
//! The import pipeline warms the cache for every copy it writes
//! (`warm_thumbnail`), so opening a session's list is a few-kilobyte read
//! instead of a decode pass.

use std::io::{Cursor, Write};
use std::path::Path;
use std::sync::Mutex;

use exif::{In, Tag};
use sha2::{Digest, Sha256};

use super::dng_preview::read_dng_preview;
use super::error::MetadataError;

/// The long edge a thumbnail is bounded to, in pixels.
pub(crate) const THUMB_LONG_EDGE: u32 = 160;

/// Bumped whenever the way a thumbnail is built changes, so cached entries
/// built the old way miss the cache. 2: letterboxed EXIF thumbnails skipped.
const THUMB_FORMAT_VERSION: u8 = 2;

// Serialize cache publication with eviction. Decoding stays outside the lock.
static CACHE_MUTATION: Mutex<()> = Mutex::new(());

/// Returns the cached thumbnail of the image at `path`, building it on a miss.
///
/// A JPEG's own EXIF thumbnail is reused when it is already small enough, and
/// everything else is decoded and re-encoded to a `THUMB_LONG_EDGE` long
/// edge, so a list render never decodes a full frame. The result is cached in
/// `cache_dir` as `<key>.jpg`, where the key hashes the absolute path, mtime,
/// and size — an unchanged file is a few-kilobyte read, while a replaced file
/// misses the cache.
///
/// # Purity
///
/// Impure — reads the source file and writes the cache.
///
/// # Errors
///
/// [`MetadataError::UnsupportedFormat`] for an extension this module does not
/// handle, [`MetadataError::PreviewUnavailable`] for a DNG that stores no
/// JPEG, and [`MetadataError::MagicMismatch`]/[`MetadataError::Io`] for a
/// file that cannot be read.
pub(crate) fn thumbnail_jpeg(path: &Path, cache_dir: &Path) -> Result<Vec<u8>, MetadataError> {
    let key = thumbnail_cache_key(path)?;
    let cache_file = cache_dir.join(format!("{key}.jpg"));
    if let Ok(bytes) = std::fs::read(&cache_file) {
        return Ok(bytes);
    }
    let bytes = build_thumbnail(path)?;
    publish_thumbnail(path, &key, cache_dir, &bytes);
    Ok(bytes)
}

/// Builds and caches the thumbnail for `path`, swallowing every error.
///
/// Import calls this for each copy it writes, so the first render of a
/// session list is a cache read instead of a decode pass. A failed warm-up is
/// not an import failure — the list builds the thumbnail lazily instead.
pub(crate) fn warm_thumbnail(path: &Path, cache_dir: &Path) {
    let _ = thumbnail_jpeg(path, cache_dir);
}

/// Cache key for one source file: SHA-256 over its absolute path, mtime, size
/// and `THUMB_FORMAT_VERSION`.
///
/// The file's content is never hashed: mtime and size already make a replaced
/// file miss the cache, and hashing megabytes would defeat its purpose.
pub(crate) fn thumbnail_cache_key(path: &Path) -> Result<String, MetadataError> {
    let metadata = std::fs::metadata(path)?;
    let modified_ns = metadata
        .modified()
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|age| age.as_nanos())
        .unwrap_or_default();
    let mut hasher = Sha256::new();
    hasher.update(path.to_string_lossy().as_bytes());
    hasher.update(modified_ns.to_le_bytes());
    hasher.update(metadata.len().to_le_bytes());
    hasher.update([THUMB_FORMAT_VERSION]);
    Ok(format!("{:x}", hasher.finalize()))
}

/// Stores `bytes` at `cache_file`, best-effort: a read-only library still serves thumbs.
///
/// Uses a unique named temp file per writer so concurrent writes (e.g. background
/// import warming racing an on-demand UI request) never overwrite each other's partial
/// file, and persists atomically into place.
fn publish_thumbnail(path: &Path, key: &str, dir: &Path, bytes: &[u8]) {
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(dir) {
        if tmp.write_all(bytes).is_ok() {
            if let Ok(_guard) = CACHE_MUTATION.lock() {
                // The image may have moved or been removed during decoding.
                if thumbnail_cache_key(path).is_ok_and(|current| current == key) {
                    let _ = tmp.persist(dir.join(format!("{key}.jpg")));
                }
            }
        }
    }
}

/// Removes the cached thumbnail with `key` from `cache_dir`, if present.
pub(crate) fn discard_by_key(key: &str, cache_dir: &Path) {
    if let Ok(_guard) = CACHE_MUTATION.lock() {
        let _ = std::fs::remove_file(cache_dir.join(format!("{key}.jpg")));
    }
}

/// Builds a thumbnail for `path` without reading or writing the cache.
///
/// For a file that is not in the library yet — the import dialog previews the
/// files a user picked before anything is copied. Caching those would leave a
/// `.thumbs` entry behind for every file that is never imported.
///
/// # Errors
///
/// The same as `thumbnail_jpeg`.
pub(crate) fn thumbnail_jpeg_uncached(path: &Path) -> Result<Vec<u8>, MetadataError> {
    build_thumbnail(path)
}

/// Builds the thumbnail bytes for one image without consulting the cache.
fn build_thumbnail(path: &Path) -> Result<Vec<u8>, MetadataError> {
    let extension = path
        .extension()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .trim_start_matches('.')
        .to_ascii_lowercase();
    match extension.as_str() {
        "dng" => shrink_to_thumbnail(&read_dng_preview(path)?),
        "jpg" | "jpeg" => jpeg_thumbnail(path),
        _ => Err(MetadataError::UnsupportedFormat {
            path: path.display().to_string(),
            extension,
        }),
    }
}

/// A JPEG's thumbnail: the EXIF one when it fits, otherwise the decoded frame.
///
/// An EXIF thumbnail with black bands is not used: DJI cameras store a 16:9
/// preview padded to 160×120, and drawn over a photo's footprint on the map
/// those bands show as black stripes.
fn jpeg_thumbnail(path: &Path) -> Result<Vec<u8>, MetadataError> {
    let bytes = std::fs::read(path)?;
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return Err(MetadataError::MagicMismatch {
            path: path.display().to_string(),
        });
    }
    let embedded = embedded_exif_thumbnail(&bytes).filter(|thumb| !is_letterboxed(thumb));
    if let Some(embedded) = embedded {
        if jpeg_dimensions(&embedded).is_some_and(|(w, h)| w.max(h) <= THUMB_LONG_EDGE) {
            // Already small: reuse byte-for-byte; no frame is ever decoded.
            return Ok(embedded);
        }
        return shrink_to_thumbnail(&embedded);
    }
    shrink_to_thumbnail(&bytes)
}

/// Whether a small JPEG has black bands on both its top and bottom edges, or
/// on both its left and right edges, around a picture that is not itself dark.
///
/// Decoding a 160 px thumbnail is cheap next to decoding the full frame it
/// saves. A thumbnail that cannot be decoded counts as not letterboxed, so the
/// caller keeps its earlier behaviour for it.
fn is_letterboxed(jpeg: &[u8]) -> bool {
    let Ok(decoded) = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg) else {
        return false;
    };
    has_letterbox_bands(&decoded.to_luma8())
}

/// Pure core of [`is_letterboxed`] on a greyscale picture.
fn has_letterbox_bands(luma: &image::GrayImage) -> bool {
    // Mean brightness at or below this counts as a black band (0–255).
    const DARK: f64 = 16.0;
    // The picture between the bands must be clearly brighter than this.
    const LIT: f64 = 40.0;
    let (width, height) = luma.dimensions();
    if width < 8 || height < 8 {
        return false;
    }
    let mean = |x0: u32, y0: u32, x1: u32, y1: u32| -> f64 {
        let mut sum = 0u64;
        for y in y0..y1 {
            for x in x0..x1 {
                sum += u64::from(luma.get_pixel(x, y).0[0]);
            }
        }
        sum as f64 / f64::from((x1 - x0) * (y1 - y0))
    };
    let band_h = (height / 16).max(1);
    let band_w = (width / 16).max(1);
    let centre = mean(width / 4, height / 4, width * 3 / 4, height * 3 / 4);
    let rows = mean(0, 0, width, band_h) <= DARK && mean(0, height - band_h, width, height) <= DARK;
    let columns =
        mean(0, 0, band_w, height) <= DARK && mean(width - band_w, 0, width, height) <= DARK;
    (rows || columns) && centre >= LIT
}

/// The JPEG stored in the EXIF thumbnail slot, when there is one.
fn embedded_exif_thumbnail(jpeg_bytes: &[u8]) -> Option<Vec<u8>> {
    let exif = exif::Reader::new()
        .continue_on_error(true)
        .read_from_container(&mut Cursor::new(jpeg_bytes))
        .ok()?;
    let offset = exif
        .get_field(Tag::JPEGInterchangeFormat, In::THUMBNAIL)?
        .value
        .get_uint(0)? as usize;
    let length = exif
        .get_field(Tag::JPEGInterchangeFormatLength, In::THUMBNAIL)?
        .value
        .get_uint(0)? as usize;
    let thumbnail = exif.buf().get(offset..offset.checked_add(length)?)?;
    thumbnail
        .starts_with(&[0xFF, 0xD8])
        .then(|| thumbnail.to_vec())
}

/// `(width, height)` of a JPEG from its first SOF marker, without decoding pixels.
fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut pos = 2usize;
    while pos + 4 <= bytes.len() {
        if bytes[pos] != 0xFF {
            return None;
        }
        let code = bytes[pos + 1];
        if code == 0xFF {
            // Fill byte; advance until the real marker code.
            pos += 1;
            continue;
        }
        if is_standalone_jpeg_marker(code) {
            pos += 2;
            continue;
        }
        let length = u16::from_be_bytes([bytes[pos + 2], bytes[pos + 3]]) as usize;
        if length < 2 || pos + 2 + length > bytes.len() {
            return None;
        }
        if is_sof_marker(code) {
            if length < 7 {
                return None;
            }
            let height = u16::from_be_bytes([bytes[pos + 5], bytes[pos + 6]]) as u32;
            let width = u16::from_be_bytes([bytes[pos + 7], bytes[pos + 8]]) as u32;
            return (width > 0 && height > 0).then_some((width, height));
        }
        if code == 0xDA {
            // Scan data starts; no SOF was found before it.
            return None;
        }
        pos += 2 + length;
    }
    None
}

/// Markers that carry no length field.
fn is_standalone_jpeg_marker(code: u8) -> bool {
    code == 0x01 || (0xD0..=0xD7).contains(&code)
}

/// SOF markers of any frame type (excluding the non-SOF entries in `C0..=CF`).
fn is_sof_marker(code: u8) -> bool {
    matches!(code, 0xC0..=0xCF) && !matches!(code, 0xC4 | 0xC8 | 0xCC)
}

/// Decodes `bytes` (a JPEG) and re-encodes it with a `THUMB_LONG_EDGE` long edge.
fn shrink_to_thumbnail(bytes: &[u8]) -> Result<Vec<u8>, MetadataError> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes));
    reader.set_format(image::ImageFormat::Jpeg);
    let decoded = reader
        .decode()
        .map_err(|err| MetadataError::Io(std::io::Error::other(err)))?;
    let resized = decoded.resize(
        THUMB_LONG_EDGE,
        THUMB_LONG_EDGE,
        image::imageops::FilterType::Triangle,
    );
    let mut out = Vec::new();
    resized
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Jpeg)
        .map_err(|err| MetadataError::Io(std::io::Error::other(err)))?;
    Ok(out)
}

#[cfg(test)]
mod tests;
