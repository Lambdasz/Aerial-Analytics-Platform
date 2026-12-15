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

// Shared verbatim across crates; Module 6's two-argument clippy limit
// (`clippy.toml`) does not apply to this file.
#![allow(clippy::too_many_arguments)]

use serde_json::Value;

/// This plugin's manifest, embedded at build time.
pub const MANIFEST_YAML: &str = include_str!("../plugin.yaml");

/// Validates `parameters` against the manifest's parameter definitions.
///
/// `parameters` must be an object (the payload schema requires it). Declared
/// `number` values must be numbers (or numeric strings) within `min`/`max`,
/// `select` values one of `options`, `boolean` values true/false. `null`,
/// or `"auto"` for a `number`, means "use the default"; undeclared keys and
/// `string` parameters are left to the plugin. All problems are reported together. Pure.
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
            if value
                .as_str()
                .is_some_and(|s| s.trim().eq_ignore_ascii_case("auto"))
            {
                return Ok(());
            }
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
/// Three layers:
///
/// 1. The marker segments must run from SOI to EOI. Segment payloads are
///    skipped by their declared length, so an EOI inside an embedded EXIF
///    thumbnail is never mistaken for the real one. Bytes after EOI are
///    ignored (cameras append preview images there).
/// 2. Every scan's entropy-coded data is walked symbol by symbol, without an
///    IDCT, and must contain every block the frame header promises before
///    the next marker. This covers sequential (SOF0/SOF1) and progressive
///    (SOF2) Huffman JPEGs, including progressive end-of-band runs and
///    refinement scans. Restart intervals (DRI/RSTn) are honoured. A file
///    whose picture data was cut short and then given an EOI therefore
///    fails, even though decoders would silently fill the missing area.
/// 3. By EOI, every coefficient of every component must have been delivered
///    to full precision: one sequential scan per component, or progressive
///    scans covering the DC term and all 63 AC terms with every successive
///    approximation step down to bit 0. A progressive file that stops
///    cleanly between scans (a blurry, partial picture) fails here.
///
/// Lossless, hierarchical and arithmetic-coded JPEGs (SOF3, SOF5–7,
/// SOF9–15), and frames whose height is only given later by a DNL marker,
/// are rejected: they cannot be verified and the decoder does not read them.
pub fn check_jpeg(bytes: &[u8]) -> Result<(), String> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return Err("the file does not start with a JPEG SOI marker".into());
    }
    use std::ops::ControlFlow::{Break, Continue};

    let initial = ParseState {
        offset: 2,
        ..ParseState::default()
    };
    // A scan determines where to read the next marker. Carry state through
    // each step and stop at EOI or the first error.
    let result = std::iter::repeat(()).try_fold(initial, |state, ()| match state.step(bytes) {
        Ok(Some(next)) => Continue(next),
        Ok(None) => Break(Ok(())),
        Err(error) => Break(Err(error)),
    });
    match result {
        Break(result) => result,
        Continue(_) => unreachable!("repeat never runs out"),
    }
}

#[derive(Default)]
struct ParseState {
    offset: usize,
    picture: Option<Picture>,
    tables: HuffmanTables,
    restart_interval: usize,
}

impl ParseState {
    /// Advances the parser by one marker segment or standalone marker.
    /// Marker codes follow ITU-T T.81, Annex B, B.1.1.3 and Table B.1
    /// ("Marker code assignments").
    /// <https://www.w3.org/Graphics/JPEG/itu-t81>
    fn step(self, bytes: &[u8]) -> Result<Option<Self>, String> {
        let (code, payload, end) = match parse_marker(bytes, self.offset)? {
            // 0xD9 = EOI (End of Image)
            Marker::EndOfImage => {
                // A frame-less file is rejected by the decoder.
                self.picture
                    .as_ref()
                    .map_or(Ok(()), Picture::check_coverage)?;
                return Ok(None);
            }
            Marker::Standalone { next_offset } => {
                return Ok(Some(Self {
                    offset: next_offset,
                    ..self
                }));
            }
            Marker::Segment { code, payload, end } => (code, payload, end),
        };

        let next = Self {
            offset: end,
            ..self
        };
        let next = match code {
            // SOF0 (Baseline DCT), SOF1 (Extended sequential DCT), SOF2 (Progressive DCT)
            0xC0..=0xC2 => {
                if next.picture.is_some() {
                    return Err("the JPEG has more than one frame header".into());
                }
                let frame = parse_frame(payload)?;
                Self {
                    picture: Some(Picture::new(frame, code == 0xC2)?),
                    ..next
                }
            }
            // SOF3 (Lossless), SOF5..=7 (Differential), SOF9..=11 (Arithmetic), SOF13..=15
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                return Err(
                    "the JPEG uses lossless, hierarchical or arithmetic coding, which cannot be verified"
                        .into(),
                );
            }
            // DHT (Define Huffman Table)
            0xC4 => Self {
                tables: parse_huffman(payload, next.tables)?,
                ..next
            },
            // DRI (Define Restart Interval)
            0xDD => {
                let &[high, low, ..] = payload else {
                    return Err("short DRI segment".into());
                };
                Self {
                    restart_interval: usize::from(u16::from_be_bytes([high, low])),
                    ..next
                }
            }
            // SOS (Start of Scan)
            0xDA => {
                let picture = next
                    .picture
                    .ok_or("the JPEG has image data before its frame header")?;
                let (offset, picture) = walk_scan(
                    bytes,
                    end,
                    payload,
                    picture,
                    &next.tables,
                    next.restart_interval,
                )?;
                Self {
                    offset,
                    picture: Some(picture),
                    ..next
                }
            }
            _ => next,
        };
        Ok(Some(next))
    }
}

