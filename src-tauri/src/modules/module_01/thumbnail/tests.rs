use super::*;

/// A JPEG of the given size, flat enough to compress cheaply.
fn jpeg(width: u32, height: u32) -> Vec<u8> {
    let source = image::RgbImage::from_pixel(width, height, image::Rgb([120, 90, 60]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(source)
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Jpeg)
        .expect("encode jpeg");
    bytes
}

/// A JPEG whose EXIF block carries `thumbnail` in the thumbnail slot.
///
/// The container holds no image data of its own: a thumbnail that comes
/// back from it can only have come from the EXIF segment.
fn jpeg_with_exif_thumbnail(thumbnail: &[u8]) -> Vec<u8> {
    let mut tiff = Vec::new();
    let mut writer = exif::experimental::Writer::new();
    // The writer refuses an empty IFD0, so it carries one real field.
    let description = exif::Field {
        tag: Tag::ImageDescription,
        ifd_num: In::PRIMARY,
        value: exif::Value::Ascii(vec![b"fixture".to_vec()]),
    };
    writer.push_field(&description);
    writer.set_jpeg(thumbnail, exif::In::THUMBNAIL);
    writer
        .write(&mut Cursor::new(&mut tiff), false)
        .expect("write exif");

    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
    let payload = 2 + 6 + tiff.len();
    jpeg.extend_from_slice(&(payload as u16).to_be_bytes());
    jpeg.extend_from_slice(b"Exif\0\0");
    jpeg.extend_from_slice(&tiff);
    jpeg.extend_from_slice(&[0xFF, 0xD9]);
    jpeg
}

/// A little-endian TIFF (DNG) with the JPEG-interchange tags on IFD0
/// pointing at `blob`, which is where `read_dng_preview` looks third.
fn dng_with_preview(blob: &[u8]) -> Vec<u8> {
    let blob_offset = 38u32; // header (8) + IFD0 (2 + 2*12 + 4)
    let mut tiff = vec![0x49, 0x49, 0x2A, 0x00];
    tiff.extend_from_slice(&8u32.to_le_bytes());
    tiff.extend_from_slice(&2u16.to_le_bytes());
    // JPEGInterchangeFormat (513), LONG, count 1
    tiff.extend_from_slice(&513u16.to_le_bytes());
    tiff.extend_from_slice(&4u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&blob_offset.to_le_bytes());
    // JPEGInterchangeFormatLength (514), LONG, count 1
    tiff.extend_from_slice(&514u16.to_le_bytes());
    tiff.extend_from_slice(&4u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&(blob.len() as u32).to_le_bytes());
    tiff.extend_from_slice(&0u32.to_le_bytes()); // no next IFD
    tiff.extend_from_slice(blob);
    tiff
}

/// Decodes a JPEG so a test can assert its dimensions.
fn dimensions(bytes: &[u8]) -> (u32, u32) {
    let decoded = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .expect("guess format")
        .decode()
        .expect("decode");
    (decoded.width(), decoded.height())
}

#[test]
fn decoded_thumbnail_is_not_published_after_source_removal() {
    let root = tempfile::tempdir().expect("temp directory");
    let source = root.path().join("source.jpg");
    let cache = root.path().join("cache");
    std::fs::write(&source, b"source bytes").expect("source");
    let key = thumbnail_cache_key(&source).expect("cache key");
    std::fs::remove_file(&source).expect("remove source");
    publish_thumbnail(&source, &key, &cache, b"decoded thumbnail");
    assert!(!cache.join(format!("{key}.jpg")).exists());
}

#[test]
fn thumbnail_reuses_an_embedded_exif_thumbnail_without_decoding() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cache = tempfile::tempdir().expect("cache");
    let embedded = jpeg(160, 120);
    let path = dir.path().join("a.jpg");
    std::fs::write(&path, jpeg_with_exif_thumbnail(&embedded)).expect("write");

    let thumb = thumbnail_jpeg(&path, cache.path()).expect("thumbnail");
    // Byte-identical to the embedded JPEG: nothing was decoded or re-encoded.
    assert_eq!(thumb, embedded);
}

/// A 160×120 JPEG like a DJI EXIF thumbnail: a lit 160×90 picture with
/// black bands above and below it.
fn letterboxed_jpeg() -> Vec<u8> {
    let source = image::RgbImage::from_fn(160, 120, |_, y| {
        if (15..105).contains(&y) {
            image::Rgb([120, 150, 90])
        } else {
            image::Rgb([0, 0, 0])
        }
    });
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(source)
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Jpeg)
        .expect("encode jpeg");
    bytes
}

