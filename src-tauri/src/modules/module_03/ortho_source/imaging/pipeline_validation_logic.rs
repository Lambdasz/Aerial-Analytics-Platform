//! Validation logic for image files, dimensions, CRS bounds, and disk space preflight.
//!
//! Functions:
//! - `validate_magic_bytes`: Validates file format by inspecting actual file signature/magic bytes.
//! - `validate_image_dimensions`: Checks whether pixel dimensions (width/height) exceed reasonable limits.
//! - `validate_wgs84_bounds`: Validates bounding box coordinate limits (latitude -90..90, longitude -180..180).
//! - `check_disk_space_preflight`: Preflight check of available disk space for the import operation.
//! - `stream_copy_with_cancellation`: Copies raw image files via streaming with cancellation token support.

use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::ops::ControlFlow;
use std::path::Path;

use super::super::job_manager::CancellationToken;
use super::super::ortho_constants::MAX_IMAGE_DIMENSION_PX;
use crate::modules::module_03::error::{MapControllerError, OrthoImportError};

/// Validates file format by inspecting signature/magic bytes (not just the file extension).
/// Returns the normalized extension ("jpg" or "png").
pub fn validate_magic_bytes(path: &Path) -> Result<String, MapControllerError> {
    // Technical reason for `let mut file` & `let mut header`: `std::io::Read::read` requires `&mut self` & `&mut [u8]`.
    let mut file = File::open(path)?;
    let mut header = [0u8; 8];
    let bytes_read = file.read(&mut header)?;

    if bytes_read >= 3 && header[0..3] == [0xFF, 0xD8, 0xFF] {
        return Ok("jpg".to_string());
    }

    if bytes_read >= 8 && header[0..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
        return Ok("png".to_string());
    }

    // Detect if the user accidentally supplied a TIFF on the Option A path
    if bytes_read >= 4
        && (header[0..4] == [0x49, 0x49, 0x2A, 0x00] || header[0..4] == [0x4D, 0x4D, 0x00, 0x2A])
    {
        return Err(MapControllerError::InvalidGeometry(
            "File is a GeoTIFF/TIFF. Please use Option B to import TIFF files.".to_string(),
        ));
    }

    Err(MapControllerError::InvalidGeometry(
        "Invalid file format. Only authentic JPG and PNG files are allowed.".to_string(),
    ))
}

/// Extracts image dimensions from the file header instantaneously without decoding all pixels into RAM.
pub fn validate_image_dimensions(path: &Path) -> Result<(u32, u32), MapControllerError> {
    let (width, height) = image::image_dimensions(path).map_err(|e| {
        MapControllerError::InvalidGeometry(format!("Failed to read image dimension header: {}", e))
    })?;

    if width > MAX_IMAGE_DIMENSION_PX || height > MAX_IMAGE_DIMENSION_PX {
        return Err(MapControllerError::InvalidGeometry(format!(
            "Image dimensions {}x{} pixels exceed the 16,384-pixel per-side limit.",
            width, height
        )));
    }

    if width == 0 || height == 0 {
        return Err(MapControllerError::InvalidGeometry(
            "Invalid image dimensions (0 pixels).".to_string(),
        ));
    }

    Ok((width, height))
}

/// Validates a WGS84 bounding box: latitude [-90..90], longitude [-180..180],
/// and ensures west < east and south < north.
pub fn validate_wgs84_bounds(
    west: f64,
    south: f64,
    east: f64,
    north: f64,
) -> Result<[[f64; 2]; 2], MapControllerError> {
    if west.is_nan() || south.is_nan() || east.is_nan() || north.is_nan() {
        return Err(MapControllerError::InvalidGeometry(
            "Coordinate values must not be empty or NaN.".to_string(),
        ));
    }

    if !(-90.0..=90.0).contains(&south) || !(-90.0..=90.0).contains(&north) {
        return Err(MapControllerError::InvalidGeometry(
            "Latitude values must be within -90 to 90 degrees.".to_string(),
        ));
    }

    if !(-180.0..=180.0).contains(&west) || !(-180.0..=180.0).contains(&east) {
        return Err(MapControllerError::InvalidGeometry(
            "Longitude values must be within -180 to 180 degrees.".to_string(),
        ));
    }

    if south >= north {
        return Err(MapControllerError::InvalidGeometry(
            "South latitude must be less than North latitude.".to_string(),
        ));
    }

    if west >= east {
        return Err(MapControllerError::InvalidGeometry(
            "West longitude must be less than East longitude.".to_string(),
        ));
    }

    // Leaflet bounds format: [[lat_min, lon_min], [lat_max, lon_max]]
    Ok([[south, west], [north, east]])
}

