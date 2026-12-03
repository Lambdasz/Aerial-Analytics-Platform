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
//! - [`check_image_integrity`] rejects a JPEG whose picture is incomplete:
//!   data that stops early, or data cut short and given a new end marker.
//!   The image decoder silently pads such files with grey, which would
//!   otherwise be analysed as if it were real imagery.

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

/// Rejects a JPEG whose picture is incomplete; see [`check_jpeg`]. Non-JPEG
/// data is accepted here and left to the decoder. Pure.
pub fn check_image_integrity(bytes: &[u8]) -> Result<(), String> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return Ok(());
    }
    check_jpeg(bytes)
}

/// Checks that a JPEG holds a complete picture. Pure.
///
/// Two layers:
///
/// 1. The marker segments must run from SOI to EOI. Segment payloads are
///    skipped by their declared length, so an EOI inside an embedded EXIF
///    thumbnail is never mistaken for the real one. Bytes after EOI are
///    ignored (cameras append preview images there).
/// 2. For sequential Huffman JPEGs (SOF0/SOF1, what drone cameras write),
///    every scan's entropy-coded data is walked symbol by symbol, without
///    an IDCT, and must contain every block the frame header promises before
///    the next marker. A file whose picture data was cut short and then given
///    an EOI therefore fails, even though decoders would silently fill the
///    missing area. Restart intervals (DRI/RSTn) are honoured.
///
/// Progressive and arithmetic-coded JPEGs are only checked at the marker
/// level (layer 1).
pub fn check_jpeg(bytes: &[u8]) -> Result<(), String> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return Err("the file does not start with a JPEG SOI marker".into());
    }
    let truncated = || {
        Err::<(), String>(
            "the JPEG data ends before its end-of-image marker; the file is incomplete".into(),
        )
    };
    let mut frame: Option<Frame> = None;
    let mut sequential = false;
    let mut dc: [Option<Huffman>; 4] = Default::default();
    let mut ac: [Option<Huffman>; 4] = Default::default();
    let mut restart_interval = 0usize;
    let mut scanned = [false; 256];
    let mut i = 2;
    loop {
        if bytes.get(i) != Some(&0xFF) {
            return if i >= bytes.len() {
                truncated()
            } else {
                Err(format!("a JPEG marker was expected at byte {i}"))
            };
        }
        while bytes.get(i) == Some(&0xFF) {
            i += 1;
        }
        let Some(&marker) = bytes.get(i) else {
            return truncated();
        };
        i += 1;
        if marker == 0xD9 {
            if let Some(frame) = frame.as_ref().filter(|_| sequential) {
                if let Some(missing) = frame.components.iter().find(|c| !scanned[c.id as usize]) {
                    return Err(format!(
                        "the JPEG picture is incomplete: component {} has no image data",
                        missing.id
                    ));
                }
            }
            return Ok(());
        }
        if matches!(marker, 0x01 | 0xD0..=0xD7) {
            continue;
        }
        let (Some(&hi), Some(&lo)) = (bytes.get(i), bytes.get(i + 1)) else {
            return truncated();
        };
        let length = usize::from(u16::from_be_bytes([hi, lo]));
        if length < 2 {
            return Err(format!(
                "the JPEG segment at byte {i} has an invalid length"
            ));
        }
        let Some(payload) = bytes.get(i + 2..i + length) else {
            return truncated();
        };
        i += length;
        match marker {
            0xC0 | 0xC1 => {
                frame = Some(parse_frame(payload)?);
                sequential = true;
            }
            0xC2 | 0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                frame = Some(parse_frame(payload)?);
                sequential = false;
            }
            0xC4 => parse_huffman(payload, &mut dc, &mut ac)?,
            0xDD => {
                restart_interval = usize::from(u16::from_be_bytes([
                    *payload.first().ok_or("short DRI segment")?,
                    *payload.get(1).ok_or("short DRI segment")?,
                ]));
            }
            0xDA => {
                i = match frame.as_ref().filter(|f| sequential && f.height > 0) {
                    Some(frame) => {
                        let scan = parse_scan(payload, frame)?;
                        for c in &scan {
                            scanned[c.id as usize] = true;
                        }
                        walk_scan(bytes, i, frame, &scan, &dc, &ac, restart_interval)?
                    }
                    None => skip_entropy(bytes, i).ok_or(
                        "the JPEG data ends before its end-of-image marker; the file is incomplete",
                    )?,
                };
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone)]
struct FrameComponent {
    id: u8,
    h: usize,
    v: usize,
}

