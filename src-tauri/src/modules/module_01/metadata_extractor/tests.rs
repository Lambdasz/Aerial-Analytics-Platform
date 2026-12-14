use super::*;

fn jpeg_with_sof(width: u16, height: u16) -> Vec<u8> {
    let mut v = vec![0xFF, 0xD8];
    // SOF0 segment: length 11, precision 8, h, w.
    v.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x0B, 0x08]);
    v.extend_from_slice(&height.to_be_bytes());
    v.extend_from_slice(&width.to_be_bytes());
    v.extend_from_slice(&[0x01, 0x01, 0x11, 0x00]);
    v.extend_from_slice(&[0xFF, 0xD9]);
    v
}

fn tiff_le_with_dimensions(width: u32, height: u32) -> Vec<u8> {
    let mut v = vec![0x49, 0x49, 0x2A, 0x00, 0x08, 0x00, 0x00, 0x00];
    v.extend_from_slice(&2u16.to_le_bytes());
    // ImageWidth 256, LONG, count 1.
    v.extend_from_slice(&256u16.to_le_bytes());
    v.extend_from_slice(&4u16.to_le_bytes());
    v.extend_from_slice(&1u32.to_le_bytes());
    v.extend_from_slice(&width.to_le_bytes());
    // ImageLength 257.
    v.extend_from_slice(&257u16.to_le_bytes());
    v.extend_from_slice(&4u16.to_le_bytes());
    v.extend_from_slice(&1u32.to_le_bytes());
    v.extend_from_slice(&height.to_le_bytes());
    v.extend_from_slice(&0u32.to_le_bytes()); // next IFD
    v
}

/// DNG whose IFD0 is a 256x171 reduced-resolution preview
/// (`NewSubfileType = 1`) and whose SubIFD holds the full image.
fn tiff_le_with_preview_ifd0(full: (u32, u32), preview: (u32, u32)) -> Vec<u8> {
    fn entry(tag: u16, typ: u16, value: u32) -> Vec<u8> {
        let mut e = tag.to_le_bytes().to_vec();
        e.extend_from_slice(&typ.to_le_bytes());
        e.extend_from_slice(&1u32.to_le_bytes());
        e.extend_from_slice(&value.to_le_bytes());
        e
    }
    // IFD0 at 8: count + 4 entries + next = 54 bytes, so SubIFD at 62.
    let mut v = vec![0x49, 0x49, 0x2A, 0x00, 0x08, 0x00, 0x00, 0x00];
    v.extend_from_slice(&4u16.to_le_bytes());
    v.extend(entry(254, 4, 1));
    v.extend(entry(256, 4, preview.0));
    v.extend(entry(257, 4, preview.1));
    v.extend(entry(0x14A, 4, 62));
    v.extend_from_slice(&0u32.to_le_bytes());
    v.extend_from_slice(&3u16.to_le_bytes());
    v.extend(entry(254, 4, 0));
    v.extend(entry(256, 4, full.0));
    v.extend(entry(257, 4, full.1));
    v.extend_from_slice(&0u32.to_le_bytes());
    v
}

fn tiff_le_with_make(make: &str) -> Vec<u8> {
    let mut s = make.as_bytes().to_vec();
    s.push(0);
    let str_off = 8 + 2 + 12 + 4; // header + count + 1 entry + next
    let mut v = vec![0x49, 0x49, 0x2A, 0x00, 0x08, 0x00, 0x00, 0x00];
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&0x010Fu16.to_le_bytes()); // Make
    v.extend_from_slice(&2u16.to_le_bytes()); // ASCII
    v.extend_from_slice(&(s.len() as u32).to_le_bytes());
    v.extend_from_slice(&(str_off as u32).to_le_bytes());
    v.extend_from_slice(&0u32.to_le_bytes());
    v.extend_from_slice(&s);
    v
}

#[test]
fn dms_magnitude_sums_degree_minute_second() {
    assert!((dms_magnitude(7.0, 30.0, 0.0) - 7.5).abs() < 1e-9);
    assert!((dms_magnitude(110.0, 0.0, 36.0) - 110.01).abs() < 1e-9);
    // Negative components from corrupt writers are absorbed.
    assert_eq!(dms_magnitude(-7.0, 30.0, 0.0), 7.5);
}

#[test]
fn exif_datetime_valid_and_tolerant() {
    let dt = parse_exif_datetime("2026:09:18 07:12:00").expect("valid EXIF date");
    assert_eq!(dt.to_string(), "2026-09-18 07:12:00");
    assert_eq!(parse_exif_datetime(""), None);
    assert_eq!(parse_exif_datetime("not-a-date"), None);
    assert_eq!(parse_exif_datetime("2026-09-18 07:12:00"), None);
}

