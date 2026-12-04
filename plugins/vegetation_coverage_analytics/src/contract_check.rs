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
    let truncated = || {
        Err::<(), String>(
            "the JPEG data ends before its end-of-image marker; the file is incomplete".into(),
        )
    };
    let mut frame: Option<Frame> = None;
    let mut progressive = false;
    let mut dc: [Option<Huffman>; 4] = Default::default();
    let mut ac: [Option<Huffman>; 4] = Default::default();
    let mut restart_interval = 0usize;
    // Per frame component: the lowest bit delivered so far for each of the
    // 64 coefficients (`None` = not delivered yet).
    let mut coverage: Vec<[Option<u8>; 64]> = Vec::new();
    // Per frame component, per block: which AC coefficients are non-zero so
    // far. Progressive refinement scans need it to parse their bits.
    let mut nonzero: Vec<Vec<u64>> = Vec::new();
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
            // A file with no frame has no picture to be incomplete; the
            // decoder rejects it loudly, so it is left to the decoder.
            let Some(frame) = frame.as_ref() else {
                return Ok(());
            };
            for (c, delivered) in frame.components.iter().zip(&coverage) {
                if delivered.iter().any(|bit| *bit != Some(0)) {
                    return Err(format!(
                        "the JPEG picture is incomplete: component {} is missing part of its image data",
                        c.id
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
            0xC0..=0xC2 => {
                if frame.is_some() {
                    return Err("the JPEG has more than one frame header".into());
                }
                let parsed = parse_frame(payload)?;
                progressive = marker == 0xC2;
                coverage = vec![[None; 64]; parsed.components.len()];
                if progressive {
                    let blocks: usize = parsed
                        .components
                        .iter()
                        .map(|c| c.alloc_w * parsed.mcu_y * c.v)
                        .sum();
                    if blocks > MAX_PROGRESSIVE_BLOCKS {
                        return Err("the progressive JPEG is too large to verify".into());
                    }
                    nonzero = parsed
                        .components
                        .iter()
                        .map(|c| vec![0u64; c.alloc_w * parsed.mcu_y * c.v])
                        .collect();
                }
                frame = Some(parsed);
            }
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                return Err(
                    "the JPEG uses lossless, hierarchical or arithmetic coding, which cannot be verified"
                        .into(),
                );
            }
            0xC4 => parse_huffman(payload, &mut dc, &mut ac)?,
            0xDD => {
                restart_interval = usize::from(u16::from_be_bytes([
                    *payload.first().ok_or("short DRI segment")?,
                    *payload.get(1).ok_or("short DRI segment")?,
                ]));
            }
            0xDA => {
                let frame = frame
                    .as_ref()
                    .ok_or("the JPEG has image data before its frame header")?;
                let scan = parse_scan(payload, frame, progressive)?;
                let pass = record_coverage(&scan, &mut coverage)?;
                i = walk_scan(
                    bytes,
                    i,
                    frame,
                    &scan,
                    pass,
                    &dc,
                    &ac,
                    restart_interval,
                    &mut nonzero,
                )?;
            }
            _ => {}
        }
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
    let mut sampling = Vec::with_capacity(count);
    for k in 0..count {
        let base = 6 + 3 * k;
        let id = *p.get(base).ok_or_else(short)?;
        let factors = *p.get(base + 1).ok_or_else(short)?;
        let (h, v) = (usize::from(factors >> 4), usize::from(factors & 15));
        if !(1..=4).contains(&h) || !(1..=4).contains(&v) {
            return Err("the JPEG frame header has an invalid sampling factor".into());
        }
        if sampling.iter().any(|&(other, _, _)| other == id) {
            return Err(format!("the JPEG frame header repeats component {id}"));
        }
        sampling.push((id, h, v));
    }
    if height == 0 {
        return Err(
            "the JPEG frame header gives no picture height, which cannot be verified".into(),
        );
    }
    if width == 0 || sampling.is_empty() {
        return Err("the JPEG frame header describes an empty picture".into());
    }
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

fn parse_scan(p: &[u8], frame: &Frame, progressive: bool) -> Result<Scan, String> {
    let short = "short SOS segment";
    let count = usize::from(*p.first().ok_or(short)?);
    if count == 0 || count > 4 {
        return Err("the JPEG scan has an invalid component count".into());
    }
    let mut components: Vec<ScanComponent> = Vec::with_capacity(count);
    for k in 0..count {
        let id = *p.get(1 + 2 * k).ok_or(short)?;
        let tables = *p.get(2 + 2 * k).ok_or(short)?;
        let index = frame
            .components
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| format!("the JPEG scan names unknown component {id}"))?;
        if components.iter().any(|c| c.index == index) {
            return Err(format!("the JPEG scan repeats component {id}"));
        }
        components.push(ScanComponent {
            index,
            dc: usize::from(tables >> 4).min(3),
            ac: usize::from(tables & 15).min(3),
        });
    }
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
    for c in &scan.components {
        for bit in &mut coverage[c.index][scan.ss..=scan.se] {
            let expected = if scan.ah == 0 { None } else { Some(scan.ah) };
            if *bit != expected {
                return Err("the JPEG scans repeat or skip part of the picture data".into());
            }
            *bit = Some(scan.al);
        }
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

    /// Reads `n` bits (at most 16) as an unsigned number.
    fn read(&mut self, n: u32) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..n {
            value = (value << 1) | self.bit()? as u32;
        }
        Some(value)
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

/// Why a block could not be read.
#[derive(Debug, Clone, Copy)]
enum Stop {
    /// The data ran into a marker first: picture data is missing.
    Incomplete,
    /// The bits do not form valid Huffman codes.
    Corrupt,
}

/// Walks one scan starting at `start` and returns the offset of the marker
/// that follows it.
#[allow(clippy::too_many_arguments)]
fn walk_scan(
    bytes: &[u8],
    start: usize,
    frame: &Frame,
    scan: &Scan,
    pass: Pass,
    dc: &[Option<Huffman>; 4],
    ac: &[Option<Huffman>; 4],
    restart_interval: usize,
    nonzero: &mut [Vec<u64>],
) -> Result<usize, String> {
    let needs_dc = matches!(pass, Pass::Sequential | Pass::DcFirst);
    let needs_ac = matches!(pass, Pass::Sequential | Pass::AcFirst | Pass::AcRefine);
    for c in &scan.components {
        if (needs_dc && dc[c.dc].is_none()) || (needs_ac && ac[c.ac].is_none()) {
            return Err(format!(
                "the JPEG scan uses an undefined Huffman table (component {})",
                frame.components[c.index].id
            ));
        }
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
    let incomplete = |done: usize| {
        format!(
            "the JPEG picture is incomplete: its image data stops after {done} of {total} blocks"
        )
    };
    let corrupt =
        |done: usize| format!("the JPEG image data is corrupt at block {done} of {total}");
    let fail = |stop: Stop, done: usize| match stop {
        Stop::Incomplete => incomplete(done),
        Stop::Corrupt => corrupt(done),
    };
    let mut bits = Bits {
        bytes,
        pos: start,
        acc: 0,
        count: 0,
        at_marker: false,
    };
    let mut eobrun = 0u32;
    let mut scratch = 0u64;
    for mcu in 0..total {
        if restart_interval > 0 && mcu > 0 && mcu % restart_interval == 0 {
            // Byte-align: under 8 padding bits may remain; a whole byte or
            // more before RSTn is data that belongs to no block.
            bits.fill();
            if bits.count >= 8 {
                return Err(corrupt(mcu));
            }
            bits.count = 0;
            bits.acc = 0;
            // Any number of 0xFF fill bytes may precede the marker.
            let mut at = bits.pos;
            while bytes.get(at) == Some(&0xFF) && bytes.get(at + 1) == Some(&0xFF) {
                at += 1;
            }
            match (bytes.get(at), bytes.get(at + 1)) {
                (Some(0xFF), Some(0xD0..=0xD7)) => {
                    bits.pos = at + 2;
                    bits.at_marker = false;
                }
                _ => return Err(incomplete(mcu)),
            }
            eobrun = 0;
        }
        for c in &scan.components {
            let fc = &frame.components[c.index];
            let (per_x, per_y) = if interleaved { (fc.h, fc.v) } else { (1, 1) };
            for by in 0..per_y {
                for bx in 0..per_x {
                    let (col, row) = if interleaved {
                        (
                            (mcu % frame.mcu_x) * fc.h + bx,
                            (mcu / frame.mcu_x) * fc.v + by,
                        )
                    } else {
                        (mcu % fc.blocks_w, mcu / fc.blocks_w)
                    };
                    let mask = match nonzero.get_mut(c.index) {
                        Some(blocks) => &mut blocks[row * fc.alloc_w + col],
                        None => &mut scratch,
                    };
                    let tables = (dc[c.dc].as_ref(), ac[c.ac].as_ref());
                    decode_block(&mut bits, pass, scan, tables, mask, &mut eobrun)
                        .map_err(|stop| fail(stop, mcu))?;
                }
            }
        }
    }
    skip_entropy(bytes, bits.pos).ok_or_else(|| incomplete(total))
}

/// Reads one block's share of a scan. `mask` holds the block's non-zero AC
/// coefficients (bit k = zig-zag index k) for progressive scans.
fn decode_block(
    bits: &mut Bits,
    pass: Pass,
    scan: &Scan,
    (dc, ac): (Option<&Huffman>, Option<&Huffman>),
    mask: &mut u64,
    eobrun: &mut u32,
) -> Result<(), Stop> {
    let bit = |bits: &mut Bits| bits.bit().ok_or(Stop::Incomplete);
    let read = |bits: &mut Bits, n: u32| bits.read(n).ok_or(Stop::Incomplete);
    let symbol = |bits: &mut Bits, table: Option<&Huffman>| {
        bits.decode(table.ok_or(Stop::Corrupt)?)
            .ok_or(Stop::Incomplete)?
            .map_err(|_| Stop::Corrupt)
    };
    match pass {
        Pass::Sequential => {
            let s = symbol(bits, dc)?;
            read(bits, u32::from(s).min(16))?;
            let mut k = 1;
            while k < 64 {
                let rs = symbol(bits, ac)?;
                let (run, size) = (usize::from(rs >> 4), u32::from(rs & 15));
                if size == 0 {
                    if run == 15 {
                        k += 16;
                        continue;
                    }
                    break;
                }
                k += run;
                read(bits, size)?;
                k += 1;
            }
            if k > 64 {
                return Err(Stop::Corrupt);
            }
        }
        Pass::DcFirst => {
            let s = symbol(bits, dc)?;
            read(bits, u32::from(s).min(16))?;
        }
        Pass::DcRefine => {
            bit(bits)?;
        }
        Pass::AcFirst => {
            if *eobrun > 0 {
                *eobrun -= 1;
                return Ok(());
            }
            let mut k = scan.ss;
            while k <= scan.se {
                let rs = symbol(bits, ac)?;
                let (run, size) = (usize::from(rs >> 4), u32::from(rs & 15));
                if size == 0 {
                    if run < 15 {
                        *eobrun = (1u32 << run) - 1 + read(bits, run as u32)?;
                        break;
                    }
                    k += 16;
                    continue;
                }
                k += run;
                if k > scan.se {
                    return Err(Stop::Corrupt);
                }
                read(bits, size)?;
                *mask |= 1u64 << k;
                k += 1;
            }
            if k > scan.se + 1 {
                return Err(Stop::Corrupt);
            }
        }
        Pass::AcRefine => {
            // Mirrors libjpeg's decode_mcu_AC_refine: correction bits for
            // already non-zero coefficients are interleaved with the run.
            let mut k = scan.ss;
            if *eobrun == 0 {
                while k <= scan.se {
                    let rs = symbol(bits, ac)?;
                    let (mut run, size) = (i32::from(rs >> 4), rs & 15);
                    match size {
                        0 if run < 15 => {
                            *eobrun = (1u32 << run) + read(bits, run as u32)?;
                            break;
                        }
                        0 => {}
                        1 => {
                            bit(bits)?;
                        }
                        _ => return Err(Stop::Corrupt),
                    }
                    while k <= scan.se {
                        if *mask & (1u64 << k) != 0 {
                            bit(bits)?;
                        } else {
                            run -= 1;
                            if run < 0 {
                                break;
                            }
                        }
                        k += 1;
                    }
                    if size != 0 {
                        if k > scan.se {
                            return Err(Stop::Corrupt);
                        }
                        *mask |= 1u64 << k;
                    }
                    k += 1;
                }
            }
            if *eobrun > 0 {
                while k <= scan.se {
                    if *mask & (1u64 << k) != 0 {
                        bit(bits)?;
                    }
                    k += 1;
                }
                *eobrun -= 1;
            }
        }
    }
    Ok(())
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