#[derive(Debug, Clone)]
struct Frame {
    width: usize,
    height: usize,
    h_max: usize,
    v_max: usize,
    components: Vec<FrameComponent>,
}

#[derive(Debug, Clone)]
struct ScanComponent {
    id: u8,
    h: usize,
    v: usize,
    dc: usize,
    ac: usize,
}

#[derive(Debug, Clone)]
struct Huffman {
    max_code: [i32; 17],
    min_code: [i32; 17],
    offset: [usize; 17],
    values: Vec<u8>,
}

fn parse_frame(p: &[u8]) -> Result<Frame, String> {
    let short = || "the JPEG frame header is too short".to_string();
    let height = usize::from(u16::from_be_bytes([
        *p.get(1).ok_or_else(short)?,
        *p.get(2).ok_or_else(short)?,
    ]));
    let width = usize::from(u16::from_be_bytes([
        *p.get(3).ok_or_else(short)?,
        *p.get(4).ok_or_else(short)?,
    ]));
    let count = usize::from(*p.get(5).ok_or_else(short)?);
    let mut components = Vec::with_capacity(count);
    for k in 0..count {
        let base = 6 + 3 * k;
        let id = *p.get(base).ok_or_else(short)?;
        let sampling = *p.get(base + 1).ok_or_else(short)?;
        let (h, v) = (usize::from(sampling >> 4), usize::from(sampling & 15));
        if !(1..=4).contains(&h) || !(1..=4).contains(&v) {
            return Err("the JPEG frame header has an invalid sampling factor".into());
        }
        components.push(FrameComponent { id, h, v });
    }
    if width == 0 || components.is_empty() {
        return Err("the JPEG frame header describes an empty picture".into());
    }
    let h_max = components.iter().map(|c| c.h).max().unwrap_or(1);
    let v_max = components.iter().map(|c| c.v).max().unwrap_or(1);
    Ok(Frame {
        width,
        height,
        h_max,
        v_max,
        components,
    })
}

fn parse_huffman(
    mut p: &[u8],
    dc: &mut [Option<Huffman>; 4],
    ac: &mut [Option<Huffman>; 4],
) -> Result<(), String> {
    while !p.is_empty() {
        let info = p[0];
        let counts = p.get(1..17).ok_or("short DHT segment")?;
        let total: usize = counts.iter().map(|&c| usize::from(c)).sum();
        let values = p.get(17..17 + total).ok_or("short DHT segment")?.to_vec();
        let mut table = Huffman {
            max_code: [-1; 17],
            min_code: [0; 17],
            offset: [0; 17],
            values,
        };
        let (mut code, mut k) = (0i32, 0usize);
        for len in 1..=16 {
            let n = usize::from(counts[len - 1]);
            table.offset[len] = k;
            table.min_code[len] = code;
            code += n as i32;
            k += n;
            table.max_code[len] = if n > 0 { code - 1 } else { -1 };
            code <<= 1;
        }
        let slot = usize::from(info & 15).min(3);
        if info >> 4 == 0 {
            dc[slot] = Some(table);
        } else {
            ac[slot] = Some(table);
        }
        p = &p[17 + total..];
    }
    Ok(())
}

fn parse_scan(p: &[u8], frame: &Frame) -> Result<Vec<ScanComponent>, String> {
    let count = usize::from(*p.first().ok_or("short SOS segment")?);
    let mut scan = Vec::with_capacity(count);
    for k in 0..count {
        let id = *p.get(1 + 2 * k).ok_or("short SOS segment")?;
        let tables = *p.get(2 + 2 * k).ok_or("short SOS segment")?;
        let fc = frame
            .components
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| format!("the JPEG scan names unknown component {id}"))?;
        scan.push(ScanComponent {
            id,
            h: fc.h,
            v: fc.v,
            dc: usize::from(tables >> 4).min(3),
            ac: usize::from(tables & 15).min(3),
        });
    }
    Ok(scan)
}

/// Bit reader over entropy-coded data: undoes `FF 00` stuffing and stops at
/// the first marker.
struct Bits<'a> {
    bytes: &'a [u8],
    pos: usize,
    acc: u64,
    count: u32,
    at_marker: bool,
}