/// Upper bound on 8x8 blocks tracked for a progressive frame: 64 MiB of
/// state, about 340 megapixels with 4:2:0 chroma.
const MAX_PROGRESSIVE_BLOCKS: usize = 8 << 20;

#[derive(Debug, Clone)]
struct FrameComponent {
    id: u8,
    h: usize,
    v: usize,
    /// Blocks across and down that hold picture data.
    blocks_w: usize,
    blocks_h: usize,
    /// Blocks across including MCU padding (row stride of `nonzero`).
    alloc_w: usize,
}

#[derive(Debug, Clone)]
struct Frame {
    mcu_x: usize,
    mcu_y: usize,
    components: Vec<FrameComponent>,
}

/// Frame settings are set once. Only coverage and block masks change as scans arrive.
struct Picture {
    frame: Frame,
    progressive: bool,
    /// Per component, the lowest bit delivered for each coefficient.
    coverage: Vec<[Option<u8>; 64]>,
    /// Per component and block, which AC coefficients have become non-zero.
    nonzero: Vec<Vec<u64>>,
}

impl Picture {
    fn new(frame: Frame, progressive: bool) -> Result<Self, String> {
        let coverage = vec![[None; 64]; frame.components.len()];
        let block_counts = frame
            .components
            .iter()
            .map(|component| component.alloc_w * frame.mcu_y * component.v);
        let nonzero = if progressive {
            if block_counts.clone().sum::<usize>() > MAX_PROGRESSIVE_BLOCKS {
                return Err("the progressive JPEG is too large to verify".into());
            }
            block_counts.map(|blocks| vec![0; blocks]).collect()
        } else {
            Vec::new()
        };
        Ok(Self {
            frame,
            progressive,
            coverage,
            nonzero,
        })
    }

    fn check_coverage(&self) -> Result<(), String> {
        let incomplete = self
            .frame
            .components
            .iter()
            .zip(&self.coverage)
            .find(|(_, delivered)| delivered.iter().any(|bit| *bit != Some(0)));
        match incomplete {
            Some((component, _)) => Err(format!(
                "the JPEG picture is incomplete: component {} is missing part of its image data",
                component.id
            )),
            None => Ok(()),
        }
    }
}

#[derive(Debug, Clone)]
struct ScanComponent {
    /// Index into `Frame::components`.
    index: usize,
    dc: usize,
    ac: usize,
}

#[derive(Debug, Clone)]
struct Scan {
    components: Vec<ScanComponent>,
    /// Spectral selection (zig-zag indices) and successive approximation.
    ss: usize,
    se: usize,
    ah: u8,
    al: u8,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Pass {
    Sequential,
    DcFirst,
    DcRefine,
    AcFirst,
    AcRefine,
}

#[derive(Debug, Clone)]
struct HuffmanRange {
    min_code: i32,
    max_code: i32,
    offset: usize,
}

#[derive(Debug, Clone)]
struct Huffman {
    ranges: [HuffmanRange; 16],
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
    let sampling = (0..count)
        .map(|k| {
            let base = 6 + 3 * k;
            let id = *p.get(base).ok_or_else(short)?;
            let factors = *p.get(base + 1).ok_or_else(short)?;
            let (h, v) = (usize::from(factors >> 4), usize::from(factors & 15));
            if !(1..=4).contains(&h) || !(1..=4).contains(&v) {
                return Err("the JPEG frame header has an invalid sampling factor".into());
            }
            if p[6..base]
                .iter()
                .step_by(3)
                .any(|&previous_id| previous_id == id)
            {
                return Err(format!("the JPEG frame header repeats component {id}"));
            }
            Ok((id, h, v))
        })
        .collect::<Result<Vec<_>, String>>()?;
    if height == 0 {
        return Err(
            "the JPEG frame header gives no picture height, which cannot be verified".into(),
        );
    }
    if width == 0 || sampling.is_empty() {
        return Err("the JPEG frame header describes an empty picture".into());
    }
    // The maximum sampling factors set the MCU dimensions. Scale each
    // component's real block grid by its own factors and round up at the edges.
    // ITU-T T.81, Annex A.2 and Annex E. <https://www.w3.org/Graphics/JPEG/itu-t81>
    let h_max = sampling.iter().map(|c| c.1).max().unwrap_or(1);
    let v_max = sampling.iter().map(|c| c.2).max().unwrap_or(1);
    let (mcu_x, mcu_y) = (width.div_ceil(8 * h_max), height.div_ceil(8 * v_max));
    let components = sampling
        .into_iter()
        .map(|(id, h, v)| FrameComponent {
            id,
            h,
            v,
            blocks_w: (width * h).div_ceil(h_max).div_ceil(8),
            blocks_h: (height * v).div_ceil(v_max).div_ceil(8),
            alloc_w: mcu_x * h,
        })
        .collect();
    Ok(Frame {
        mcu_x,
        mcu_y,
        components,
    })
}

#[derive(Default)]
struct HuffmanTables {
    dc: [Option<Huffman>; 4],
    ac: [Option<Huffman>; 4],
}

struct DhtEntry<'a> {
    is_dc: bool,
    slot: usize,
    table: Huffman,
    rest: &'a [u8],
}