#[test]
fn jpeg_sof_dimensions() {
    let bytes = jpeg_with_sof(300, 100);
    let dims = read_dimensions(&bytes, ImageFormat::Jpeg).expect("sof");
    assert_eq!((dims.width, dims.height), (300, 100));
}

#[test]
fn jpeg_without_sof_errors() {
    let bytes = vec![0xFF, 0xD8, 0xFF, 0xD9];
    assert!(read_dimensions(&bytes, ImageFormat::Jpeg).is_err());
}

#[test]
fn tiff_ifd_dimensions() {
    let bytes = tiff_le_with_dimensions(640, 480);
    let dims = read_dimensions(&bytes, ImageFormat::Dng).expect("ifd0");
    assert_eq!((dims.width, dims.height), (640, 480));
}

#[test]
fn tiff_dimensions_prefers_full_resolution_subifd_over_preview_ifd0() {
    let dng = tiff_le_with_preview_ifd0((5280, 3956), (256, 171));
    let dims = tiff_dimensions(&dng).expect("dimensions");
    assert_eq!((dims.width, dims.height), (5280, 3956));
}

#[test]
fn tiff_dimensions_keeps_ifd0_when_no_subifd() {
    let dims = tiff_dimensions(&tiff_le_with_dimensions(4000, 3000)).expect("dimensions");
    assert_eq!((dims.width, dims.height), (4000, 3000));
}

#[test]
fn exif_absent_is_default_not_error() {
    let bytes = jpeg_with_sof(10, 10);
    // No EXIF block: the reader reports None, and the composed tags
    // are the defaults the pipeline stores — never an error.
    assert!(read_exif(&bytes).0.is_none());
    let tags = read_exif(&bytes)
        .0
        .map(|exif| from_exif(&exif))
        .unwrap_or_default();
    assert_eq!(tags, RawExifTags::default());
}

#[test]
fn unparseable_exif_block_composes_to_default_not_error() {
    // SOI + APP1 `Exif\0\0` whose TIFF payload is cut off mid-IFD:
    // nothing salvageable, but never an error — the tags compose to
    // the same defaults as an absent tag.
    let mut bytes = vec![
        0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x20, b'E', b'x', b'i', b'f', 0, 0,
    ];
    bytes.extend_from_slice(&[0x49, 0x49, 0x2A, 0x00, 0x08, 0x00, 0x00, 0x00, 0xFF, 0xFF]);
    let tags = read_exif(&bytes)
        .0
        .map(|exif| from_exif(&exif))
        .unwrap_or_default();
    assert_eq!(tags, RawExifTags::default());
}

#[test]
fn stale_gps_pointer_keeps_the_rest_of_the_exif() {
    let mut tiff = tiff_le_with_make("TestCam");
    // IFD0 holds one entry (Make) at offset 8; add a GPS pointer entry
    // far outside the file by rewriting the count and appending it.
    let count_off = 8;
    tiff[count_off] = 2;
    let entry_end = count_off + 2 + 12;
    let mut gps = Vec::new();
    gps.extend_from_slice(&0x8825u16.to_le_bytes());
    gps.extend_from_slice(&4u16.to_le_bytes());
    gps.extend_from_slice(&1u32.to_le_bytes());
    gps.extend_from_slice(&0x00FF_FFFFu32.to_le_bytes());
    tiff.splice(entry_end..entry_end, gps);
    // The inserted entry pushes the out-of-line Make string back 12 bytes.
    tiff[18..22].copy_from_slice(&38u32.to_le_bytes());
    // A stale GPS pointer is not fatal: kamadak's continue_on_error
    // salvages the valid entries and the pipeline keeps their tags.
    let (recovered, warning) = read_exif(&tiff);
    assert_eq!(warning, Some("MALFORMED_EXIF"));
    let tags = recovered.map(|exif| from_exif(&exif)).unwrap_or_default();
    assert_eq!(tags.make.as_deref(), Some("TestCam"));
    assert_eq!(tags.gps_latitude, None);
}

#[test]
fn progressive_jpeg_reports_dimensions() {
    let mut sof = vec![0x08];
    sof.extend_from_slice(&300u16.to_be_bytes());
    sof.extend_from_slice(&400u16.to_be_bytes());
    sof.extend_from_slice(&[0x01, 0x01, 0x11, 0x00]);
    let file = jpeg_with_segments(&[(0xC2, sof)]);
    let dims = jpeg_dimensions(&file).expect("SOF2 dimensions");
    assert_eq!((dims.width, dims.height), (400, 300));
    assert!(!is_sof_marker(0xC4) && !is_sof_marker(0xC8) && !is_sof_marker(0xCC));
}

