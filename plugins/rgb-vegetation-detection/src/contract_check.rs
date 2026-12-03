//! Input checks against this plugin's own contract. Pure.
//!
//! The same file is copied into every RGB plugin crate
//! (`rgb-vegetation-detection`, `vegetation_coverage_analytics`,
//! `vegetation_condition_analysis`) because each plugin builds and ships on
//! its own; keep the copies identical.
//!
//! - [`validate_parameters`] checks payload parameters against the
//!   `parameters` block of `plugin.yaml`, which is embedded at build time
//!   ([`MANIFEST_YAML`]) so the rules can never drift from the manifest.
//! - [`check_image_integrity`] rejects a JPEG whose data stops before the
//!   end-of-image marker. The image decoder silently pads such files with
//!   grey, which would otherwise be analysed as if it were real imagery.

use serde_json::Value;

/// This plugin's manifest, embedded at build time.
pub const MANIFEST_YAML: &str = include_str!("../plugin.yaml");

/// Validates `parameters` against the manifest's parameter definitions.
///
/// `parameters` must be an object (the payload schema requires it). Declared
/// `number` values must be numbers (or numeric strings) within `min`/`max`,
/// `select` values one of `options`, `boolean` values true/false. `null`
/// means "use the default"; undeclared keys and `string` parameters are left
/// to the plugin. All problems are reported together. Pure.
pub fn validate_parameters(manifest_yaml: &str, parameters: &Value) -> Result<(), String> {
    let Some(given) = parameters.as_object() else {
        return Err("payload 'parameters' must be an object".to_string());
    };
    let manifest: Value = serde_yaml::from_str(manifest_yaml)
        .map_err(|e| format!("embedded plugin.yaml is invalid: {e}"))?;
    let defs = manifest["parameters"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    let mut problems: Vec<String> = given
        .iter()
        .filter(|(_, value)| !value.is_null())
        .filter_map(|(name, value)| {
            let def = defs.iter().find(|d| d["name"].as_str() == Some(name))?;
            check_value(name, def, value).err()
        })
        .collect();
    if problems.is_empty() {
        return Ok(());
    }
    problems.sort();
    Err(format!("invalid parameters: {}", problems.join("; ")))
}

fn check_value(name: &str, def: &Value, value: &Value) -> Result<(), String> {
    match def["type"].as_str().unwrap_or("string") {
        "number" => {
            let number = match value {
                Value::Number(n) => n.as_f64(),
                Value::String(s) => s.trim().parse::<f64>().ok(),
                _ => None,
            }
            .filter(|n| n.is_finite())
            .ok_or_else(|| format!("'{name}' must be a number, got {value}"))?;
            if let Some(min) = def["min"].as_f64().filter(|min| number < *min) {
                return Err(format!("'{name}' must be at least {min}, got {number}"));
            }
            if let Some(max) = def["max"].as_f64().filter(|max| number > *max) {
                return Err(format!("'{name}' must be at most {max}, got {number}"));
            }
            Ok(())
        }
        "select" => {
            let options: Vec<&str> = def["options"]
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            match value.as_str() {
                Some(choice) if options.is_empty() || options.contains(&choice) => Ok(()),
                _ => Err(format!(
                    "'{name}' must be one of [{}], got {value}",
                    options.join(", ")
                )),
            }
        }
        "boolean" => match value {
            Value::Bool(_) => Ok(()),
            Value::String(s)
                if s.trim().eq_ignore_ascii_case("true")
                    || s.trim().eq_ignore_ascii_case("false") =>
            {
                Ok(())
            }
            _ => Err(format!("'{name}' must be true or false, got {value}")),
        },
        _ => Ok(()),
    }
}

/// Rejects a JPEG that ends before its end-of-image (EOI) marker.
///
/// Walks the marker segments from SOI, skipping segment payloads (so an EOI
/// inside an embedded EXIF thumbnail is never mistaken for the real one) and
/// entropy-coded scan data (`FF 00` stuffing and `RSTn` markers), until the
/// EOI marker. Non-JPEG data is accepted here and left to the decoder. Pure.
pub fn check_image_integrity(bytes: &[u8]) -> Result<(), String> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return Ok(());
    }
    let truncated = || {
        Err(
            "JPEG data ends before its end-of-image marker; the file is incomplete or damaged"
                .to_string(),
        )
    };
    let mut i = 2;
    loop {
        // Every segment starts with 0xFF (optionally repeated as fill bytes).
        if bytes.get(i) != Some(&0xFF) {
            return if i >= bytes.len() {
                truncated()
            } else {
                Err(format!(
                    "JPEG marker expected at byte {i}; the file is damaged"
                ))
            };
        }
        while bytes.get(i) == Some(&0xFF) {
            i += 1;
        }
        let Some(&marker) = bytes.get(i) else {
            return truncated();
        };
        i += 1;
        match marker {
            0xD9 => return Ok(()),
            0x01 | 0xD0..=0xD7 => continue,
            _ => {
                let (Some(&hi), Some(&lo)) = (bytes.get(i), bytes.get(i + 1)) else {
                    return truncated();
                };
                let length = usize::from(u16::from_be_bytes([hi, lo]));
                if length < 2 {
                    return Err(format!("JPEG segment at byte {i} has an invalid length"));
                }
                i += length;
                if i > bytes.len() {
                    return truncated();
                }
                if marker == 0xDA {
                    // Start of scan: skip entropy-coded data up to the next marker.
                    loop {
                        match (bytes.get(i), bytes.get(i + 1)) {
                            (Some(0xFF), Some(0x00 | 0xD0..=0xD7)) => i += 2,
                            (Some(0xFF), Some(_)) => break,
                            (Some(_), _) => i += 1,
                            (None, _) => return truncated(),
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod contract_check_tests {
    use super::*;
    use serde_json::json;

    const MANIFEST: &str = r#"
parameters:
  - name: threshold_value
    type: number
    default: 0.1
    min: 0.0
    max: 1.0
  - name: method
    type: select
    default: ExG
    options: [ExG, ExR, VARI]
  - name: refine
    type: boolean
    default: true
  - name: mask_path
    type: string
    default: ""
"#;

    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x * 7) as u8, (y * 3) as u8, 90])
        });
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
            .encode_image(&img)
            .unwrap();
        out
    }

    #[test]
    fn embedded_manifest_parses() {
        assert!(validate_parameters(MANIFEST_YAML, &json!({})).is_ok());
    }

    #[test]
    fn accepts_valid_and_numeric_strings() {
        let p = json!({"threshold_value": "0.5", "method": "VARI", "refine": "false",
                       "mask_path": "", "image_bounds": [1, 2, 3, 4], "x": null});
        assert!(validate_parameters(MANIFEST, &p).is_ok());
        assert!(validate_parameters(MANIFEST, &json!({"threshold_value": 1.0})).is_ok());
    }

    #[test]
    fn rejects_bad_values_together() {
        let p = json!({"threshold_value": "abc", "method": "nope", "refine": 2});
        let err = validate_parameters(MANIFEST, &p).unwrap_err();
        assert!(err.contains("'threshold_value' must be a number"), "{err}");
        assert!(err.contains("'method' must be one of"), "{err}");
        assert!(err.contains("'refine' must be true or false"), "{err}");
        let err = validate_parameters(MANIFEST, &json!({"threshold_value": 1000.5})).unwrap_err();
        assert!(err.contains("at most 1"), "{err}");
    }

    #[test]
    fn requires_a_parameters_object() {
        assert!(validate_parameters(MANIFEST, &Value::Null).is_err());
        assert!(validate_parameters(MANIFEST, &json!([1])).is_err());
    }

    #[test]
    fn complete_jpeg_passes_and_non_jpeg_is_left_to_the_decoder() {
        assert!(check_image_integrity(&jpeg(64, 48)).is_ok());
        assert!(check_image_integrity(b"\x89PNG\r\n\x1a\n....").is_ok());
        assert!(check_image_integrity(b"").is_ok());
    }

    #[test]
    fn truncated_jpeg_is_rejected_at_any_cut() {
        let full = jpeg(64, 48);
        for cut in [3, 20, full.len() / 3, full.len() / 2, full.len() - 1] {
            assert!(
                check_image_integrity(&full[..cut]).is_err(),
                "cut at {cut} of {} passed",
                full.len()
            );
        }
    }

    #[test]
    fn trailing_bytes_after_eoi_are_allowed() {
        let mut data = jpeg(16, 16);
        data.extend_from_slice(&[0u8; 32]);
        assert!(check_image_integrity(&data).is_ok());
    }

    #[test]
    fn eoi_inside_a_segment_payload_is_not_the_end() {
        // An APP1 segment whose payload contains FF D9 (like an EXIF thumbnail),
        // followed by nothing: still truncated.
        let data = [0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x06, 0xFF, 0xD9, 0x00, 0x00];
        assert!(check_image_integrity(&data).is_err());
    }
}
