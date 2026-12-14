//! Pure parsing logic for 6-line affine ESRI World Files (.jgw, .pgw, .wld, .tfw) and `.prj` definitions (zero I/O).
//!
//! Structs & Functions:
//! - `WorldFileParameters`: Struct representing the 6-line World File affine transformation matrix.
//! - `WorldFileResult`: Complete parsing result containing the WGS84 bounding box and detected EPSG code.
//! - `parse_world_file_content`: Parses the 6 float lines of a world file affine matrix.
//! - `parse_prj_crs`: Detects the EPSG CRS code from `.prj` WKT definition text.
//! - `compute_world_file_envelope`: Computes the WGS84 envelope from world file and `.prj` text content.

pub use super::world_file_struct::{WorldFileParameters, WorldFileResult};
use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::geometry::geospatial_projection_logic::compute_wgs84_envelope_from_corners;

/// Parses the 6-line text content of a world file.
fn parse_world_file_content(content: &str) -> Result<WorldFileParameters, OrthoImportError> {
    let lines: Vec<&str> = content
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();

    if lines.len() < 6 {
        return Err(OrthoImportError::FileKorup(format!(
            "Invalid world file: requires 6 numeric lines, found {}",
            lines.len()
        )));
    }

    let a = lines[0].parse::<f64>().map_err(|e| {
        OrthoImportError::FileKorup(format!("Failed to parse world file line 1 (A): {}", e))
    })?;
    let d = lines[1].parse::<f64>().map_err(|e| {
        OrthoImportError::FileKorup(format!("Failed to parse world file line 2 (D): {}", e))
    })?;
    let b = lines[2].parse::<f64>().map_err(|e| {
        OrthoImportError::FileKorup(format!("Failed to parse world file line 3 (B): {}", e))
    })?;
    let e = lines[3].parse::<f64>().map_err(|e| {
        OrthoImportError::FileKorup(format!("Failed to parse world file line 4 (E): {}", e))
    })?;
    let c = lines[4].parse::<f64>().map_err(|e| {
        OrthoImportError::FileKorup(format!("Failed to parse world file line 5 (C): {}", e))
    })?;
    let f = lines[5].parse::<f64>().map_err(|e| {
        OrthoImportError::FileKorup(format!("Failed to parse world file line 6 (F): {}", e))
    })?;

    Ok(WorldFileParameters { a, d, b, e, c, f })
}

/// Parses an EPSG code from `.prj` (WKT CRS) text.
fn parse_prj_crs(prj_content: &str) -> Result<u32, OrthoImportError> {
    let upper = prj_content.to_uppercase();

    // Detect UTM 50S (Balikpapan / IKN)
    if upper.contains("32750")
        || upper.contains("UTM ZONE 50S")
        || upper.contains("UTM ZONE 50, SOUTHERN")
        || upper.contains("WGS_1984_UTM_ZONE_50S")
        || upper.contains("WGS 84 / UTM ZONE 50S")
    {
        return Ok(32750);
    }

    // Detect UTM 50N
    if upper.contains("32650")
        || upper.contains("UTM ZONE 50N")
        || upper.contains("WGS_1984_UTM_ZONE_50N")
    {
        return Ok(32650);
    }

    // Detect Web Mercator (EPSG:3857)
    if upper.contains("3857")
        || upper.contains("PSEUDO-MERCATOR")
        || upper.contains("POPULAR VISUALISATION CRS")
        || upper.contains("WGS 84 / PSEUDO-MERCATOR")
    {
        return Ok(3857);
    }

    // Detect Geographic WGS84 (EPSG:4326)
    if upper.contains("4326")
        || upper.contains("GCS_WGS_1984")
        || upper.contains("WGS_1984") && !upper.contains("UTM")
    {
        return Ok(4326);
    }

    // Search for AUTHORITY["EPSG","<code>"] tag
    if let Some(pos) = upper.rfind(r#"AUTHORITY["EPSG","#) {
        let remainder = &upper[pos + 18..];
        if let Some(end_quote) = remainder.find('"') {
            if let Ok(code) = remainder[..end_quote].trim().parse::<u32>() {
                return Ok(code);
            }
        }
    }

    Err(OrthoImportError::CrsTidakDidukung(format!(
        "Coordinate reference system in .prj file is not automatically supported: {}",
        &prj_content[..prj_content.len().min(80)]
    )))
}

/// Purely computes the WGS84 bounding box from World File and `.prj` text content.
///
/// # Rules:
/// 1. Half-pixel shift: coordinates C and F are the center of the top-left pixel,
///    so the outer image edge is (C - A/2, F - E/2).
/// 2. Reject rotation/skew: if B != 0 or D != 0, return `RotasiTidakDidukung`.
/// 3. CRS detection: if there is no `.prj` and coordinates look like decimal degrees (within -180..180 and -90..90),
///    assume EPSG:4326. Otherwise reject with `CrsTidakDidukung`.
pub fn compute_world_file_envelope(
    world_content: &str,
    prj_content: Option<&str>,
    width_px: u32,
    height_px: u32,
) -> Result<WorldFileResult, OrthoImportError> {
    if width_px == 0 || height_px == 0 {
        return Err(OrthoImportError::MelebihiBatas {
            width: width_px,
            height: height_px,
            max_dimension: 16384,
            message: "Invalid image dimensions (0 pixels)".to_string(),
        });
    }

    let params = parse_world_file_content(world_content)?;

    // Check rotation and skew (tolerance 1e-5 to accommodate floating-point roundoff from WebODM/Pix4D)
    if params.b.abs() > 1e-5 || params.d.abs() > 1e-5 {
        let angle_approx = params.b.abs().max(params.d.abs());
        return Err(OrthoImportError::RotasiTidakDidukung(angle_approx));
    }

    // Half-pixel shift to the outermost image boundary
    let x_left = params.c - (params.a / 2.0);
    let y_top = params.f - (params.e / 2.0);

    let x_right = x_left + (width_px as f64 * params.a);
    let y_bottom = y_top + (height_px as f64 * params.e);

    let x_min = x_left.min(x_right);
    let x_max = x_left.max(x_right);
    let y_min = y_bottom.min(y_top);
    let y_max = y_bottom.max(y_top);

    // Determine CRS
    let detected_crs = match prj_content {
        Some(prj_text) if !prj_text.trim().is_empty() => parse_prj_crs(prj_text)?,
        _ => fallback_crs_detection(x_min, x_max, y_min, y_max)?,
    };

    let corners = vec![
        (x_min, y_max), // Top-left
        (x_max, y_max), // Top-right
        (x_max, y_min), // Bottom-right
        (x_min, y_min), // Bottom-left
    ];

    let wgs84_bounds = compute_wgs84_envelope_from_corners(&corners, detected_crs)?;

    Ok(WorldFileResult {
        bounds: wgs84_bounds,
        detected_crs,
    })
}

/// Attempts fallback CRS detection by inspecting coordinate bounds magnitude (detects EPSG:4326 if in -180..180 / -90..90).
fn fallback_crs_detection(
    x_min: f64,
    x_max: f64,
    y_min: f64,
    y_max: f64,
) -> Result<u32, OrthoImportError> {
    // If coordinates look like geographic decimal degrees
    if x_min >= -180.0 && x_max <= 180.0 && y_min >= -90.0 && y_max <= 90.0 {
        Ok(4326)
    } else {
        Err(OrthoImportError::CrsTidakDidukung(
            "World file uses projected coordinates without a companion .prj file. Please enter WGS84 coordinates manually."
                .to_string(),
        ))
    }
}