#[test]
fn exif_reads_make_from_tiff() {
    let bytes = tiff_le_with_make("TestCam");
    let exif = read_exif(&bytes).0.expect("make");
    let tags = from_exif(&exif);
    assert_eq!(tags.make.as_deref(), Some("TestCam"));
}

#[test]
fn merge_folds_date_dimensions_format() {
    let exif = RawExifTags {
        gps_latitude: Some(-7.5),
        gps_longitude: Some(110.0),
        gps_altitude_m: Some(120.0),
        date_time_original_raw: Some("2026:09:18 07:12:00".to_string()),
        make: Some("DJI".to_string()),
        ..RawExifTags::default()
    };
    let meta = merge_tags(
        exif,
        RawXmpTags::default(),
        PixelDimensions {
            width: 4000,
            height: 3000,
        },
        ImageFormat::Jpeg,
    );
    assert_eq!(meta.gps_latitude, Some(-7.5));
    assert_eq!(meta.gps_altitude_m, Some(120.0));
    assert_eq!(meta.width, Some(4000));
    assert_eq!(meta.height, Some(3000));
    assert_eq!(meta.format, Some(ImageFormat::Jpeg));
    assert_eq!(meta.make.as_deref(), Some("DJI"));
    assert_eq!(
        meta.date_time_original.map(|d| d.to_string()),
        Some("2026-09-18 07:12:00".to_string())
    );
}

fn required_metadata() -> ImageMetadata {
    ImageMetadata {
        gps_latitude: Some(-7.5),
        gps_longitude: Some(110.0),
        gps_altitude_m: Some(120.0),
        date_time_original: "2026-09-18T07:12:00".parse().ok(),
        width: Some(4000),
        height: Some(3000),
        ..ImageMetadata::default()
    }
}

#[test]
fn completeness_empty_is_all_missing() {
    let report = describe_completeness(&ImageMetadata::default());
    assert!(report.present.is_empty());
    assert_eq!(report.missing.len(), 33);
    assert!(report.missing.contains(&"gps_latitude".to_string()));
    // Every required field shows up as missing.
    for name in REQUIRED_METADATA_FIELDS {
        assert!(report.missing.contains(&(*name).to_string()));
    }
}

#[test]
fn completeness_buckets_partial() {
    let meta = ImageMetadata {
        gps_latitude: Some(-7.5),
        width: Some(4000),
        ..ImageMetadata::default()
    };
    let report = describe_completeness(&meta);
    assert_eq!(
        report.present,
        vec!["gps_latitude".to_string(), "width".to_string()]
    );
    assert_eq!(report.present.len() + report.missing.len(), 33);
    assert!(report.missing.contains(&"date_time_original".to_string()));
}

#[test]
fn missing_required_empty_when_required_present() {
    // Extra optional fields absent: still counts as complete for import.
    assert!(missing_required_fields(&required_metadata()).is_empty());
}

#[test]
fn every_required_field_is_in_the_presence_table() {
    let table = field_presence(&ImageMetadata::default());
    for name in REQUIRED_METADATA_FIELDS {
        assert!(
            table.iter().any(|(n, _)| n == name),
            "{name} missing from field_presence"
        );
    }
}

#[test]
fn missing_required_lists_only_required_absent() {
    let mut meta = required_metadata();
    meta.date_time_original = None;
    meta.gps_altitude_m = None;
    // A present-but-optional field must not appear in the report.
    meta.make = Some("DJI".to_string());
    assert_eq!(
        missing_required_fields(&meta),
        vec![
            "gps_altitude_m".to_string(),
            "date_time_original".to_string()
        ]
    );
}

#[test]
fn pixel_dimensions_round_trips_through_serde() {
    let dims = PixelDimensions {
        width: 4000,
        height: 3000,
    };
    let json = serde_json::to_string(&dims).expect("serialize");
    let decoded: PixelDimensions = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(dims, decoded);
}

#[test]
fn metadata_completeness_defaults_to_empty() {
    let report = MetadataCompleteness::default();
    assert!(report.present.is_empty());
    assert!(report.missing.is_empty());
}

#[test]
fn raw_exif_tags_default_has_all_none() {
    let tags = RawExifTags::default();
    assert_eq!(tags, RawExifTags::default());
    assert!(tags.gps_latitude.is_none());
    assert!(tags.camera_model_name.is_none());
}

#[test]
fn raw_xmp_tags_default_has_all_none() {
    let tags = RawXmpTags::default();
    assert!(tags.absolute_altitude_m.is_none());
    assert!(tags.gimbal_yaw_degree.is_none());
}