/// A DHT entry stores 16 code counts followed by the symbols in code order.
/// JPEG assigns consecutive codes at each length, then left-shifts for the
/// next length. Counts `[1, 0, 2, ...]` start with codes `0`, `100`, and `101`.
/// See ITU-T T.81, B.2.4.2 and Annex C.
/// <https://www.w3.org/Graphics/JPEG/itu-t81#page=54>
fn parse_dht_entry(p: &[u8]) -> Option<Result<DhtEntry<'_>, String>> {
    if p.is_empty() {
        return None;
    }
    let info = p[0];
    let Some(counts) = p.get(1..17) else {
        return Some(Err("short DHT segment".into()));
    };
    let total: usize = counts.iter().map(|&c| usize::from(c)).sum();
    let Some(values) = p.get(17..17 + total).map(<[u8]>::to_vec) else {
        return Some(Err("short DHT segment".into()));
    };
    let ranges = std::array::from_fn(|index| {
        // The prefix gives the first code and symbol offset for this length.
        let (min_code, offset) = counts[..index]
            .iter()
            .fold((0i32, 0usize), |(code, offset), &count| {
                ((code + i32::from(count)) << 1, offset + usize::from(count))
            });
        let count = i32::from(counts[index]);
        HuffmanRange {
            min_code,
            max_code: if count > 0 { min_code + count - 1 } else { -1 },
            offset,
        }
    });
    Some(Ok(DhtEntry {
        is_dc: info >> 4 == 0,
        slot: usize::from(info & 15).min(3),
        table: Huffman { ranges, values },
        rest: &p[17 + total..],
    }))
}

fn replace_slot(slots: [Option<Huffman>; 4], slot: usize, table: Huffman) -> [Option<Huffman>; 4] {
    let [s0, s1, s2, s3] = slots;
    match slot {
        0 => [Some(table), s1, s2, s3],
        1 => [s0, Some(table), s2, s3],
        2 => [s0, s1, Some(table), s3],
        _ => [s0, s1, s2, Some(table)],
    }
}

fn parse_huffman(p: &[u8], tables: HuffmanTables) -> Result<HuffmanTables, String> {
    // One segment can redefine several slots. Unfold its variable-length
    // entries into an immutable fold over the owned table slots.
    std::iter::successors(parse_dht_entry(p), |prev| {
        prev.as_ref()
            .ok()
            .and_then(|entry| parse_dht_entry(entry.rest))
    })
    .try_fold(tables, |acc, entry| {
        let entry = entry?;
        Ok(if entry.is_dc {
            HuffmanTables {
                dc: replace_slot(acc.dc, entry.slot, entry.table),
                ac: acc.ac,
            }
        } else {
            HuffmanTables {
                dc: acc.dc,
                ac: replace_slot(acc.ac, entry.slot, entry.table),
            }
        })
    })
}