/// A real `frame` JPEG with an EXIF block carrying `thumbnail`.
fn frame_with_exif_thumbnail(frame: &[u8], thumbnail: &[u8]) -> Vec<u8> {
    let container = jpeg_with_exif_thumbnail(thumbnail);
    // SOI + APP1 of the container, then everything after the frame's SOI.
    let mut out = container[..container.len() - 2].to_vec();
    out.extend_from_slice(&frame[2..]);
    out
}

#[test]
fn thumbnail_skips_a_letterboxed_exif_thumbnail() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cache = tempfile::tempdir().expect("cache");
    let embedded = letterboxed_jpeg();
    let path = dir.path().join("dji.jpg");
    std::fs::write(&path, frame_with_exif_thumbnail(&jpeg(320, 240), &embedded)).expect("write");

    let thumb = thumbnail_jpeg(&path, cache.path()).expect("thumbnail");
    assert_ne!(thumb, embedded, "the banded EXIF thumbnail is not reused");
    assert_eq!(dimensions(&thumb), (THUMB_LONG_EDGE, 120));
    let luma = image::load_from_memory(&thumb).expect("decode").to_luma8();
    assert!(luma.get_pixel(80, 2).0[0] > 40, "no black band at the top");
}

#[test]
fn letterbox_check_needs_bands_on_both_sides_and_a_lit_picture() {
    let lit = image::GrayImage::from_pixel(160, 120, image::Luma([100]));
    assert!(!has_letterbox_bands(&lit));

    let banded = image::GrayImage::from_fn(160, 120, |_, y| {
        image::Luma([if (15..105).contains(&y) { 100 } else { 0 }])
    });
    assert!(has_letterbox_bands(&banded));

    let pillarboxed = image::GrayImage::from_fn(160, 120, |x, _| {
        image::Luma([if (20..140).contains(&x) { 100 } else { 0 }])
    });
    assert!(has_letterbox_bands(&pillarboxed));

    // Only the top is dark (a shadow, say): not a letterbox.
    let top_only =
        image::GrayImage::from_fn(160, 120, |_, y| image::Luma([if y < 15 { 0 } else { 100 }]));
    assert!(!has_letterbox_bands(&top_only));

    // A night photo is dark everywhere: not a letterbox either.
    let dark = image::GrayImage::from_pixel(160, 120, image::Luma([5]));
    assert!(!has_letterbox_bands(&dark));
}

#[test]
fn thumbnail_shrinks_a_jpeg_without_an_exif_thumbnail() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cache = tempfile::tempdir().expect("cache");
    let path = dir.path().join("a.jpg");
    std::fs::write(&path, jpeg(320, 240)).expect("write");

    let thumb = thumbnail_jpeg(&path, cache.path()).expect("thumbnail");
    assert_eq!(dimensions(&thumb), (THUMB_LONG_EDGE, 120));
}

#[test]
fn thumbnail_second_call_reads_the_cache() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cache = tempfile::tempdir().expect("cache");
    let path = dir.path().join("a.jpg");
    std::fs::write(&path, jpeg(320, 240)).expect("write");

    thumbnail_jpeg(&path, cache.path()).expect("first");
    let cached: Vec<_> = std::fs::read_dir(cache.path())
        .expect("cache dir")
        .flatten()
        .map(|entry| entry.path())
        .collect();
    assert_eq!(cached.len(), 1, "one cache file per source file");
    std::fs::write(&cached[0], b"served-from-cache").expect("overwrite cache");

    let second = thumbnail_jpeg(&path, cache.path()).expect("second");
    assert_eq!(second, b"served-from-cache");
}

#[test]
fn thumbnail_shrinks_a_dng_embedded_preview() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cache = tempfile::tempdir().expect("cache");
    let path = dir.path().join("a.dng");
    let preview = jpeg(320, 240);
    std::fs::write(&path, dng_with_preview(&preview)).expect("write");

    let thumb = thumbnail_jpeg(&path, cache.path()).expect("thumbnail");
    assert_ne!(thumb, preview, "the raw embedded preview is not returned");
    assert_eq!(dimensions(&thumb), (THUMB_LONG_EDGE, 120));
}

#[test]
fn warm_thumbnail_writes_the_cache_without_failing_on_a_missing_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let cache = tempfile::tempdir().expect("cache");
    let path = dir.path().join("a.jpg");
    std::fs::write(&path, jpeg(320, 240)).expect("write");

    warm_thumbnail(&path, cache.path());
    assert_eq!(
        std::fs::read_dir(cache.path()).expect("cache dir").count(),
        1,
        "the warm-up wrote the cache entry"
    );

    // A missing source is swallowed, not propagated.
    warm_thumbnail(&dir.path().join("gone.jpg"), cache.path());
}