#[test]
fn detect_format_accepts_jpeg() {
    let header = [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
    assert_eq!(
        detect_format(&header, "jpg").expect("jpg"),
        ImageFormat::Jpeg
    );
    assert_eq!(
        detect_format(&header, "jpeg").expect("jpeg"),
        ImageFormat::Jpeg
    );
    // Extension matching is case-insensitive with an optional dot.
    assert_eq!(
        detect_format(&header, ".JPG").expect("dot JPG"),
        ImageFormat::Jpeg
    );
}

#[test]
fn detect_format_accepts_tiff_magic_both_endians() {
    let little = [0x49, 0x49, 0x2A, 0x00, 0x08, 0x00];
    let big = [0x4D, 0x4D, 0x00, 0x2A, 0x00, 0x08];
    assert_eq!(
        detect_format(&little, "dng").expect("little-endian"),
        ImageFormat::Dng
    );
    assert_eq!(
        detect_format(&big, "DNG").expect("big-endian"),
        ImageFormat::Dng
    );
}

#[test]
fn detect_format_rejects_mismatch() {
    let jpeg = [0xFF, 0xD8, 0xFF, 0xE0];
    let tiff = [0x49, 0x49, 0x2A, 0x00];
    assert!(matches!(
        detect_format(&tiff, "jpg"),
        Err(MetadataError::MagicMismatch { .. })
    ));
    assert!(matches!(
        detect_format(&jpeg, "dng"),
        Err(MetadataError::MagicMismatch { .. })
    ));
}

#[test]
fn detect_format_rejects_unsupported_extension() {
    let header = [0xFF, 0xD8, 0xFF, 0xE0];
    for extension in ["png", "tif", "mp4", ""] {
        match detect_format(&header, extension) {
            Err(MetadataError::UnsupportedFormat { extension: got, .. }) => {
                assert_eq!(got, extension)
            }
            other => panic!("{extension:?} should be unsupported, got {other:?}"),
        }
    }
}

const DJI_XMP: &str = concat!(
    "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">",
    "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">",
    "<rdf:Description rdf:about=\"\" ",
    "xmlns:drone-dji=\"http://dji.com/drone-dji/1.0/\" ",
    "drone-dji:AbsoluteAltitude=\"+120.5\" ",
    "drone-dji:RelativeAltitude=\"+45.25\" ",
    "drone-dji:GimbalRollDegree=\"+0.00\" ",
    "drone-dji:GimbalYawDegree=\"+12.50\" ",
    "drone-dji:GimbalPitchDegree=\"-30.00\" ",
    "drone-dji:FlightRollDegree=\"+1.00\" ",
    "drone-dji:FlightYawDegree=\"+12.00\" ",
    "drone-dji:FlightPitchDegree=\"-2.00\" ",
    "drone-dji:FlightXSpeed=\"+0.50\" ",
    "drone-dji:FlightYSpeed=\"-1.25\" ",
    "drone-dji:FlightZSpeed=\"+0.00\"/>",
    "</rdf:RDF></x:xmpmeta>",
);

#[test]
fn parse_xmp_dji_absent_packet_is_default() {
    let tags = parse_xmp_dji(b"\x00\xff not an xmp packet");
    assert_eq!(tags, RawXmpTags::default());
    let adobe = b"<x:xmpmeta><rdf:RDF><rdf:Description/></rdf:RDF></x:xmpmeta>";
    let tags = parse_xmp_dji(adobe);
    assert_eq!(tags, RawXmpTags::default());
}

#[test]
fn parse_xmp_dji_reads_dji_telemetry() {
    let tags = parse_xmp_dji(DJI_XMP.as_bytes());
    assert_eq!(tags.absolute_altitude_m, Some(120.5));
    assert_eq!(tags.relative_altitude_m, Some(45.25));
    assert_eq!(tags.gimbal_roll_degree, Some(0.0));
    assert_eq!(tags.gimbal_yaw_degree, Some(12.5));
    assert_eq!(tags.gimbal_pitch_degree, Some(-30.0));
    assert_eq!(tags.flight_roll_degree, Some(1.0));
    assert_eq!(tags.flight_yaw_degree, Some(12.0));
    assert_eq!(tags.flight_pitch_degree, Some(-2.0));
    assert_eq!(tags.flight_x_speed, Some(0.5));
    assert_eq!(tags.flight_y_speed, Some(-1.25));
    assert_eq!(tags.flight_z_speed, Some(0.0));
}

#[test]
fn parse_xmp_dji_reads_element_form() {
    let packet = "<x:xmpmeta><rdf:RDF><rdf:Description \
        xmlns:drone-dji=\"http://dji.com/drone-dji/1.0/\">\
        <drone-dji:GimbalYawDegree>+16.20</drone-dji:GimbalYawDegree>\
        <drone-dji:AbsoluteAltitude>80.50</drone-dji:AbsoluteAltitude>\
        </rdf:Description></rdf:RDF></x:xmpmeta>";
    let tags = parse_xmp_dji(packet.as_bytes());
    assert_eq!(tags.gimbal_yaw_degree, Some(16.2));
    assert_eq!(tags.absolute_altitude_m, Some(80.5));
}

#[test]
fn parse_xmp_dji_ignores_unknown_attributes() {
    let packet = "<x:xmpmeta><rdf:Description \
        drone-dji:FutureTag=\"99\" \
        drone-dji:GimbalYawDegree=\"+12.50\"/></x:xmpmeta>";
    let tags = parse_xmp_dji(packet.as_bytes());
    assert_eq!(tags.gimbal_yaw_degree, Some(12.5));
}

#[test]
fn parse_xmp_dji_skips_stray_text_outside_the_packet() {
    // A JPEG comment segment carrying unrelated drone-dji text must not
    // be read as telemetry, nor fail the real packet that follows.
    let file = b"comment: stray drone-dji: text, not an attribute\
        <x:xmpmeta>\
        <rdf:Description drone-dji:GimbalYawDegree=\"+12.50\"/>\
        </x:xmpmeta>";
    let tags = parse_xmp_dji(file);
    assert_eq!(tags.gimbal_yaw_degree, Some(12.5));
}

#[test]
fn parse_xmp_dji_unparseable_value_leaves_that_field_unset() {
    let packet = DJI_XMP.replace("+12.50", "n/a  ");
    let tags = parse_xmp_dji(packet.as_bytes());
    assert_eq!(tags.gimbal_yaw_degree, None);
    // Siblings still parse.
    assert_eq!(tags.absolute_altitude_m, Some(120.5));
    assert_eq!(tags.gimbal_roll_degree, Some(0.0));
}

#[test]
fn parse_xmp_dji_rejects_non_finite_numbers() {
    let packet = br#"<x:xmpmeta drone-dji:GimbalYawDegree="nan" drone-dji:GimbalPitchDegree="inf" drone-dji:FlightXSpeed="-infinity" drone-dji:FlightYSpeed="+1.5"/>"#;
    let tags = parse_xmp_dji(packet);
    assert_eq!(tags.gimbal_yaw_degree, None);
    assert_eq!(tags.gimbal_pitch_degree, None);
    assert_eq!(tags.flight_x_speed, None);
    assert_eq!(tags.flight_y_speed, Some(1.5));
}

#[test]
fn parse_xmp_dji_truncated_attribute_does_not_error() {
    // Nothing follows the opening quote: the attribute is skipped, and
    // nothing is read, but no error is raised.
    let truncated = "<x:xmpmeta><rdf:Description \
        drone-dji:AbsoluteAltitude=\"+120.5</x:xmpmeta>";
    let tags = parse_xmp_dji(truncated.as_bytes());
    assert_eq!(tags.absolute_altitude_m, None);
}

#[test]
fn parse_xmp_dji_truncated_element_keeps_earlier_tags() {
    let packet = "<x:xmpmeta><rdf:Description>\
        <drone-dji:GimbalYawDegree>+16.20</drone-dji:GimbalYawDegree>\
        <drone-dji:AbsoluteAltitude>80.5";
    let tags = parse_xmp_dji(packet.as_bytes());
    assert_eq!(tags.gimbal_yaw_degree, Some(16.2));
    assert_eq!(tags.absolute_altitude_m, Some(80.5));
}

#[test]
fn to_plugin_metadata_projects_full_metadata() {
    let metadata = ImageMetadata {
        gps_latitude: Some(-7.5),
        gps_longitude: Some(110.0),
        width: Some(4000),
        height: Some(3000),
        format: Some(ImageFormat::Dng),
        ..ImageMetadata::default()
    };
    let projected = to_plugin_metadata(&metadata, Path::new("/photos/dji_0001.dng"));
    assert_eq!(projected.path, "/photos/dji_0001.dng");
    assert!(projected.has_gps);
    assert_eq!(projected.width, 4000);
    assert_eq!(projected.height, 3000);
    assert_eq!(projected.format, "dng");
}

#[test]
fn to_plugin_metadata_missing_fields_fail_closed() {
    let projected = to_plugin_metadata(&ImageMetadata::default(), Path::new("a.jpg"));
    assert!(!projected.has_gps);
    assert_eq!(projected.width, 0);
    assert_eq!(projected.height, 0);
    assert_eq!(projected.format, "");
    let half = ImageMetadata {
        gps_latitude: Some(-7.5),
        ..ImageMetadata::default()
    };
    assert!(!to_plugin_metadata(&half, Path::new("a.jpg")).has_gps);
}

fn jpeg_sof_no_exif() -> Vec<u8> {
    let mut v = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
    v.extend_from_slice(b"JFIF\0\x01\x01\x00\x00\x01\x00\x01\x00\x00");
    v.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x0B, 0x08]);
    v.extend_from_slice(&300u16.to_be_bytes());
    v.extend_from_slice(&400u16.to_be_bytes());
    v.extend_from_slice(&[0x01, 0x01, 0x11, 0x00, 0xFF, 0xD9]);
    v
}