fn parse_scan(p: &[u8], frame: &Frame, progressive: bool) -> Result<Scan, String> {
    let short = "short SOS segment";
    let count = usize::from(*p.first().ok_or(short)?);
    if count == 0 || count > 4 {
        return Err("the JPEG scan has an invalid component count".into());
    }
    let components = (0..count)
        .map(|k| {
            let base = 1 + 2 * k;
            let id = *p.get(base).ok_or(short)?;
            let tables = *p.get(base + 1).ok_or(short)?;
            let index = frame
                .components
                .iter()
                .position(|component| component.id == id)
                .ok_or_else(|| format!("the JPEG scan names unknown component {id}"))?;
            if p[1..base]
                .iter()
                .step_by(2)
                .any(|&previous_id| previous_id == id)
            {
                return Err(format!("the JPEG scan repeats component {id}"));
            }
            Ok(ScanComponent {
                index,
                dc: usize::from(tables >> 4).min(3),
                ac: usize::from(tables & 15).min(3),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let base = 1 + 2 * count;
    let ss = usize::from(*p.get(base).ok_or(short)?);
    let se = usize::from(*p.get(base + 1).ok_or(short)?);
    let approx = *p.get(base + 2).ok_or(short)?;
    let (ah, al) = (approx >> 4, approx & 15);
    if count > 1 {
        let blocks: usize = components
            .iter()
            .map(|c| frame.components[c.index].h * frame.components[c.index].v)
            .sum();
        if blocks > 10 {
            return Err("the JPEG scan has too many blocks per MCU".into());
        }
    }
    if progressive {
        let valid = if ss == 0 {
            se == 0
        } else {
            se >= ss && se <= 63 && count == 1
        };
        if !valid || al > 13 || (ah != 0 && ah != al + 1) {
            return Err("the JPEG progressive scan header is invalid".into());
        }
    }
    Ok(Scan {
        components,
        ss: if progressive { ss } else { 0 },
        se: if progressive { se } else { 63 },
        ah: if progressive { ah } else { 0 },
        al: if progressive { al } else { 0 },
    })
}

/// Records which coefficients `scan` delivers, rejecting scans that repeat
/// or skip a step, and says how its data is coded.
/// Spectral selection (`ss..=se`) and successive approximation (`ah` -> `al`)
/// follow ITU-T T.81, Annex B.2.3 ("Scan header syntax") and Annex G.1.1
/// ("Progressive DCT-based mode of operation"):
/// <https://www.w3.org/Graphics/JPEG/itu-t81>
fn record_coverage(scan: &Scan, coverage: &mut [[Option<u8>; 64]]) -> Result<Pass, String> {
    // Sequential scans are always (0..=63, 0, 0); a progressive DC scan
    // always ends at 0, so a full 0..=63 range only ever means sequential.
    let pass = match (scan.ss, scan.se, scan.ah) {
        (0, 63, _) => Pass::Sequential,
        (0, _, 0) => Pass::DcFirst,
        (0, _, _) => Pass::DcRefine,
        (_, _, 0) => Pass::AcFirst,
        _ => Pass::AcRefine,
    };
    let expected = (scan.ah != 0).then_some(scan.ah);
    for component in &scan.components {
        let delivered = &mut coverage[component.index][scan.ss..=scan.se];
        if delivered.iter().any(|bit| *bit != expected) {
            return Err("the JPEG scans repeat or skip part of the picture data".into());
        }
        delivered.fill(Some(scan.al));
    }
    Ok(pass)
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
            let (byte, consumed) = match (self.bytes.get(self.pos), self.bytes.get(self.pos + 1)) {
                (Some(0xFF), Some(0x00)) => (0xFF, 2),
                (Some(0xFF), _) | (None, _) => {
                    self.at_marker = true;
                    break;
                }
                (Some(&byte), _) => (byte, 1),
            };
            self.acc = (self.acc << 8) | u64::from(byte);
            self.pos += consumed;
            self.count += 8;
        }
    }

    fn consume_restart(&mut self) -> Result<(), Stop> {
        // A restart may follow padding bits, but a whole extra byte is stray data.
        self.fill();
        if self.count >= 8 {
            return Err(Stop::Corrupt);
        }
        let Some((0xD0..=0xD7, after_marker)) = read_marker(self.bytes, self.pos) else {
            return Err(Stop::Incomplete);
        };
        self.pos = after_marker;
        self.acc = 0;
        self.count = 0;
        self.at_marker = false;
        Ok(())
    }

    fn bit(&mut self) -> Result<i32, Stop> {
        if self.count == 0 {
            self.fill();
            if self.count == 0 {
                return Err(Stop::Incomplete);
            }
        }
        self.count -= 1;
        Ok(((self.acc >> self.count) & 1) as i32)
    }

    /// Reads `n` bits (at most 16) as an unsigned number.
    fn read(&mut self, n: u32) -> Result<u32, Stop> {
        (0..n).try_fold(0u32, |value, _| {
            let bit = self.bit()? as u32;
            Ok((value << 1) | bit)
        })
    }

    /// Reads the DC category and skips the corresponding difference bits.
    fn skip_dc(&mut self, table: Option<&Huffman>) -> Result<(), Stop> {
        let category = self.decode(table)?;
        self.read(u32::from(category).min(16))?;
        Ok(())
    }

    /// The high nibble is the zero run and the low nibble is the coefficient size.
    fn ac_run_size(&mut self, table: Option<&Huffman>) -> Result<(usize, u32), Stop> {
        let symbol = self.decode(table)?;
        Ok((usize::from(symbol >> 4), u32::from(symbol & 15)))
    }

    /// Extends the prefix a bit at a time until it reaches a code range.
    /// The symbol index is `offset + code - min_code`, as in T.81 F.2.2.3.
    /// <https://www.w3.org/Graphics/JPEG/itu-t81#page=113>
    fn decode(&mut self, table: Option<&Huffman>) -> Result<u8, Stop> {
        use std::ops::ControlFlow::{Break, Continue};

        let table = table.ok_or(Stop::Corrupt)?;
        let decoded = table.ranges.iter().try_fold(0, |prefix, range| {
            let bit = match self.bit() {
                Ok(bit) => bit,
                Err(stop) => return Break(Err(stop)),
            };
            let code = (prefix << 1) | bit;
            if code <= range.max_code {
                let index = range.offset + (code - range.min_code) as usize;
                Break(table.values.get(index).copied().ok_or(Stop::Corrupt))
            } else {
                Continue(code)
            }
        });
        match decoded {
            Break(symbol) => symbol,
            Continue(_) => Err(Stop::Corrupt),
        }
    }
}

/// Why a block could not be read.
#[derive(Debug, Clone, Copy)]
enum Stop {
    /// The data ran into a marker first: picture data is missing.
    Incomplete,
    /// The bits do not form valid Huffman codes.
    Corrupt,
}

/// Reads a scan and returns the next marker offset with the updated picture.
fn walk_scan(
    bytes: &[u8],
    start: usize,
    payload: &[u8],
    mut picture: Picture,
    tables: &HuffmanTables,
    restart_interval: usize,
) -> Result<(usize, Picture), String> {
    // The scan owns the picture, so it can update coverage and per-block
    // masks in place. Refinement revisits those masks in later scans.
    let HuffmanTables { dc, ac } = tables;
    let frame = &picture.frame;
    let scan = parse_scan(payload, frame, picture.progressive)?;
    let pass = record_coverage(&scan, &mut picture.coverage)?;
    let needs_dc = matches!(pass, Pass::Sequential | Pass::DcFirst);
    let needs_ac = matches!(pass, Pass::Sequential | Pass::AcFirst | Pass::AcRefine);
    let missing_table = scan.components.iter().find(|component| {
        (needs_dc && dc[component.dc].is_none()) || (needs_ac && ac[component.ac].is_none())
    });
    if let Some(component) = missing_table {
        return Err(format!(
            "the JPEG scan uses an undefined Huffman table (component {})",
            frame.components[component.index].id
        ));
    }
    // A single-component scan covers only that component's real blocks, one
    // per MCU; an interleaved scan covers whole MCUs, padding included.
    let interleaved = scan.components.len() > 1;
    let total = if interleaved {
        frame.mcu_x * frame.mcu_y
    } else {
        let c = &frame.components[scan.components[0].index];
        c.blocks_w * c.blocks_h
    };
    let fail = |stop, done| match stop {
        Stop::Incomplete => format!(
            "the JPEG picture is incomplete: its image data stops after {done} of {total} blocks"
        ),
        Stop::Corrupt => format!("the JPEG image data is corrupt at block {done} of {total}"),
    };
    let bits = Bits {
        bytes,
        pos: start,
        acc: 0,
        count: 0,
        at_marker: false,
    };
    let mut scratch = 0u64;
    // Each MCU receives the bit cursor and end-of-band run left by the previous one.
    let (bits, _) = (0..total).try_fold((bits, 0), |(mut bits, eobrun), mcu| {
        let mut eobrun = if restart_interval > 0 && mcu > 0 && mcu % restart_interval == 0 {
            bits.consume_restart().map_err(|stop| fail(stop, mcu))?;
            0
        } else {
            eobrun
        };

        scan.components
            .iter()
            .try_for_each(|component| {
                let fc = &frame.components[component.index];
                let (col, row, width, height) = if interleaved {
                    (
                        (mcu % frame.mcu_x) * fc.h,
                        (mcu / frame.mcu_x) * fc.v,
                        fc.h,
                        fc.v,
                    )
                } else {
                    (mcu % fc.blocks_w, mcu / fc.blocks_w, 1, 1)
                };
                let mut indices = (row..row + height).flat_map(|row| {
                    let start = row * fc.alloc_w + col;
                    start..start + width
                });
                let tables = (dc[component.dc].as_ref(), ac[component.ac].as_ref());
                let mut decode = |mask: &mut u64| {
                    decode_block(&mut bits, pass, &scan, tables, mask, &mut eobrun)
                };
                match picture.nonzero.get_mut(component.index) {
                    Some(blocks) => indices.try_for_each(|index| decode(&mut blocks[index])),
                    None => indices.try_for_each(|_| decode(&mut scratch)),
                }
            })
            .map_err(|stop| fail(stop, mcu))?;
        Ok::<_, String>((bits, eobrun))
    })?;
    let offset = skip_entropy(bytes, bits.pos).ok_or_else(|| fail(Stop::Incomplete, total))?;
    Ok((offset, picture))
}

/// Reads one block's share of a scan. Sequential scans read a DC category
/// and AC run/size symbols. Progressive scans send coefficient bands and
/// refinement bits across passes. See ITU-T T.81, Annexes F and G.
/// <https://www.w3.org/Graphics/JPEG/itu-t81#page=91>
///
/// Each bit in `mask` marks a non-zero AC coefficient at that zig-zag index.
/// Refinement skips zero coefficients by run length and consumes correction
/// bits for coefficients already marked in the mask.
fn decode_block(
    bits: &mut Bits,
    pass: Pass,
    scan: &Scan,
    (dc, ac): (Option<&Huffman>, Option<&Huffman>),
    mask: &mut u64,
    eobrun: &mut u32,
) -> Result<(), Stop> {
    match pass {
        Pass::Sequential => {
            bits.skip_dc(dc)?;
            decode_sequential_ac(bits, ac)
        }
        Pass::DcFirst => bits.skip_dc(dc),
        Pass::DcRefine => bits.bit().map(|_| ()),
        Pass::AcFirst => decode_ac_first(bits, scan, ac, mask, eobrun),
        Pass::AcRefine => decode_ac_refinement(bits, scan, ac, mask, eobrun),
    }
}

/// Carries the coefficient index through one Huffman symbol at a time.
/// Each symbol advances the index or returns `None` at end-of-band.
fn fold_ac_band(
    start: usize,
    end: usize,
    mut advance: impl FnMut(usize) -> Result<Option<usize>, Stop>,
) -> Result<usize, Stop> {
    use std::ops::ControlFlow::{Break, Continue};

    let position = std::iter::repeat(()).try_fold(start, |index, ()| {
        if index > end {
            return Break(Ok(index));
        }
        match advance(index) {
            Ok(Some(next)) => Continue(next),
            Ok(None) => Break(Ok(index)),
            Err(stop) => Break(Err(stop)),
        }
    });
    match position {
        Break(result) => result,
        Continue(_) => unreachable!("repeat never runs out"),
    }
}

fn decode_sequential_ac(bits: &mut Bits, ac: Option<&Huffman>) -> Result<(), Stop> {
    let end = fold_ac_band(1, 63, |index| match bits.ac_run_size(ac)? {
        (15, 0) => Ok(Some(index + 16)),
        (_, 0) => Ok(None),
        (run, size) => {
            bits.read(size)?;
            Ok(Some(index + run + 1))
        }
    })?;
    if end > 64 {
        return Err(Stop::Corrupt);
    }
    Ok(())
}

fn decode_ac_first(
    bits: &mut Bits,
    scan: &Scan,
    ac: Option<&Huffman>,
    mask: &mut u64,
    eobrun: &mut u32,
) -> Result<(), Stop> {
    if *eobrun > 0 {
        *eobrun -= 1;
        return Ok(());
    }

    let end = fold_ac_band(scan.ss, scan.se, |index| match bits.ac_run_size(ac)? {
        (15, 0) => Ok(Some(index + 16)),
        (run, 0) => {
            *eobrun = (1u32 << run) - 1 + bits.read(run as u32)?;
            Ok(None)
        }
        (run, size) => {
            let coefficient = index + run;
            if coefficient > scan.se {
                return Err(Stop::Corrupt);
            }
            bits.read(size)?;
            *mask |= 1u64 << coefficient;
            Ok(Some(coefficient + 1))
        }
    })?;
    if end > scan.se + 1 {
        return Err(Stop::Corrupt);
    }
    Ok(())
}

/// Correction bits for prior non-zero coefficients are interleaved with each
/// zero run. See T.81 G.1.2.3 and libjpeg's `decode_mcu_AC_refine`.
/// <https://raw.githubusercontent.com/libjpeg-turbo/libjpeg-turbo/3.0.4/jdphuff.c>
fn decode_ac_refinement(
    bits: &mut Bits,
    scan: &Scan,
    ac: Option<&Huffman>,
    mask: &mut u64,
    eobrun: &mut u32,
) -> Result<(), Stop> {
    let remaining_start = if *eobrun > 0 {
        scan.ss
    } else {
        fold_ac_band(scan.ss, scan.se, |index| {
            let (zeros, size) = bits.ac_run_size(ac)?;
            match size {
                0 if zeros < 15 => {
                    *eobrun = (1u32 << zeros) + bits.read(zeros as u32)?;
                    return Ok(None);
                }
                0 => {}
                1 => {
                    bits.bit()?;
                }
                _ => return Err(Stop::Corrupt),
            }

            let coefficient = refine_zero_run(bits, index, scan.se, *mask, zeros)?;
            if size == 1 {
                if coefficient > scan.se {
                    return Err(Stop::Corrupt);
                }
                *mask |= 1u64 << coefficient;
            }
            Ok(Some(coefficient + 1))
        })?
    };

    if *eobrun > 0 {
        (remaining_start..scan.se + 1)
            .filter(|&index| *mask & (1u64 << index) != 0)
            .try_for_each(|_| bits.bit().map(|_| ()))?;
        *eobrun -= 1;
    }
    Ok(())
}

/// Consumes correction bits until the zero run ends and returns the next zero
/// coefficient's position. If the band runs out, returns one past its end.
fn refine_zero_run(
    bits: &mut Bits,
    start: usize,
    end: usize,
    mask: u64,
    zeros: usize,
) -> Result<usize, Stop> {
    use std::ops::ControlFlow::{Break, Continue};

    let position = (start..end + 1).try_fold(zeros, |zeros, index| {
        if mask & (1u64 << index) != 0 {
            match bits.bit() {
                Ok(_) => Continue(zeros),
                Err(stop) => Break(Err(stop)),
            }
        } else if zeros == 0 {
            Break(Ok(index))
        } else {
            Continue(zeros - 1)
        }
    });
    match position {
        Continue(_) => Ok(end + 1),
        Break(result) => result,
    }
}

enum Marker<'a> {
    EndOfImage,
    Standalone {
        next_offset: usize,
    },
    Segment {
        code: u8,
        payload: &'a [u8],
        end: usize,
    },
}

fn parse_marker(bytes: &[u8], offset: usize) -> Result<Marker<'_>, String> {
    let truncated = || {
        String::from("the JPEG data ends before its end-of-image marker; the file is incomplete")
    };
    match bytes.get(offset) {
        Some(0xFF) => {}
        Some(_) => return Err(format!("a JPEG marker was expected at byte {offset}")),
        None => return Err(truncated()),
    }
    let (code, start) = read_marker(bytes, offset).ok_or_else(truncated)?;
    match code {
        0xD9 => Ok(Marker::EndOfImage),
        0x01 | 0xD0..=0xD7 => Ok(Marker::Standalone { next_offset: start }),
        _ => {
            let (Some(&hi), Some(&lo)) = (bytes.get(start), bytes.get(start + 1)) else {
                return Err(truncated());
            };
            let length = usize::from(u16::from_be_bytes([hi, lo]));
            if length < 2 {
                return Err(format!(
                    "the JPEG segment at byte {start} has an invalid length"
                ));
            }
            let end = start + length;
            let payload = bytes.get(start + 2..end).ok_or_else(truncated)?;
            Ok(Marker::Segment { code, payload, end })
        }
    }
}

