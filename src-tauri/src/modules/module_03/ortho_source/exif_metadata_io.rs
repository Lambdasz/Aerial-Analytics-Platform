//! Berkas ini berisi logika I/O pembacaan metadata EXIF citra udara menggunakan pustaka pure-Rust `kamadak-exif`.
//!
//! Daftar Fungsi:
//! - `read_exif_metadata`: Membaca metadata EXIF kamera (make, model, timestamp, GPS camera position) secara aman.
//! - `parse_exif_gps_coordinate`: Mengonversi representasi derajat/menit/detik (DMS) rasional EXIF ke nilai floating point desimal.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use exif::{Exif, In, Reader, Tag, Value};

use super::ortho_metadata_struct::ExifSummary;
use crate::modules::module_03::error::OrthoImportError;

/// Membaca metadata EXIF dari berkas citra JPEG atau TIFF.
/// Mengembalikan `None` secara aman jika file tidak memuat data EXIF tanpa menggagalkan impor.
pub fn read_exif_metadata(image_path: &Path) -> Result<Option<ExifSummary>, OrthoImportError> {
    let file = match File::open(image_path) {
        Ok(f) => f,
        Err(_) => return Ok(None),
    };

    // Alasan teknis `let mut buf_reader`: `exif::Reader::read_from_container` membutuhkan `&mut (Read + Seek)`.
    let mut buf_reader = BufReader::new(file);
    let exif: Exif = match Reader::new().read_from_container(&mut buf_reader) {
        Ok(exif) => exif,
        Err(_) => return Ok(None),
    };

    let read_tag_text = |tag: Tag| -> Option<String> {
        exif.get_field(tag, In::PRIMARY)
            .map(|field| field.display_value().to_string().trim().replace('"', ""))
    };

    let make = read_tag_text(Tag::Make);
    let model = read_tag_text(Tag::Model);
    let captured_at = read_tag_text(Tag::DateTimeOriginal).or_else(|| read_tag_text(Tag::DateTime));

    // Ekstraksi GPS (titik tunggal kamera drone)
    let lat = exif
        .get_field(Tag::GPSLatitude, In::PRIMARY)
        .zip(exif.get_field(Tag::GPSLatitudeRef, In::PRIMARY))
        .and_then(|(field, ref_field)| {
            let deg = parse_dms_to_degrees(&field.value)?;
            Some(if ref_field.display_value().to_string().contains('S') {
                -deg
            } else {
                deg
            })
        });

    let lon = exif
        .get_field(Tag::GPSLongitude, In::PRIMARY)
        .zip(exif.get_field(Tag::GPSLongitudeRef, In::PRIMARY))
        .and_then(|(field, ref_field)| {
            let deg = parse_dms_to_degrees(&field.value)?;
            Some(if ref_field.display_value().to_string().contains('W') {
                -deg
            } else {
                deg
            })
        });

    let alt = exif
        .get_field(Tag::GPSAltitude, In::PRIMARY)
        .and_then(|field| match field.value {
            Value::Rational(ref rationals) => rationals
                .first()
                .filter(|r| r.denom != 0)
                .map(|r| r.num as f64 / r.denom as f64),
            _ => None,
        });

    if make.is_none() && model.is_none() && captured_at.is_none() && lat.is_none() && lon.is_none()
    {
        return Ok(None);
    }

    Ok(Some(ExifSummary {
        camera_make: make,
        camera_model: model,
        captured_at,
        gps_latitude: lat,
        gps_longitude: lon,
        gps_altitude_agl_m: alt,
    }))
}

/// Mengonversi nilai derajat-menit-detik (DMS) dari EXIF Rational ke derajat desimal.
fn parse_dms_to_degrees(value: &Value) -> Option<f64> {
    if let Value::Rational(ref rationals) = *value {
        if rationals.len() >= 3 {
            let d = rationals[0].num as f64 / rationals[0].denom.max(1) as f64;
            let m = rationals[1].num as f64 / rationals[1].denom.max(1) as f64;
            let s = rationals[2].num as f64 / rationals[2].denom.max(1) as f64;
            return Some(d + (m / 60.0) + (s / 3600.0));
        }
    }
    None
}

/// Memeriksa apakah EXIF memuat tag Orientation selain 1 (Normal).
/// Jika ada, mengembalikan pesan peringatan bahwa rotasi EXIF diabaikan demi menjaga kesesuaian georeferensi.
pub fn check_exif_orientation_warning(image_path: &Path) -> Option<String> {
    let file = File::open(image_path).ok()?;
    // Alasan teknis `let mut buf_reader`: `exif::Reader::read_from_container` membutuhkan `&mut (Read + Seek)`.
    let mut buf_reader = BufReader::new(file);
    let exif: Exif = Reader::new().read_from_container(&mut buf_reader).ok()?;

    if let Some(field) = exif.get_field(Tag::Orientation, In::PRIMARY) {
        if let Value::Short(ref v) = field.value {
            if let Some(&orient) = v.first() {
                if orient != 1 {
                    return Some(format!(
                        "EXIF Orientation is {} (not 1/Normal). EXIF rotation was ignored to preserve north-up georeferencing.",
                        orient
                    ));
                }
            }
        }
    }
    None
}