#[test]
fn extract_metadata_jpeg_without_exif_reads_dimensions() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.jpg");
    std::fs::write(&path, jpeg_sof_no_exif()).expect("write fixture");
    let metadata = extract_metadata(&path).expect("extract");
    assert_eq!(metadata.width, Some(400));
    assert_eq!(metadata.height, Some(300));
    assert_eq!(metadata.format, Some(ImageFormat::Jpeg));
    assert_eq!(metadata.gps_latitude, None);
}

#[test]
fn extract_metadata_reports_real_path_and_extension() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.txt");
    std::fs::write(&path, jpeg_sof_no_exif()).expect("write fixture");
    let err = extract_metadata(&path).unwrap_err();
    match err {
        MetadataError::UnsupportedFormat {
            path: got,
            extension,
        } => {
            assert_eq!(got, path.display().to_string());
            assert_eq!(extension, "txt");
        }
        other => panic!("expected UnsupportedFormat, got {other:?}"),
    }
}

#[test]
fn extract_metadata_dng_reads_tiff_dimensions() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.dng");
    std::fs::write(&path, tiff_le_with_dimensions(400, 300)).expect("write fixture");
    let metadata = extract_metadata(&path).expect("extract");
    assert_eq!(metadata.width, Some(400));
    assert_eq!(metadata.height, Some(300));
    assert_eq!(metadata.format, Some(ImageFormat::Dng));
}

