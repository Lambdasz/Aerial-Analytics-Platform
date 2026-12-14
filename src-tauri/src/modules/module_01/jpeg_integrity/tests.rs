use super::*;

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
    let end = b[..at]
        .iter()
        .rposition(|&byte| byte != 0xFF)
        .map_or(0, |last| last + 1);
    [&b[..end], &[0xFF, 0xD9]].concat()
}

#[test]
fn complete_jpegs_pass() {
    assert_eq!(check_jpeg(&jpeg(40, 30)), Ok(()));
    assert_eq!(check_jpeg(&jpeg(1, 1)), Ok(()));
    let gray = image::GrayImage::from_fn(33, 17, |x, _| image::Luma([(x * 7) as u8]));
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&gray)
        .unwrap();
    assert_eq!(check_jpeg(&out), Ok(()));
}

#[test]
fn repeated_components_are_rejected_in_frame_and_scan_headers() {
    let repeated_frame = [8, 0, 1, 0, 1, 2, 1, 0x11, 0, 1, 0x11, 0];
    assert_eq!(
        parse_frame(&repeated_frame).unwrap_err(),
        "the JPEG frame header repeats component 1"
    );

    let valid_frame = [8, 0, 1, 0, 1, 2, 1, 0x11, 0, 2, 0x11, 0];
    let frame = parse_frame(&valid_frame).expect("frame with two distinct components");
    let repeated_scan = [2, 1, 0, 1, 0, 0, 63, 0];
    assert_eq!(
        parse_scan(&repeated_scan, &frame, false).unwrap_err(),
        "the JPEG scan repeats component 1"
    );
}

#[test]
fn huffman_ranges_keep_code_and_symbol_offsets_across_empty_lengths() {
    let counts = [1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let payload = [&[0][..], &counts, &[11, 12, 13]].concat();
    let tables = parse_huffman(&payload, HuffmanTables::default()).expect("one DC table");
    let table = tables.dc[0].as_ref().expect("DC table at slot zero");
    let ranges: Vec<_> = table.ranges[..3]
        .iter()
        .map(|range| (range.min_code, range.max_code, range.offset))
        .collect();
    assert_eq!(ranges, [(0, 0, 0), (2, -1, 1), (4, 5, 1)]);
    assert_eq!(table.values, [11, 12, 13]);
}

#[test]
fn every_truncation_fails() {
    let full = jpeg(40, 30);
    for cut in 2..full.len() - 1 {
        assert!(check_jpeg(&full[..cut]).is_err(), "cut at {cut} passed");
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
            check_jpeg(&cut_keep_eoi(&full, at)).is_err(),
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
    let reason = check_jpeg(&cut).unwrap_err();
    assert!(reason.contains("incomplete"), "{reason}");
}

/// Made with libjpeg's `cjpeg`: `-progressive -quality 90` (128x128, top
/// half green, 4:2:0), `-progressive -restart 2B -sample 2x2,1x1,1x1`
/// (45x29 gradient) and `-restart 1B -sample 2x1,1x1,1x1` (sequential).
const PROGRESSIVE_HALF_GREEN: &[u8] = include_bytes!("../testdata/progressive_half_green.jpg");
const PROGRESSIVE_RESTART_ODD: &[u8] = include_bytes!("../testdata/progressive_restart_odd.jpg");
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
        0xFF, 0xD8, 0xFF, 0xC9, 0x00, 0x0B, 0x08, 0x00, 0x01, 0x00, 0x01, 0x01, 0x01, 0x11, 0x00,
        0xFF, 0xD9,
    ];
    assert!(check_jpeg(&data)
        .unwrap_err()
        .contains("cannot be verified"));
}

#[test]
fn plugin_copies_match_this_check() {
    // The RGB plugins build on their own, so each carries a copy of this
    // check in `src/contract_check.rs`. CI only tests this crate, so the
    // copies are pinned here: identical to each other, containing this
    // file's check verbatim, with the same fixtures.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugins");
    let here = include_str!("../jpeg_integrity.rs");
    let start = here
        .find("/// Checks that a JPEG holds a complete picture. Pure.")
        .unwrap();
    let end = here.find("\n#[cfg(test)]").unwrap();
    let check = &here[start..end];
    let plugins = [
        "rgb-vegetation-detection",
        "vegetation_coverage_analytics",
        "vegetation_condition_analysis",
    ];
    let read = |path: std::path::PathBuf| {
        std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    };
    let first = read(root.join(plugins[0]).join("src/contract_check.rs"));
    for plugin in plugins {
        let copy = read(root.join(plugin).join("src/contract_check.rs"));
        assert!(
            copy == first,
            "{plugin}/src/contract_check.rs differs from {}",
            plugins[0]
        );
        let text = String::from_utf8(copy).unwrap();
        assert!(
            text.contains(check),
            "{plugin}/src/contract_check.rs does not contain jpeg_integrity.rs's check"
        );
        for (name, bytes) in [
            ("progressive_half_green.jpg", PROGRESSIVE_HALF_GREEN),
            ("progressive_restart_odd.jpg", PROGRESSIVE_RESTART_ODD),
            ("sequential_restart.jpg", SEQUENTIAL_RESTART),
        ] {
            let fixture = read(root.join(plugin).join("testdata").join(name));
            assert!(fixture == bytes, "{plugin}/testdata/{name} differs");
        }
    }
}

#[test]
fn trailing_bytes_after_eoi_are_ignored() {
    let full = jpeg(8, 8);
    let data = [full.as_slice(), b"\xFF\xD8 preview written by some cameras"].concat();
    assert_eq!(check_jpeg(&data), Ok(()));
}

#[test]
fn eoi_inside_a_segment_payload_is_not_the_end() {
    // APP1 whose payload contains FF D9, then the file stops.
    let data = [0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x06, 0xFF, 0xD9, 0x00, 0x00];
    assert!(check_jpeg(&data).is_err());
}

#[test]
fn incomplete_and_malformed_markers_report_distinct_errors() {
    let start = b"\xFF\xD8\xFF\x01";
    let check_suffix = |suffix: &[u8]| check_jpeg(&[start.as_slice(), suffix].concat());
    assert!(check_suffix(b"\xFF\xE1\x00")
        .unwrap_err()
        .contains("the file is incomplete"));
    assert_eq!(
        check_suffix(b"\xFF\xE1\x00\x01").unwrap_err(),
        "the JPEG segment at byte 6 has an invalid length"
    );
    assert_eq!(
        check_suffix(b"\x00").unwrap_err(),
        "a JPEG marker was expected at byte 4"
    );
}

#[test]
fn header_only_and_garbage_fail() {
    assert!(check_jpeg(b"\xFF\xD8\xFFnot a jpeg").is_err());
    assert!(check_jpeg(b"").is_err());
    assert!(check_jpeg(b"\x89PNG").is_err());
}