impl Bits<'_> {
    fn fill(&mut self) {
        while self.count <= 56 && !self.at_marker {
            match (self.bytes.get(self.pos), self.bytes.get(self.pos + 1)) {
                (Some(0xFF), Some(0x00)) => {
                    self.acc = (self.acc << 8) | 0xFF;
                    self.pos += 2;
                }
                (Some(0xFF), _) | (None, _) => self.at_marker = true,
                (Some(&b), _) => {
                    self.acc = (self.acc << 8) | u64::from(b);
                    self.pos += 1;
                }
            }
            if !self.at_marker {
                self.count += 8;
            }
        }
    }

    fn bit(&mut self) -> Option<i32> {
        if self.count == 0 {
            self.fill();
            if self.count == 0 {
                return None;
            }
        }
        self.count -= 1;
        Some(((self.acc >> self.count) & 1) as i32)
    }

    fn skip(&mut self, n: u32) -> Option<()> {
        for _ in 0..n {
            self.bit()?;
        }
        Some(())
    }

    fn decode(&mut self, table: &Huffman) -> Option<Result<u8, ()>> {
        let mut code = 0i32;
        for len in 1..=16 {
            code = (code << 1) | self.bit()?;
            if code <= table.max_code[len] {
                let index = table.offset[len] + (code - table.min_code[len]) as usize;
                return Some(table.values.get(index).copied().ok_or(()));
            }
        }
        Some(Err(()))
    }
}

/// Walks one sequential scan starting at `start` and returns the offset of
/// the marker that follows it.
fn walk_scan(
    bytes: &[u8],
    start: usize,
    frame: &Frame,
    scan: &[ScanComponent],
    dc: &[Option<Huffman>; 4],
    ac: &[Option<Huffman>; 4],
    restart_interval: usize,
) -> Result<usize, String> {
    let ceil = |a: usize, b: usize| a.div_ceil(b);
    // Blocks per MCU, per scan component, and the MCU count.
    let (units, total): (Vec<(&ScanComponent, usize)>, usize) = if scan.len() == 1 {
        let c = &scan[0];
        let bw = ceil(ceil(frame.width * c.h, frame.h_max), 8);
        let bh = ceil(ceil(frame.height * c.v, frame.v_max), 8);
        (vec![(c, 1)], bw * bh)
    } else {
        let mcus = ceil(frame.width, 8 * frame.h_max) * ceil(frame.height, 8 * frame.v_max);
        (scan.iter().map(|c| (c, c.h * c.v)).collect(), mcus)
    };
    for (c, _) in &units {
        if dc[c.dc].is_none() || ac[c.ac].is_none() {
            return Err(format!(
                "the JPEG scan uses an undefined Huffman table (component {})",
                c.id
            ));
        }
    }
    let incomplete = |done: usize| {
        format!(
            "the JPEG picture is incomplete: its image data stops after {done} of {total} blocks"
        )
    };
    let corrupt =
        |done: usize| format!("the JPEG image data is corrupt at block {done} of {total}");
    let mut bits = Bits {
        bytes,
        pos: start,
        acc: 0,
        count: 0,
        at_marker: false,
    };
    for mcu in 0..total {
        if restart_interval > 0 && mcu > 0 && mcu % restart_interval == 0 {
            // Byte-align and expect RSTn.
            bits.count = 0;
            bits.fill();
            bits.count = 0;
            bits.acc = 0;
            match (bytes.get(bits.pos), bytes.get(bits.pos + 1)) {
                (Some(0xFF), Some(0xD0..=0xD7)) => {
                    bits.pos += 2;
                    bits.at_marker = false;
                }
                _ => return Err(incomplete(mcu)),
            }
        }
        for (c, blocks) in &units {
            let (dct, act) = (dc[c.dc].as_ref().unwrap(), ac[c.ac].as_ref().unwrap());
            for _ in 0..*blocks {
                let s = bits
                    .decode(dct)
                    .ok_or_else(|| incomplete(mcu))?
                    .map_err(|_| corrupt(mcu))?;
                bits.skip(u32::from(s)).ok_or_else(|| incomplete(mcu))?;
                let mut k = 1;
                while k < 64 {
                    let rs = bits
                        .decode(act)
                        .ok_or_else(|| incomplete(mcu))?
                        .map_err(|_| corrupt(mcu))?;
                    let (run, size) = (usize::from(rs >> 4), u32::from(rs & 15));
                    if size == 0 {
                        if run == 15 {
                            k += 16;
                            continue;
                        }
                        break;
                    }
                    k += run;
                    bits.skip(size).ok_or_else(|| incomplete(mcu))?;
                    k += 1;
                }
                if k > 64 {
                    return Err(corrupt(mcu));
                }
            }
        }
    }
    skip_entropy(bytes, bits.pos).ok_or_else(|| incomplete(total))
}