#[test]
fn read_dng_returns_what_extract_metadata_returns() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.dng");
    std::fs::write(&path, tiff_le_with_dimensions(400, 300)).expect("write fixture");
    let read = read_dng(&path).expect("read dng");
    let extracted = extract_metadata(&path).expect("extract");
    assert_eq!(read, extracted);
}

#[test]
fn read_dng_rejects_a_jpeg() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.jpg");
    std::fs::write(&path, jpeg_sof_no_exif()).expect("write fixture");
    match read_dng(&path) {
        Err(MetadataError::UnsupportedFormat {
            path: got,
            extension,
        }) => {
            assert_eq!(got, path.display().to_string());
            assert_eq!(extension, "jpg");
        }
        other => panic!("expected UnsupportedFormat, got {other:?}"),
    }
}

#[test]
fn read_dng_rejects_a_jpeg_without_sof_as_unsupported_not_malformed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.jpg");
    // JPEG magic, but no SOF segment, so a parse-based check would
    // report a malformed file rather than the wrong format.
    std::fs::write(&path, [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x02]).expect("write fixture");
    match read_dng(&path) {
        Err(MetadataError::UnsupportedFormat { extension, .. }) => {
            assert_eq!(extension, "jpg");
        }
        other => panic!("expected UnsupportedFormat, got {other:?}"),
    }
}

#[test]
fn read_dng_reports_magic_mismatch_for_a_dng_without_tiff_magic() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.dng");
    std::fs::write(&path, jpeg_sof_no_exif()).expect("write fixture");
    match read_dng(&path) {
        Err(MetadataError::MagicMismatch { path: got }) => {
            assert_eq!(got, path.display().to_string());
        }
        other => panic!("expected MagicMismatch, got {other:?}"),
    }
}

#[test]
fn read_dng_rejects_a_tiff_extension_as_unsupported() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.tif");
    std::fs::write(&path, tiff_le_with_dimensions(400, 300)).expect("write fixture");
    match read_dng(&path) {
        Err(MetadataError::UnsupportedFormat {
            path: got,
            extension,
        }) => {
            assert_eq!(got, path.display().to_string());
            assert_eq!(extension, "tif");
        }
        other => panic!("expected UnsupportedFormat, got {other:?}"),
    }
}

#[test]
fn read_dng_accepts_an_uppercase_extension() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.DNG");
    std::fs::write(&path, tiff_le_with_dimensions(400, 300)).expect("write fixture");
    let read = read_dng(&path).expect("read dng");
    assert_eq!(read.format, Some(ImageFormat::Dng));
    assert_eq!(read.width, Some(400));
}