/// Reads the marker code after its 0xFF prefix and any 0xFF fill bytes.
fn read_marker(bytes: &[u8], start: usize) -> Option<(u8, usize)> {
    let tail = bytes.get(start..)?;
    if tail.first() != Some(&0xFF) {
        return None;
    }
    let code_offset = tail.iter().position(|&byte| byte != 0xFF)?;
    Some((tail[code_offset], start + code_offset + 1))
}

/// Offset of the first marker (other than stuffing or RSTn) at or after `start`.
fn skip_entropy(bytes: &[u8], start: usize) -> Option<usize> {
    bytes
        .get(start..)?
        .windows(2)
        .position(|pair| pair[0] == 0xFF && !matches!(pair[1], 0x00 | 0xD0..=0xD7 | 0xFF))
        .map(|offset| start + offset)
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
        // "auto" means the default for a number, as Module 4 has always read it.
        assert!(validate_parameters(MANIFEST, &json!({"threshold_value": "auto"})).is_ok());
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
    fn rejects_infinite_and_non_scalar_values() {
        for bad in [
            json!("Infinity"),
            json!("-inf"),
            json!("NaN"),
            json!([0.5]),
            json!({"v": 0.5}),
            json!(true),
        ] {
            let p = json!({ "threshold_value": bad });
            assert!(validate_parameters(MANIFEST, &p).is_err(), "{p} passed");
        }
        assert!(validate_parameters(MANIFEST, &json!({"method": ["ExG"]})).is_err());
        assert!(validate_parameters(MANIFEST, &json!({"refine": [true]})).is_err());
        assert!(validate_parameters(MANIFEST, &json!({"refine": 1})).is_err());
    }

    #[test]
    fn this_plugins_manifest_defaults_validate() {
        // A payload carrying every declared default must pass this plugin's
        // own embedded contract, and a value past a declared bound must not.
        let manifest: Value = serde_yaml::from_str(MANIFEST_YAML).unwrap();
        let defs = manifest["parameters"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(!defs.is_empty());
        let defaults: serde_json::Map<String, Value> = defs
            .iter()
            .filter_map(|d| Some((d["name"].as_str()?.to_string(), d["default"].clone())))
            .collect();
        assert_eq!(
            validate_parameters(MANIFEST_YAML, &Value::Object(defaults)),
            Ok(())
        );
        for def in defs.iter().filter(|d| d["max"].is_number()) {
            let name = def["name"].as_str().unwrap();
            let p = json!({ name: def["max"].as_f64().unwrap() + 1.0 });
            assert!(
                validate_parameters(MANIFEST_YAML, &p).is_err(),
                "{p} passed"
            );
        }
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

    /// Made with libjpeg's `cjpeg`: `-progressive -quality 90` (128x128, top
    /// half green, 4:2:0), `-progressive -restart 2B -sample 2x2,1x1,1x1`
    /// (45x29 gradient) and `-restart 1B -sample 2x1,1x1,1x1` (sequential).
    const PROGRESSIVE_HALF_GREEN: &[u8] = include_bytes!("../testdata/progressive_half_green.jpg");
    const PROGRESSIVE_RESTART_ODD: &[u8] =
        include_bytes!("../testdata/progressive_restart_odd.jpg");
    const SEQUENTIAL_RESTART: &[u8] = include_bytes!("../testdata/sequential_restart.jpg");

    #[test]
    fn progressive_and_restart_jpegs_pass() {
        assert_eq!(check_jpeg(PROGRESSIVE_HALF_GREEN), Ok(()));
        assert_eq!(check_jpeg(PROGRESSIVE_RESTART_ODD), Ok(()));
        assert_eq!(check_jpeg(SEQUENTIAL_RESTART), Ok(()));
    }

    #[test]
    fn progressive_cut_short_with_end_marker_kept_fails() {
        // Regression: a progressive JPEG whose picture data is cut short,
        // anywhere (inside a scan or cleanly between scans), and given an
        // EOI must fail, like the sequential case.
        for full in [
            PROGRESSIVE_HALF_GREEN,
            PROGRESSIVE_RESTART_ODD,
            SEQUENTIAL_RESTART,
        ] {
            let start = scan_start(full);
            for at in start..full.len() - 2 {
                assert!(
                    check_jpeg(&cut_keep_eoi(full, at)).is_err(),
                    "picture cut at {at} of {} with EOI kept passed",
                    full.len()
                );
            }
            for cut in 2..full.len() - 1 {
                assert!(check_jpeg(&full[..cut]).is_err(), "cut at {cut} passed");
            }
        }
    }

    /// `full` with `extra` inserted right before its first RSTn marker.
    fn insert_before_first_restart(full: &[u8], extra: &[u8]) -> Vec<u8> {
        let start = scan_start(full);
        let at = (start..full.len() - 1)
            .find(|&i| full[i] == 0xFF && (0xD0..=0xD7).contains(&full[i + 1]))
            .expect("fixture has restart markers");
        [&full[..at], extra, &full[at..]].concat()
    }

    #[test]
    fn fill_bytes_before_a_restart_marker_are_allowed() {
        for full in [SEQUENTIAL_RESTART, PROGRESSIVE_RESTART_ODD] {
            let padded = insert_before_first_restart(full, &[0xFF, 0xFF]);
            assert_eq!(check_jpeg(&padded), Ok(()));
        }
    }

    #[test]
    fn stray_bytes_before_a_restart_marker_fail() {
        for full in [SEQUENTIAL_RESTART, PROGRESSIVE_RESTART_ODD] {
            for extra in [&[0x55][..], &[0x00, 0x12, 0x34]] {
                let stray = insert_before_first_restart(full, extra);
                assert!(check_jpeg(&stray).is_err(), "{extra:?} before RSTn passed");
            }
        }
    }

    #[test]
    fn progressive_half_green_photo_with_most_data_removed_fails() {
        // The reviewer's progressive case: half green, most image data
        // removed, EOI kept.
        let full = PROGRESSIVE_HALF_GREEN;
        let start = scan_start(full);
        let cut = cut_keep_eoi(full, start + (full.len() - start) / 3);
        let reason = check_jpeg(&cut).unwrap_err();
        assert!(reason.contains("incomplete"), "{reason}");
    }

    #[test]
    fn unverifiable_codings_are_rejected() {
        // SOF9 (arithmetic coding) header for a 1x1 grey picture.
        let data = [
            0xFF, 0xD8, 0xFF, 0xC9, 0x00, 0x0B, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01, 0x01, 0x11,
            0x00, 0xFF, 0xD9,
        ];
        assert!(check_jpeg(&data)
            .unwrap_err()
            .contains("cannot be verified"));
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