/// Checks available disk space on the target directory.
pub fn check_disk_space_preflight(
    target_dir: &Path,
    source_file_size: u64,
    save_original: bool,
) -> Result<(), OrthoImportError> {
    let display_est: u64 = 5 * 1024 * 1024; // 5 MB
    let safety_margin: u64 = 50 * 1024 * 1024; // 50 MB
    let original_space = if save_original { source_file_size } else { 0 };
    let required_bytes = display_est + original_space + safety_margin;

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = target_dir
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        // Technical reason for `let mut`: Windows FFI `GetDiskFreeSpaceExW` requires 3 `*mut u64` out-pointers.
        let mut free_bytes_available: u64 = 0;
        let mut total_number_of_bytes: u64 = 0;
        let mut total_number_of_free_bytes: u64 = 0;
        extern "system" {
            fn GetDiskFreeSpaceExW(
                lpDirectoryName: *const u16,
                lpFreeBytesAvailableToCaller: *mut u64,
                lpTotalNumberOfBytes: *mut u64,
                lpTotalNumberOfFreeBytes: *mut u64,
            ) -> i32;
        }
        let res = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free_bytes_available,
                &mut total_number_of_bytes,
                &mut total_number_of_free_bytes,
            )
        };
        if res != 0 && free_bytes_available < required_bytes {
            let req_mb = required_bytes as f64 / (1024.0 * 1024.0);
            let free_mb = free_bytes_available as f64 / (1024.0 * 1024.0);
            return Err(OrthoImportError::DiskPenuh(format!(
                "{:.1} MB (available: {:.1} MB)",
                req_mb, free_mb
            )));
        }
    }

    #[cfg(not(windows))]
    {
        if let Ok(free_bytes) = fs4::available_space(target_dir) {
            if free_bytes < required_bytes {
                let req_mb = required_bytes as f64 / (1024.0 * 1024.0);
                let free_mb = free_bytes as f64 / (1024.0 * 1024.0);
                return Err(OrthoImportError::DiskPenuh(format!(
                    "{:.1} MB (available: {:.1} MB)",
                    req_mb, free_mb
                )));
            }
        }
    }

    Ok(())
}

/// Copies one 64 KB chunk from `src` to `writer` with cancellation and progress reporting.
fn copy_next_stream_chunk<F: FnMut(f64)>(
    src: &mut File,
    writer: &mut BufWriter<File>,
    buffer: &mut [u8],
    bytes_copied: u64,
    total_bytes: u64,
    cancel_token: &CancellationToken,
    on_progress: &mut F,
) -> ControlFlow<Result<u64, OrthoImportError>, u64> {
    if cancel_token.is_cancelled() {
        return ControlFlow::Break(Err(OrthoImportError::Dibatalkan));
    }
    let bytes_read = match src.read(buffer) {
        Ok(0) => return ControlFlow::Break(Ok(bytes_copied)),
        Ok(n) => n,
        Err(e) => {
            return ControlFlow::Break(Err(OrthoImportError::InternalError(format!(
                "Failed to read streaming buffer: {}",
                e
            ))));
        }
    };
    if let Err(e) = writer.write_all(&buffer[..bytes_read]) {
        return ControlFlow::Break(Err(OrthoImportError::InternalError(format!(
            "Failed to write streaming buffer: {}",
            e
        ))));
    }
    let next_copied = bytes_copied + bytes_read as u64;
    if total_bytes > 0 {
        on_progress((next_copied as f64 / total_bytes as f64) * 100.0);
    }
    ControlFlow::Continue(next_copied)
}

/// Copies the original file via buffered streaming with cancellation token support and progress updates.
pub fn stream_copy_with_cancellation<F>(
    source_path: &Path,
    target_path: &Path,
    cancel_token: &CancellationToken,
    mut on_progress: F,
) -> Result<u64, OrthoImportError>
where
    F: FnMut(f64),
{
    // Technical reason for `let mut src`: `std::io::Read::read` requires `&mut self` to advance the file cursor.
    let mut src = File::open(source_path)
        .map_err(|e| OrthoImportError::FileKorup(format!("Failed to open source file: {}", e)))?;
    let total_bytes = src
        .metadata()
        .map(|m| m.len())
        .map_err(|e| OrthoImportError::FileKorup(format!("Failed to read file metadata: {}", e)))?;

    let dst = File::create(target_path).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to create destination file: {}", e))
    })?;
    // Technical reason for `let mut writer` & `buffer`: `std::io::Write` + reusing a 64 KB buffer for O(1) RAM.
    let mut writer = BufWriter::new(dst);
    let mut buffer = [0u8; 65536];

    let copy_res = std::iter::repeat(()).try_fold(0u64, |bytes_copied, ()| {
        copy_next_stream_chunk(
            &mut src,
            &mut writer,
            &mut buffer,
            bytes_copied,
            total_bytes,
            cancel_token,
            &mut on_progress,
        )
    });
    let bytes_copied = match copy_res {
        ControlFlow::Break(res) => res?,
        ControlFlow::Continue(total) => total,
    };

    writer.flush().map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to flush streaming buffer: {}", e))
    })?;
    Ok(bytes_copied)
}