#[test]
fn read_dng_missing_file_is_an_io_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("missing.dng");
    match read_dng(&path) {
        Err(MetadataError::Io(_)) => {}
        other => panic!("expected Io, got {other:?}"),
    }
}

fn jpeg_with_segments(segments: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let mut v = vec![0xFF, 0xD8];
    for (code, payload) in segments {
        v.extend_from_slice(&[0xFF, *code]);
        v.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        v.extend_from_slice(payload);
    }
    v
}

fn sof_payload() -> Vec<u8> {
    let mut p = vec![0x08];
    p.extend_from_slice(&300u16.to_be_bytes());
    p.extend_from_slice(&400u16.to_be_bytes());
    p.extend_from_slice(&[0x01, 0x01, 0x11, 0x00]);
    p
}

#[test]
fn read_jpeg_head_stops_after_the_sos_header() {
    let mut file = jpeg_with_segments(&[(0xC0, sof_payload()), (0xDA, vec![0x00, 0x00])]);
    let head_len = file.len();
    file.extend(std::iter::repeat_n(0xAB, 10_000));
    let head = read_jpeg_head(&mut file.as_slice()).expect("read");
    assert_eq!(head.len(), head_len);
    assert_eq!(head, file[..head_len]);
}

#[test]
fn read_jpeg_head_and_jpeg_segments_agree_on_where_metadata_ends() {
    // Padding bytes and standalone markers between segments, then scan
    // data: the head reader must stop exactly where the parser does.
    let mut file = vec![0xFF, 0xD8, 0xFF, 0xFF, 0xD0];
    file.extend_from_slice(&[0xFF, 0xE1, 0x00, 0x04, 0xAA, 0xBB]);
    file.extend_from_slice(&[0xFF, 0x01]);
    file.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x0B]);
    file.extend_from_slice(&sof_payload());
    file.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02]);
    let head_len = file.len();
    file.extend(std::iter::repeat_n(0x5A, 500));

    let head = read_jpeg_head(&mut file.as_slice()).expect("read");
    assert_eq!(head.len(), head_len);
    let from_head: Vec<u8> = jpeg_segments(&head)
        .map(|seg| seg.expect("seg").0)
        .collect();
    let from_file: Vec<u8> = jpeg_segments(&file)
        .map(|seg| seg.expect("seg").0)
        .collect();
    assert_eq!(from_head, vec![0xE1, 0xC0, 0xDA]);
    assert_eq!(from_head, from_file);
}

#[test]
fn read_jpeg_head_keeps_a_truncated_segment_for_the_parser_to_report() {
    let mut file = jpeg_with_segments(&[(0xC0, sof_payload())]);
    file.truncate(file.len() - 3);
    let head = read_jpeg_head(&mut file.as_slice()).expect("read");
    assert_eq!(head, file);
    assert!(jpeg_dimensions(&head).is_err());
}

#[test]
fn extract_metadata_reads_dji_xmp_from_the_xmp_segment() {
    let mut xmp = XMP_APP1_HEADER.to_vec();
    xmp.extend_from_slice(
        b"<x:xmpmeta><rdf:Description drone-dji:GimbalYawDegree=\"-90.5\"/></x:xmpmeta>",
    );
    let file = jpeg_with_segments(&[(0xE1, xmp), (0xC0, sof_payload())]);
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.jpg");
    std::fs::write(&path, file).expect("write fixture");
    let metadata = extract_metadata(&path).expect("extract");
    assert_eq!(metadata.gimbal_yaw_degree, Some(-90.5));
    assert_eq!(metadata.width, Some(400));
}

#[test]
fn xmp_packet_reads_the_dng_xmp_tag() {
    let packet = b"<x:xmpmeta drone-dji:FlightYawDegree=\"7.5\"/>";
    let mut dng = vec![0x49, 0x49, 0x2A, 0x00, 0x08, 0x00, 0x00, 0x00];
    dng.extend_from_slice(&1u16.to_le_bytes());
    dng.extend_from_slice(&0x02BCu16.to_le_bytes());
    dng.extend_from_slice(&1u16.to_le_bytes()); // BYTE
    dng.extend_from_slice(&(packet.len() as u32).to_le_bytes());
    dng.extend_from_slice(&26u32.to_le_bytes()); // after IFD0 + next pointer
    dng.extend_from_slice(&0u32.to_le_bytes());
    dng.extend_from_slice(packet);
    let found = xmp_packet(&dng, ImageFormat::Dng).expect("packet");
    assert_eq!(found, packet);
    assert_eq!(parse_xmp_dji(found).flight_yaw_degree, Some(7.5));
}