/// Offset of the first marker (other than stuffing or RSTn) at or after `i`.
fn skip_entropy(bytes: &[u8], mut i: usize) -> Option<usize> {
    loop {
        match (bytes.get(i), bytes.get(i + 1)) {
            (Some(0xFF), Some(0x00 | 0xD0..=0xD7)) => i += 2,
            (Some(0xFF), Some(0xFF)) => i += 1,
            (Some(0xFF), Some(_)) => return Some(i),
            (Some(_), _) => i += 1,
            (None, _) => return None,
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
            image::Rgb([(x * 5) as u8, (y * 9) as u8, 120])
        });
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85)
            .encode_image(&img)
            .unwrap();
        out
    }

    /// Offset where the first scan's entropy-coded data starts.
    fn scan_start(b: &[u8]) -> usize {
        let mut i = 2;
        loop {
            let len = usize::from(u16::from_be_bytes([b[i + 2], b[i + 3]]));
            if b[i + 1] == 0xDA {
                return i + 2 + len;
            }
            i += 2 + len;
        }
    }

    /// The first `at` bytes followed by an EOI marker: picture data removed,
    /// end marker kept.
    fn cut_keep_eoi(b: &[u8], at: usize) -> Vec<u8> {
        let mut out = b[..at].to_vec();
        while out.last() == Some(&0xFF) {
            out.pop();
        }
        out.extend_from_slice(&[0xFF, 0xD9]);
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
    fn complete_jpegs_pass() {
        assert_eq!(check_image_integrity(&jpeg(40, 30)), Ok(()));
        assert_eq!(check_image_integrity(&jpeg(1, 1)), Ok(()));
        let gray = image::GrayImage::from_fn(33, 17, |x, _| image::Luma([(x * 7) as u8]));
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
            .encode_image(&gray)
            .unwrap();
        assert_eq!(check_image_integrity(&out), Ok(()));
    }

    #[test]
    fn every_truncation_fails() {
        let full = jpeg(40, 30);
        for cut in 2..full.len() - 1 {
            assert!(
                check_image_integrity(&full[..cut]).is_err(),
                "cut at {cut} passed"
            );
        }
    }

    #[test]
    fn removed_image_data_with_end_marker_kept_fails() {
        // Regression: picture data cut short, then an EOI appended. Decoders
        // fill the missing area silently; the check must not accept it.
        let full = jpeg(64, 48);
        let start = scan_start(&full);
        for at in start..full.len() - 2 {
            assert!(
                check_image_integrity(&cut_keep_eoi(&full, at)).is_err(),
                "picture cut at {at} of {} with EOI kept passed",
                full.len()
            );
        }
    }

    #[test]
    fn half_green_photo_with_most_data_removed_fails() {
        // The reviewer's case: top half green, most image data removed, EOI kept.
        let img = image::RgbImage::from_fn(256, 256, |_, y| {
            if y < 128 {
                image::Rgb([20, 200, 30])
            } else {
                image::Rgb([120, 90, 60])
            }
        });
        let mut full = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut full, 90)
            .encode_image(&img)
            .unwrap();
        let start = scan_start(&full);
        let cut = cut_keep_eoi(&full, start + (full.len() - start) / 3);
        let reason = check_image_integrity(&cut).unwrap_err();
        assert!(reason.contains("incomplete"), "{reason}");
    }

    #[test]
    fn trailing_bytes_after_eoi_are_ignored() {
        let mut data = jpeg(8, 8);
        data.extend_from_slice(b"\xFF\xD8 preview written by some cameras");
        assert_eq!(check_image_integrity(&data), Ok(()));
    }

    #[test]
    fn eoi_inside_a_segment_payload_is_not_the_end() {
        // APP1 whose payload contains FF D9, then the file stops.
        let data = [0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x06, 0xFF, 0xD9, 0x00, 0x00];
        assert!(check_image_integrity(&data).is_err());
    }

    #[test]
    fn non_jpeg_is_left_to_the_decoder() {
        assert!(check_image_integrity(b"\x89PNG\r\n\x1a\n....").is_ok());
        assert!(check_image_integrity(b"").is_ok());
    }
}