#[test]
fn extract_metadata_ignores_dji_text_outside_the_xmp_segment() {
    let comment = b"<x:xmpmeta>drone-dji:GimbalYawDegree=\"12\"</x:xmpmeta>".to_vec();
    let file = jpeg_with_segments(&[(0xFE, comment), (0xC0, sof_payload())]);
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("a.jpg");
    std::fs::write(&path, file).expect("write fixture");
    let metadata = extract_metadata(&path).expect("extract");
    assert_eq!(metadata.gimbal_yaw_degree, None);
}

#[test]
fn extract_metadata_missing_file_is_io_error() {
    let err = extract_metadata(Path::new("/nonexistent-dir-xyz/photo.jpg")).unwrap_err();
    assert!(matches!(err, MetadataError::Io(_)));
}

#[test]
fn rational_to_f64_converts_and_rejects_zero_denominator() {
    assert_eq!(rational_to_f64(3, 2), Some(1.5));
    assert_eq!(rational_to_f64(1, 0), None);
    assert_eq!(rational_to_f64(0, 0), None);
}

#[test]
fn clean_string_takes_the_first_non_empty_ascii_element() {
    // Padded make: "DJI\0\0\0" — kamadak splits it into elements.
    let values: Vec<Vec<u8>> = vec![b"DJI".to_vec(), Vec::new(), Vec::new()];
    assert_eq!(clean_string(&values), Some("DJI".to_string()));
    assert_eq!(clean_string(&[b"   ".to_vec()]), None);
    assert_eq!(clean_string(&[]), None);
}

#[test]
fn apply_hemisphere_signs_south_west_and_keeps_unknown_positive() {
    assert_eq!(apply_hemisphere(7.5, Some("N")), Some(7.5));
    assert_eq!(apply_hemisphere(7.5, Some("S")), Some(-7.5));
    assert_eq!(apply_hemisphere(110.01, Some("w")), Some(-110.01));
    assert_eq!(apply_hemisphere(110.01, Some("?")), Some(110.01));
    assert_eq!(apply_hemisphere(110.01, None), None);
}

#[test]
fn altitude_signed_negates_only_for_reference_one() {
    assert_eq!(altitude_signed(120.0, Some(1)), -120.0);
    assert_eq!(altitude_signed(120.0, Some(0)), 120.0);
    assert_eq!(altitude_signed(120.0, None), 120.0);
}

#[test]
fn parse_ifd_reads_little_and_big_endian_entries() {
    let tiff = tiff_le_with_dimensions(4000, 3000);
    let entries = parse_ifd(&tiff, TiffEndian::Little, 8).expect("valid LE IFD");
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].tag, 256);
    assert_eq!(entries[0].typ, 4);
    assert_eq!(entries[0].count, 1);
    assert_eq!(entries[0].val_u32, 4000);
    assert_eq!(entries[0].val_bytes, 4000u32.to_le_bytes());
    assert_eq!(entries[1].tag, 257);
    assert_eq!(entries[1].val_u32, 3000);

    let be_ifd: Vec<u8> = [
        1u16.to_be_bytes().as_slice(),
        &256u16.to_be_bytes(),
        &4u16.to_be_bytes(),
        &1u32.to_be_bytes(),
        &1920u32.to_be_bytes(),
    ]
    .concat();
    let be_entries = parse_ifd(&be_ifd, TiffEndian::Big, 0).expect("valid BE IFD");
    assert_eq!(be_entries.len(), 1);
    assert_eq!(be_entries[0].tag, 256);
    assert_eq!(be_entries[0].val_u32, 1920);
    assert_eq!(be_entries[0].val_bytes, 1920u32.to_be_bytes());
}

#[test]
fn parse_ifd_handles_empty_and_truncated_buffers() {
    let empty_ifd = 0u16.to_le_bytes();
    assert!(parse_ifd(&empty_ifd, TiffEndian::Little, 0)
        .expect("zero-entry IFD")
        .is_empty());

    // Header claims 2 entries (24 bytes) but buffer only holds 12 bytes after count.
    let truncated = [2u16.to_le_bytes().as_slice(), &[0u8; 12]].concat();
    assert!(matches!(
        parse_ifd(&truncated, TiffEndian::Little, 0),
        Err(MetadataError::MalformedExif(_))
    ));

    // Offset overflow and out-of-bounds offset both return MalformedExif.
    assert!(matches!(
        parse_ifd(&empty_ifd, TiffEndian::Little, usize::MAX),
        Err(MetadataError::MalformedExif(_))
    ));
    assert!(matches!(
        parse_ifd(&[0u8; 1], TiffEndian::Little, 0),
        Err(MetadataError::MalformedExif(_))
    ));
}
