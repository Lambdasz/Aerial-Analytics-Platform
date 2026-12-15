use std::io;

use super::publish::*;
use super::scan::*;
use super::trash::*;
use super::*;
use crate::models::session::SessionStatus;
use crate::modules::module_01::flight_session::{get_images_by_session, init_schema, insert_image};
use crate::modules::module_01::test_support::{
    delete_image_row, file_db, finalize_session, seed_project, seed_session, store_for,
};
use crate::modules::module_01::{blur_detection, metadata_extractor::extract_metadata};

/// Minimal little-endian TIFF with ImageWidth/ImageLength, enough for
/// `read_dng` to report dimensions without decoding pixels.
fn tiff_with_dimensions(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&[0x49, 0x49, 0x2A, 0x00]);
    bytes.extend_from_slice(&8u32.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    for (tag, value) in [(256u16, width), (257u16, height)] {
        bytes.extend_from_slice(&tag.to_le_bytes());
        bytes.extend_from_slice(&4u16.to_le_bytes()); // LONG
        bytes.extend_from_slice(&1u32.to_le_bytes()); // count
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&0u32.to_le_bytes()); // next IFD
    bytes
}

fn write_jpeg(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    let image = image::RgbImage::from_fn(8, 8, |x, y| {
        image::Rgb([(x * 30) as u8, (y * 30) as u8, 64])
    });
    let file = std::fs::File::create(&path).expect("create jpeg");
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 90);
    encoder.encode_image(&image).expect("encode synthetic jpeg");
    path
}

/// A synthetic JPEG whose long edge is `size` pixels, for tests that
/// need to clear (or deliberately stay under) the blur-scoring cap.
fn write_jpeg_sized(dir: &Path, name: &str, size: u32) -> PathBuf {
    let path = dir.join(name);
    let image = image::RgbImage::from_fn(size, size, |x, y| {
        image::Rgb([(x % 256) as u8, (y % 256) as u8, 64])
    });
    let file = std::fs::File::create(&path).expect("create jpeg");
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 90);
    encoder.encode_image(&image).expect("encode synthetic jpeg");
    path
}

fn write_jpeg_seeded(dir: &Path, name: &str, seed: u8) -> PathBuf {
    let path = dir.join(name);
    let image = image::RgbImage::from_fn(8, 8, |x, y| {
        image::Rgb([seed.wrapping_add((x * 3) as u8), (y * 5) as u8, 64])
    });
    let file = std::fs::File::create(&path).expect("create jpeg");
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 90);
    encoder.encode_image(&image).expect("encode synthetic jpeg");
    path
}

fn image_row(session_id: Uuid, file_path: &str, hash: &str) -> Image {
    Image {
        id: Uuid::new_v4(),
        session_id,
        file_path: file_path.to_string(),
        location_lat: None,
        location_lon: None,
        captured_at: None,
        gps_altitude_m: None,
        width: None,
        height: None,
        format: Some("jpeg".to_string()),
        make: None,
        camera_model: None,
        source_path: None,
        content_hash: Some(hash.to_string()),
        file_size: None,
        raw_sibling_id: None,
        analysis_ready: Some(true),
        blur_score: None,
        is_blurry: None,
        heading_deg: None,
        exposure_status: None,
        focal_length_mm: None,
        focal_length_35mm: None,
        relative_altitude_m: None,
        gsd_m: None,
        gsd_source: None,
        footprint_bounds: None,
    }
}

fn write_dng(dir: &Path, name: &str, width: u32, height: u32) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, tiff_with_dimensions(width, height)).expect("write synthetic dng");
    path
}

/// A high-frequency checkerboard JPEG, `size` pixels square — scores as
/// sharp. `phase` shifts the tile pattern, so otherwise-identical
/// checkerboards get distinct file bytes (and therefore distinct
/// content hashes) instead of colliding as duplicates on re-import.
fn write_checkerboard_jpeg_phased(dir: &Path, name: &str, size: u32, phase: u32) -> PathBuf {
    let path = dir.join(name);
    let image = image::RgbImage::from_fn(size, size, |x, y| {
        let v = if ((x + phase) / 4 + y / 4).is_multiple_of(2) {
            0u8
        } else {
            255u8
        };
        image::Rgb([v, v, v])
    });
    let file = std::fs::File::create(&path).expect("create jpeg");
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 90);
    encoder.encode_image(&image).expect("encode synthetic jpeg");
    path
}

/// [`write_checkerboard_jpeg_phased`] with no phase shift.
fn write_checkerboard_jpeg(dir: &Path, name: &str, size: u32) -> PathBuf {
    write_checkerboard_jpeg_phased(dir, name, size, 0)
}

/// A flat, single-colour JPEG, `size` pixels square — zero Laplacian
/// response everywhere, so it scores as blurry relative to any textured
/// sibling.
fn write_flat_jpeg(dir: &Path, name: &str, size: u32) -> PathBuf {
    let path = dir.join(name);
    let image = image::RgbImage::from_pixel(size, size, image::Rgb([128, 128, 128]));
    let file = std::fs::File::create(&path).expect("create jpeg");
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(file, 90);
    encoder.encode_image(&image).expect("encode synthetic jpeg");
    path
}

/// Encodes `image` as JPEG bytes in memory (no file), for embedding as a
/// DNG's preview.
fn encode_jpeg_bytes(image: &image::RgbImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90);
    encoder.encode_image(image).expect("encode preview jpeg");
    bytes
}

/// A minimal single-IFD TIFF/DNG whose `PreviewImageStart`/
/// `PreviewImageLength` tags (50981/50982) point at a real, decodable
/// embedded JPEG — unlike [`tiff_with_dimensions`]/[`write_dng`] above,
/// which carry no preview at all, this is enough for
/// `dng_preview::read_dng_preview` to locate the bytes *and* for
/// `image::load_from_memory` to decode them.
fn write_dng_with_jpeg_preview(dir: &Path, name: &str, jpeg: &[u8]) -> PathBuf {
    const PREVIEW_IMAGE_START: u16 = 50981;
    const PREVIEW_IMAGE_LENGTH: u16 = 50982;
    let path = dir.join(name);

    let header_len = 8u32;
    let entry_count = 2u16;
    let ifd_len = 2 + u32::from(entry_count) * 12 + 4;
    let jpeg_offset = header_len + ifd_len;

    let mut bytes = Vec::new();
    bytes.extend_from_slice(&[0x49, 0x49, 0x2A, 0x00]); // "II", TIFF magic 42
    bytes.extend_from_slice(&header_len.to_le_bytes()); // IFD0 offset
    bytes.extend_from_slice(&entry_count.to_le_bytes());
    // PreviewImageStart: LONG, count 1, value = jpeg_offset
    bytes.extend_from_slice(&PREVIEW_IMAGE_START.to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&jpeg_offset.to_le_bytes());
    // PreviewImageLength: LONG, count 1, value = jpeg.len()
    bytes.extend_from_slice(&PREVIEW_IMAGE_LENGTH.to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(jpeg.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes()); // next IFD offset: none
    bytes.extend_from_slice(jpeg);

    fs::write(&path, &bytes).expect("write dng with preview");
    path
}

/// `run_import` with the store opened on the same test database.
fn run_import(
    db: &Mutex<Connection>,
    library_root: &Path,
    session_id: Uuid,
    sources: &[String],
    from_folder: bool,
    on_progress: impl FnMut(usize, usize, &str),
) -> Result<ImportReport, ImportFailure> {
    let store = store_for(&db.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    super::run_import(
        db,
        &store,
        library_root,
        session_id,
        sources,
        from_folder,
        on_progress,
    )
}

fn test_db() -> Mutex<Connection> {
    let conn = file_db();
    init_schema(&conn).expect("schema");
    Mutex::new(conn)
}

fn session(db: &Mutex<Connection>) -> Uuid {
    let conn = db.lock().expect("db lock");
    seed_session(
        &conn,
        seed_project(&conn, "Test Project".to_string(), None)
            .expect("project")
            .id,
        Some("Session".to_string()),
    )
    .expect("session")
    .id
}

/// Runs the deferred blur scoring to completion, as the background task
/// does after an import.
fn score_all(db: &Mutex<Connection>, session_id: Uuid) -> super::super::blur_task::BlurSummary {
    let store = store_for(&db.lock().expect("db lock"));
    super::super::blur_task::score_pending(
        db,
        &store,
        session_id,
        &std::sync::atomic::AtomicBool::new(false),
        |_| {},
    )
    .expect("blur scoring")
}

fn queued_count(db: &Mutex<Connection>) -> i64 {
    db.lock()
        .expect("db lock")
        .query_row("SELECT COUNT(*) FROM blur_queue", [], |row| row.get(0))
        .expect("count queue")
}

fn sources(paths: &[PathBuf]) -> Vec<String> {
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect()
}

#[test]
fn copies_into_library_and_survives_source_removal() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let source = write_jpeg(source_dir.path(), "DJI_0001.JPG");

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(std::slice::from_ref(&source)),
        false,
        |_, _, _| {},
    )
    .expect("import");

    assert_eq!(report.imported_image_ids.len(), 1);
    assert!(report.rejected.is_empty(), "{:?}", report.rejected);
    let conn = db.lock().expect("db lock");
    let images = get_images_by_session(&conn, session_id).expect("images");
    assert_eq!(images.len(), 1);
    let stored = &images[0];
    assert_eq!(stored.id.to_string(), report.imported_image_ids[0]);
    assert!(stored.file_path.starts_with(
        fs::canonicalize(library.path())
            .expect("canonical library")
            .to_string_lossy()
            .as_ref()
    ));
    assert!(stored.file_path.ends_with("DJI_0001.JPG"));
    assert_eq!(
        stored.source_path.as_deref(),
        Some(source.to_str().unwrap())
    );
    assert!(stored.content_hash.is_some());
    assert!(stored.analysis_ready == Some(true));
    assert!(std::path::Path::new(&stored.file_path).is_file());

    // The whole point: the original can disappear.
    fs::remove_dir_all(source_dir.path()).expect("remove source");
    assert!(extract_metadata(std::path::Path::new(&stored.file_path)).is_ok());
}

#[test]
fn import_persists_a_blur_score() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    // At the scoring cap's long edge, so it clears meets_scoring_size
    // and is actually scored (not left unscored for being too small).
    let source = write_jpeg_sized(
        source_dir.path(),
        "DJI_0001.JPG",
        blur_detection::BLUR_SCORE_LONG_EDGE_PX,
    );

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(std::slice::from_ref(&source)),
        false,
        |_, _, _| {},
    )
    .expect("import");
    assert_eq!(report.imported_image_ids.len(), 1);

    score_all(&db, session_id);

    let conn = db.lock().expect("db lock");
    let images = get_images_by_session(&conn, session_id).expect("images");
    assert_eq!(images.len(), 1);
    assert!(
        images[0].blur_score.is_some(),
        "a decodable JPEG at or above the scoring cap should get a blur score"
    );
}

#[test]
fn small_source_image_is_not_scored_to_avoid_upscaling() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    // write_jpeg's 8x8 source is far below the scoring cap.
    let source = write_jpeg(source_dir.path(), "DJI_0002.JPG");

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(std::slice::from_ref(&source)),
        false,
        |_, _, _| {},
    )
    .expect("import");
    assert_eq!(report.imported_image_ids.len(), 1);

    score_all(&db, session_id);

    let conn = db.lock().expect("db lock");
    let images = get_images_by_session(&conn, session_id).expect("images");
    assert_eq!(images.len(), 1);
    assert!(
        images[0].blur_score.is_none(),
        "upscaling a tiny source would score it falsely blurry"
    );
}

#[test]
fn session_import_flags_one_clear_outlier_among_sharp_images() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);

    let mut source_paths: Vec<PathBuf> = (0..5)
        .map(|n| {
            write_checkerboard_jpeg_phased(
                source_dir.path(),
                &format!("sharp{n}.jpg"),
                blur_detection::BLUR_SCORE_LONG_EDGE_PX,
                n,
            )
        })
        .collect();
    source_paths.push(write_flat_jpeg(
        source_dir.path(),
        "blurry.jpg",
        blur_detection::BLUR_SCORE_LONG_EDGE_PX,
    ));

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&source_paths),
        false,
        |_, _, _| {},
    )
    .expect("import");
    assert_eq!(report.imported_image_ids.len(), 6);

    score_all(&db, session_id);

    let conn = db.lock().expect("db lock");
    let images = get_images_by_session(&conn, session_id).expect("images");
    assert_eq!(images.len(), 6);

    let blurry = images
        .iter()
        .find(|img| img.file_path.ends_with("blurry.jpg"))
        .expect("blurry row");
    assert_eq!(
        blurry.is_blurry,
        Some(true),
        "a flat image among sharp checkerboards is a clear relative outlier: {blurry:?}"
    );
    for sharp in images
        .iter()
        .filter(|img| !img.file_path.ends_with("blurry.jpg"))
    {
        assert_eq!(
            sharp.is_blurry,
            Some(false),
            "a sharp checkerboard among its own kind should not be flagged: {sharp:?}"
        );
    }
}

#[test]
fn pair_import_scores_both_the_jpeg_and_the_dng_preview() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);

    write_checkerboard_jpeg(
        source_dir.path(),
        "DJI_0001.JPG",
        blur_detection::BLUR_SCORE_LONG_EDGE_PX,
    );
    let preview = encode_jpeg_bytes(&image::RgbImage::from_fn(
        blur_detection::BLUR_SCORE_LONG_EDGE_PX,
        blur_detection::BLUR_SCORE_LONG_EDGE_PX,
        |x, y| {
            let v = if (x / 4 + y / 4).is_multiple_of(2) {
                0u8
            } else {
                255u8
            };
            image::Rgb([v, v, v])
        },
    ));
    write_dng_with_jpeg_preview(source_dir.path(), "DJI_0001.DNG", &preview);

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("pair import");
    assert_eq!(report.imported_image_ids.len(), 2, "{report:?}");

    score_all(&db, session_id);

    let conn = db.lock().expect("db lock");
    let images = get_images_by_session(&conn, session_id).expect("images");
    let jpeg_row = images
        .iter()
        .find(|img| img.file_path.ends_with(".JPG"))
        .expect("jpeg row");
    let dng_row = images
        .iter()
        .find(|img| img.file_path.ends_with(".DNG"))
        .expect("dng row");
    assert!(
        jpeg_row.blur_score.is_some(),
        "the jpeg half should be scored: {jpeg_row:?}"
    );
    assert_eq!(
        dng_row.blur_score, jpeg_row.blur_score,
        "a paired dng is never scored independently; its score is copied from its jpeg: {dng_row:?}"
    );
    assert_eq!(
        dng_row.is_blurry, jpeg_row.is_blurry,
        "a paired dng mirrors its jpeg's flag rather than being classified on its own score"
    );
}

#[test]
fn pair_import_does_not_queue_the_paired_dng_for_independent_scoring() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);

    write_checkerboard_jpeg(
        source_dir.path(),
        "DJI_0001.JPG",
        blur_detection::BLUR_SCORE_LONG_EDGE_PX,
    );
    let preview = encode_jpeg_bytes(&image::RgbImage::from_fn(
        blur_detection::BLUR_SCORE_LONG_EDGE_PX,
        blur_detection::BLUR_SCORE_LONG_EDGE_PX,
        |x, y| {
            let v = if (x / 4 + y / 4).is_multiple_of(2) {
                0u8
            } else {
                255u8
            };
            image::Rgb([v, v, v])
        },
    ));
    write_dng_with_jpeg_preview(source_dir.path(), "DJI_0001.DNG", &preview);

    run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("pair import");

    let conn = db.lock().expect("db lock");
    let images = get_images_by_session(&conn, session_id).expect("images");
    let jpeg_id = images
        .iter()
        .find(|img| img.file_path.ends_with(".JPG"))
        .expect("jpeg row")
        .id;
    let dng_id = images
        .iter()
        .find(|img| img.file_path.ends_with(".DNG"))
        .expect("dng row")
        .id;
    assert!(
        super::super::blur_queue::is_queued(&conn, jpeg_id).expect("jpeg queued check"),
        "the jpeg half is the only one that needs decoding"
    );
    assert!(
        !super::super::blur_queue::is_queued(&conn, dng_id).expect("dng queued check"),
        "a paired dng must not be queued for an independent, redundant decode"
    );
}

#[test]
fn standalone_dng_import_does_not_queue_it_for_scoring() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let source = write_dng(source_dir.path(), "DJI_0004.DNG", 4000, 3000);

    run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[source]),
        false,
        |_, _, _| {},
    )
    .expect("import");

    let conn = db.lock().expect("db lock");
    let images = get_images_by_session(&conn, session_id).expect("images");
    assert_eq!(images.len(), 1);
    assert!(
        !super::super::blur_queue::is_queued(&conn, images[0].id).expect("dng queued check"),
        "a standalone dng's score is never used by reclassify_session_blur, \
         so decoding it would just be thrown away"
    );
}

#[test]
fn import_defers_blur_scoring_and_queues_every_image() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let paths: Vec<PathBuf> = (0..3)
        .map(|n| {
            write_checkerboard_jpeg_phased(
                source_dir.path(),
                &format!("img{n}.jpg"),
                blur_detection::BLUR_SCORE_LONG_EDGE_PX,
                n,
            )
        })
        .collect();

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&paths),
        false,
        |_, _, _| {},
    )
    .expect("import");
    assert_eq!(report.imported_image_ids.len(), 3);

    {
        let conn = db.lock().expect("db lock");
        let images = get_images_by_session(&conn, session_id).expect("images");
        assert!(
            images.iter().all(|img| img.blur_score.is_none()),
            "import must not score inline"
        );
    }
    assert_eq!(queued_count(&db), 3, "every imported row is queued");

    let summary = score_all(&db, session_id);
    assert_eq!((summary.done, summary.total), (3, 3));
    assert!(!summary.cancelled);
    assert_eq!(queued_count(&db), 0, "the queue is drained");
    let conn = db.lock().expect("db lock");
    let images = get_images_by_session(&conn, session_id).expect("images");
    assert!(images.iter().all(|img| img.blur_score.is_some()));
}

#[test]
fn a_cancelled_run_scores_nothing_and_keeps_the_queue() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let source = write_jpeg_sized(
        source_dir.path(),
        "DJI_0001.JPG",
        blur_detection::BLUR_SCORE_LONG_EDGE_PX,
    );
    run_import(
        &db,
        library.path(),
        session_id,
        &sources(std::slice::from_ref(&source)),
        false,
        |_, _, _| {},
    )
    .expect("import");

    let store = store_for(&db.lock().expect("db lock"));
    let summary = super::super::blur_task::score_pending(
        &db,
        &store,
        session_id,
        &std::sync::atomic::AtomicBool::new(true),
        |_| {},
    )
    .expect("cancelled run");
    assert!(summary.cancelled);
    assert_eq!(summary.done, 0);
    assert_eq!(queued_count(&db), 1, "unfinished work stays queued");

    // The next run (for example after a restart) finishes it.
    let resumed = score_all(&db, session_id);
    assert_eq!((resumed.done, resumed.cancelled), (1, false));
    assert_eq!(queued_count(&db), 0);
}

#[test]
fn an_unscorable_image_is_dequeued_and_counted() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    // 8x8: below the scoring cap, so it can never be scored.
    let source = write_jpeg(source_dir.path(), "tiny.jpg");
    run_import(
        &db,
        library.path(),
        session_id,
        &sources(std::slice::from_ref(&source)),
        false,
        |_, _, _| {},
    )
    .expect("import");

    let summary = score_all(&db, session_id);
    assert_eq!((summary.done, summary.unscorable), (1, 1));
    assert_eq!(queued_count(&db), 0, "unscorable is final, not retried");
    let again = score_all(&db, session_id);
    assert_eq!(again.total, 0, "nothing is left to retry");
}

#[test]
fn a_panicking_scorer_counts_as_unscorable_and_does_not_end_the_run() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let paths = [
        write_checkerboard_jpeg_phased(
            source_dir.path(),
            "good.jpg",
            blur_detection::BLUR_SCORE_LONG_EDGE_PX,
            0,
        ),
        write_checkerboard_jpeg_phased(
            source_dir.path(),
            "bad.jpg",
            blur_detection::BLUR_SCORE_LONG_EDGE_PX,
            1,
        ),
    ];
    run_import(
        &db,
        library.path(),
        session_id,
        &sources(&paths),
        false,
        |_, _, _| {},
    )
    .expect("import");

    // A decoder bug on one malformed file must not unwind out of the run
    // (that would leave the caller's task "running" forever).
    let store = store_for(&db.lock().expect("db lock"));
    let summary = super::super::blur_task::score_pending_with(
        &db,
        &store,
        session_id,
        &std::sync::atomic::AtomicBool::new(false),
        &|path| {
            if path.file_name().is_some_and(|name| name == "bad.jpg") {
                panic!("simulated decoder bug");
            }
            super::super::blur_detection::ImageScores {
                blur: Some(1.0),
                exposure: None,
            }
        },
        |_| {},
    )
    .expect("the run survives a panicking scorer");
    assert_eq!((summary.done, summary.unscorable), (2, 1));
    assert_eq!(
        queued_count(&db),
        0,
        "the panicked image is dequeued, not retried"
    );
}

#[test]
fn a_queue_row_that_can_never_be_scored_is_dequeued_not_left_pending() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let source = write_jpeg(source_dir.path(), "DJI_0004.JPG");
    run_import(
        &db,
        library.path(),
        session_id,
        &sources(std::slice::from_ref(&source)),
        false,
        |_, _, _| {},
    )
    .expect("import");
    {
        let conn = db.lock().expect("db lock");
        conn.execute("UPDATE image SET format = 'bmp'", [])
            .expect("corrupt the format");
        let work =
            super::super::blur_queue::pending_for_session(&conn, session_id).expect("work list");
        assert!(work.is_empty(), "an unknown format cannot be scored");
        super::super::blur_queue::prune_unscorable_for_session(&conn, session_id)
            .expect("prune unscorable row");
    }
    assert_eq!(
        queued_count(&db),
        0,
        "it must not linger and keep the session pending on every launch"
    );
}

#[test]
fn queue_rows_of_deleted_images_do_not_keep_a_session_pending() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let source = write_jpeg(source_dir.path(), "DJI_0003.JPG");
    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(std::slice::from_ref(&source)),
        false,
        |_, _, _| {},
    )
    .expect("import");
    let image_id = Uuid::parse_str(&report.imported_image_ids[0]).expect("image id");

    let conn = db.lock().expect("db lock");
    assert_eq!(
        super::super::blur_queue::pending_sessions(&conn).expect("pending"),
        vec![session_id]
    );
    delete_image_row(&conn, image_id).expect("delete row");
    super::super::blur_queue::prune_orphaned(&conn).expect("prune orphan");
    super::super::blur_queue::prune_unscorable(&conn).expect("prune legacy rows");
    finalize_session(&conn, session_id).expect("clear durable finalization");
    assert!(
        super::super::blur_queue::pending_sessions(&conn)
            .expect("pending")
            .is_empty(),
        "the orphan queue row is pruned"
    );
}

#[test]
fn reimport_is_a_duplicate_and_writes_nothing() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let source = write_jpeg(source_dir.path(), "DJI_0002.JPG");

    let first = run_import(
        &db,
        library.path(),
        session_id,
        &sources(std::slice::from_ref(&source)),
        false,
        |_, _, _| {},
    )
    .expect("first import");
    assert_eq!(first.imported_image_ids.len(), 1);

    let second = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[source]),
        false,
        |_, _, _| {},
    )
    .expect("second import");
    assert!(second.imported_image_ids.is_empty());
    assert_eq!(second.duplicates.len(), 1);
    let conn = db.lock().expect("db lock");
    assert_eq!(get_images_by_session(&conn, session_id).unwrap().len(), 1);
}

#[test]
fn existing_destination_is_imported_under_a_suffix() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let source = write_jpeg(source_dir.path(), "DJI_0003.JPG");

    let project_id = {
        let conn = db.lock().expect("db lock");
        crate::modules::module_01::get_session(&conn, session_id)
            .unwrap()
            .project_id
    };
    let dest_dir = session_images_dir(
        library.path(),
        &project_id.to_string(),
        &session_id.to_string(),
    );
    fs::create_dir_all(&dest_dir).expect("dest dir");
    let existing = dest_dir.join("DJI_0003.JPG");
    fs::write(&existing, b"not the same bytes").expect("preexisting");

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[source]),
        false,
        |_, _, _| {},
    )
    .expect("import");

    assert_eq!(report.imported_image_ids.len(), 1);
    // The file already there is untouched; the import takes a new name.
    assert_eq!(
        fs::read(&existing).expect("existing"),
        b"not the same bytes"
    );
    assert!(dest_dir.join("DJI_0003 (2).JPG").is_file());
    let conn = db.lock().expect("db lock");
    assert_eq!(get_images_by_session(&conn, session_id).unwrap().len(), 1);
}

#[test]
fn dng_without_jpeg_is_imported_but_not_analysis_ready() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let source = write_dng(source_dir.path(), "DJI_0004.DNG", 4000, 3000);

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[source]),
        false,
        |_, _, _| {},
    )
    .expect("import");
    assert_eq!(report.imported_image_ids.len(), 1);
    assert_eq!(report.not_analysis_ready, report.imported_image_ids);

    let conn = db.lock().expect("db lock");
    let images = get_images_by_session(&conn, session_id).unwrap();
    assert_eq!(images[0].analysis_ready, Some(false));
    assert_eq!(images[0].raw_sibling_id, None);
    assert_eq!(images[0].width, Some(4000));
    assert_eq!(
        images[0].format.as_deref(),
        Some("dng"),
        "format comes from the classifier, not the parser"
    );
    let error = analysis_input(&store_for(&conn), images[0].id).expect_err("not ready");
    assert!(matches!(
        error,
        ImportFailure::Import(ImportError::NotAnalysisReady { .. })
    ));
}

#[test]
fn jpeg_dng_pair_is_linked_and_analysis_uses_the_jpeg() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let jpeg = write_jpeg(source_dir.path(), "DJI_0005.JPG");
    let dng = write_dng(source_dir.path(), "DJI_0005.DNG", 4000, 3000);

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[jpeg, dng]),
        false,
        |_, _, _| {},
    )
    .expect("import");
    assert_eq!(report.imported_image_ids.len(), 2);
    assert!(report.not_analysis_ready.is_empty());

    let conn = db.lock().expect("db lock");
    let images = get_images_by_session(&conn, session_id).unwrap();
    assert_eq!(images.len(), 2);
    let jpeg_row = images
        .iter()
        .find(|image| image.format.as_deref() == Some("jpeg"))
        .expect("jpeg row");
    let dng_row = images
        .iter()
        .find(|image| image.format.as_deref() == Some("dng"))
        .expect("dng row");
    assert_eq!(jpeg_row.raw_sibling_id, Some(dng_row.id));
    assert_eq!(dng_row.raw_sibling_id, Some(jpeg_row.id));
    assert_eq!(jpeg_row.analysis_ready, Some(true));
    assert_eq!(dng_row.analysis_ready, Some(true));

    let projection = analysis_input(&store_for(&conn), dng_row.id).expect("dng input");
    assert_eq!(projection.path, jpeg_row.file_path);
    let jpeg_projection = analysis_input(&store_for(&conn), jpeg_row.id).expect("jpeg input");
    assert_eq!(jpeg_projection.path, jpeg_row.file_path);
}

#[test]
fn failed_insert_deletes_the_copy() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let source = write_jpeg(source_dir.path(), "DJI_0007.JPG");
    let project_id = {
        let conn = db.lock().expect("db lock");
        crate::modules::module_01::get_session(&conn, session_id)
            .unwrap()
            .project_id
    };
    let dest_dir = session_images_dir(
        library.path(),
        &project_id.to_string(),
        &session_id.to_string(),
    );
    let dest = dest_dir.join("DJI_0007.JPG");
    // The row stores the canonical path the copy will use. On macOS the
    // temp directory is a symlink, so comparing the raw path misses.
    fs::create_dir_all(&dest_dir).expect("dest dir");
    fs::write(&dest, b"placeholder").expect("placeholder");
    let canonical = dunce::canonicalize(&dest).expect("canonical dest");
    fs::remove_file(&dest).expect("remove placeholder");
    // A row already owns the destination path although no file exists:
    // the insert hits the UNIQUE constraint after the copy succeeded.
    let conflict = Image {
        id: Uuid::new_v4(),
        session_id,
        file_path: canonical.display().to_string(),
        location_lat: None,
        location_lon: None,
        captured_at: None,
        gps_altitude_m: None,
        width: None,
        height: None,
        format: Some("jpeg".to_string()),
        make: None,
        camera_model: None,
        source_path: None,
        content_hash: None,
        file_size: None,
        raw_sibling_id: None,
        analysis_ready: Some(true),
        blur_score: None,
        is_blurry: None,
        heading_deg: None,
        exposure_status: None,
        focal_length_mm: None,
        focal_length_35mm: None,
        relative_altitude_m: None,
        gsd_m: None,
        gsd_source: None,
        footprint_bounds: None,
    };
    {
        let conn = db.lock().expect("db lock");
        insert_image(&conn, &conflict).expect("conflicting row");
    }

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[source]),
        false,
        |_, _, _| {},
    )
    .expect("import");
    assert!(report.imported_image_ids.is_empty());
    assert_eq!(report.rejected.len(), 1);
    assert!(matches!(
        report.rejected[0].reason,
        ImportError::RecordFailed { .. }
    ));
    assert!(!canonical.exists());
    let conn = db.lock().expect("db lock");
    assert_eq!(get_images_by_session(&conn, session_id).unwrap().len(), 1);
}

#[test]
fn two_same_named_files_in_one_batch_both_import() {
    let first_dir = tempfile::tempdir().expect("first dir");
    let second_dir = tempfile::tempdir().expect("second dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let first = write_jpeg_seeded(first_dir.path(), "DJI_0020.JPG", 1);
    let second = write_jpeg_seeded(second_dir.path(), "DJI_0020.JPG", 200);

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[first, second]),
        false,
        |_, _, _| {},
    )
    .expect("import");

    assert_eq!(report.imported_image_ids.len(), 2);
    assert!(report.rejected.is_empty());
    let project_id = {
        let conn = db.lock().expect("db lock");
        crate::modules::module_01::get_session(&conn, session_id)
            .unwrap()
            .project_id
    };
    let dest_dir = session_images_dir(
        library.path(),
        &project_id.to_string(),
        &session_id.to_string(),
    );
    assert!(dest_dir.join("DJI_0020.JPG").is_file());
    assert!(dest_dir.join("DJI_0020 (2).JPG").is_file());
}

#[test]
fn record_images_rejects_a_duplicate_that_appeared_after_planning() {
    let db = test_db();
    let session_id = session(&db);
    {
        let conn = db.lock().expect("db lock");
        insert_image(&conn, &image_row(session_id, "/lib/first.jpg", "H")).expect("row");
    }

    let later = image_row(session_id, "/lib/second.jpg", "H");
    let store = store_for(&db.lock().expect("db lock"));
    match record_images(&db, &store, session_id, std::slice::from_ref(&later)) {
        Ok(Recorded::Duplicate(existing)) => {
            assert_eq!(existing.index, 0);
        }
        Ok(Recorded::Inserted) => panic!("the duplicate slipped through"),
        Err(err) => panic!("record failed: {err}"),
    }
    let conn = db.lock().expect("db lock");
    assert_eq!(get_images_by_session(&conn, session_id).unwrap().len(), 1);
}

#[test]
fn pair_with_an_unpersistable_jpeg_still_imports_the_dng() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let jpeg = write_jpeg(source_dir.path(), "DJI_0021.JPG");
    let dng = write_dng(source_dir.path(), "DJI_0021.DNG", 4000, 3000);

    let project_id = {
        let conn = db.lock().expect("db lock");
        crate::modules::module_01::get_session(&conn, session_id)
            .unwrap()
            .project_id
    };
    let dest_dir = session_images_dir(
        library.path(),
        &project_id.to_string(),
        &session_id.to_string(),
    );
    fs::create_dir_all(&dest_dir).expect("dest dir");

    // Hash both, then delete the JPEG source so its copy fails.
    let jpeg_candidate = hash_file(&jpeg).expect("hash jpeg");
    let dng_candidate = hash_file(&dng).expect("hash dng");
    fs::remove_file(&jpeg).expect("remove jpeg source");
    let store = store_for(&db.lock().expect("db lock"));
    let outcomes = ImportScope {
        db: &db,
        store: &store,
        dest_dir: &dest_dir,
        session_id,
        profiles: &[],
    }
    .pair(&jpeg_candidate, &dng_candidate);
    assert!(matches!(&outcomes[0], CandidateOutcome::Rejected { .. }));
    assert!(matches!(
        &outcomes[1],
        CandidateOutcome::Imported(file) if file.not_analysis_ready
    ));
    let conn = db.lock().expect("db lock");
    assert_eq!(get_images_by_session(&conn, session_id).unwrap().len(), 1);
}

#[test]
fn pair_with_an_unpersistable_dng_still_imports_the_jpeg() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let jpeg = write_jpeg(source_dir.path(), "DJI_0022.JPG");
    let dng = write_dng(source_dir.path(), "DJI_0022.DNG", 4000, 3000);

    let project_id = {
        let conn = db.lock().expect("db lock");
        crate::modules::module_01::get_session(&conn, session_id)
            .unwrap()
            .project_id
    };
    let dest_dir = session_images_dir(
        library.path(),
        &project_id.to_string(),
        &session_id.to_string(),
    );
    fs::create_dir_all(&dest_dir).expect("dest dir");

    let jpeg_candidate = hash_file(&jpeg).expect("hash jpeg");
    let dng_candidate = hash_file(&dng).expect("hash dng");
    fs::remove_file(&dng).expect("remove dng source");
    let store = store_for(&db.lock().expect("db lock"));
    let outcomes = ImportScope {
        db: &db,
        store: &store,
        dest_dir: &dest_dir,
        session_id,
        profiles: &[],
    }
    .pair(&jpeg_candidate, &dng_candidate);
    assert!(matches!(
        &outcomes[0],
        CandidateOutcome::Imported(file) if !file.not_analysis_ready
    ));
    assert!(matches!(&outcomes[1], CandidateOutcome::Rejected { .. }));
    let conn = db.lock().expect("db lock");
    let rows = get_images_by_session(&conn, session_id).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].format.as_deref(), Some("jpeg"));
}

#[test]
fn pair_keeps_one_shared_suffix_when_the_jpeg_name_is_taken() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let jpeg = write_jpeg(source_dir.path(), "DJI_0023.JPG");
    let dng = write_dng(source_dir.path(), "DJI_0023.DNG", 4000, 3000);

    let project_id = {
        let conn = db.lock().expect("db lock");
        crate::modules::module_01::get_session(&conn, session_id)
            .unwrap()
            .project_id
    };
    let dest_dir = session_images_dir(
        library.path(),
        &project_id.to_string(),
        &session_id.to_string(),
    );
    fs::create_dir_all(&dest_dir).expect("dest dir");
    fs::write(dest_dir.join("DJI_0023.JPG"), b"already here").expect("existing");

    run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[jpeg, dng]),
        false,
        |_, _, _| {},
    )
    .expect("import");

    assert!(dest_dir.join("DJI_0023 (2).JPG").is_file());
    assert!(dest_dir.join("DJI_0023 (2).DNG").is_file());
    assert_eq!(
        fs::read(dest_dir.join("DJI_0023.JPG")).expect("existing"),
        b"already here"
    );
}

#[test]
fn persist_single_tries_the_next_suffix_when_one_is_claimed() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let dest_dir = tempfile::tempdir().expect("dest dir");
    let source = write_jpeg(source_dir.path(), "DJI_0024.JPG");
    let candidate = hash_file(&source).expect("hash");
    fs::write(dest_dir.path().join("DJI_0024.JPG"), b"one").expect("first");
    fs::write(dest_dir.path().join("DJI_0024 (2).JPG"), b"two").expect("second");

    let staged = stage_source(&candidate, dest_dir.path()).expect("stage");
    fs::remove_file(&source).expect("remove original before suffix retries");
    let (copy, _) = publish_first_free(staged, dest_dir.path(), "DJI_0024.JPG").expect("persist");
    assert_eq!(
        copy.dest.file_name().and_then(|name| name.to_str()),
        Some("DJI_0024 (3).JPG")
    );
}

#[test]
fn move_without_replace_falls_back_when_hard_link_unsupported() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let dest_dir = tempfile::tempdir().expect("dest dir");
    let source = write_jpeg(source_dir.path(), "DJI_0031.JPG");
    let to = dest_dir.path().join("DJI_0031.JPG");
    let expected = fs::read(&source).expect("source bytes");
    // exFAT/SMB/cross-device: `hard_link` refuses for a reason other than
    // an existing destination.
    move_without_replace_with(&source, &to, |_, _| {
        Err(std::io::Error::other(
            "filesystem does not support hard links",
        ))
    })
    .expect("published by copy");

    assert_eq!(fs::read(&to).expect("published content"), expected);
    assert!(!source.exists(), "source only removed after publication");
    let leftovers: Vec<String> = fs::read_dir(dest_dir.path())
        .expect("dest dir")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        leftovers,
        vec!["DJI_0031.JPG"],
        "no .partial staging file may remain: {leftovers:?}"
    );
}

#[test]
fn fallback_moves_preserve_same_stem_files_and_unrelated_partial() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target = dir.path().join("library");
    fs::create_dir(&target).expect("destination");
    let partial = target.join("flight.partial");
    fs::write(&partial, b"owned elsewhere").expect("existing partial");
    std::thread::scope(|scope| {
        for name in ["flight.jpg", "flight.dng"] {
            let source = dir.path().join(name);
            let dest = target.join(name);
            fs::write(&source, name).expect("source");
            scope.spawn(move || {
                move_no_clobber_with(
                    &source,
                    &dest,
                    |_, _| Err(io::ErrorKind::Unsupported.into()),
                )
                .expect("copy fallback");
                assert_eq!(fs::read_to_string(dest).expect("published"), name);
                assert!(!source.exists());
            });
        }
    });
    assert_eq!(fs::read(&partial).expect("preserved"), b"owned elsewhere");
}

#[test]
fn dangling_raw_sibling_is_reported_as_not_ready() {
    let db = test_db();
    let session_id = session(&db);
    let conn = db.lock().expect("db lock");
    let mut dng = image_row(session_id, "/lib/only.dng", "H");
    dng.format = Some("dng".to_string());
    dng.raw_sibling_id = Some(Uuid::new_v4());
    dng.analysis_ready = Some(true);
    insert_image(&conn, &dng).expect("dng row");

    let error = analysis_input(&store_for(&conn), dng.id).expect_err("dangling sibling");
    assert!(matches!(
        error,
        ImportFailure::Import(ImportError::NotAnalysisReady { .. })
    ));
}

#[test]
fn picked_folder_is_not_a_file() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let entries = scan_sources(
        &sources(&[source_dir.path().to_path_buf()]),
        false,
        &mut Vec::new(),
    );
    assert!(matches!(
        &entries[0],
        Err(RejectedFile {
            reason: ImportError::NotAFile { .. },
            ..
        })
    ));
}

#[test]
fn sweep_skips_when_the_database_has_no_rows() {
    let library = tempfile::tempdir().expect("library");
    let images = library
        .path()
        .join("projects")
        .join("p1")
        .join("sessions")
        .join("s1")
        .join("images");
    fs::create_dir_all(&images).expect("layout");
    let stray = images.join("keep.JPG");
    fs::write(&stray, b"do not delete").expect("stray");
    // A file outside the layout must never be a candidate either.
    fs::write(library.path().join("notes.txt"), b"note").expect("note");

    let scopes = std::collections::HashSet::from([("p1".to_string(), "s1".to_string())]);
    let removed =
        cleanup_orphaned_copies_older_than(&[], &scopes, library.path(), std::time::Duration::ZERO);
    assert_eq!(removed, 0);
    assert!(stray.is_file());
    assert!(library.path().join("notes.txt").is_file());
}

#[test]
fn sweep_never_touches_unrecorded_sessions() {
    let library = tempfile::tempdir().expect("library");
    let unknown_images = library
        .path()
        .join("projects")
        .join("other_p")
        .join("sessions")
        .join("other_s")
        .join("images");
    fs::create_dir_all(&unknown_images).expect("unknown layout");
    let unrecorded_file = unknown_images.join("DJI_9999.JPG");
    fs::write(&unrecorded_file, b"from another database").expect("unrecorded");

    // The connected database only knows about (p1, s1)
    let scopes = std::collections::HashSet::from([("p1".to_string(), "s1".to_string())]);
    let referenced = vec!["/some/referenced.jpg".to_string()];
    let removed = cleanup_orphaned_copies_older_than(
        &referenced,
        &scopes,
        library.path(),
        std::time::Duration::ZERO,
    );
    assert_eq!(removed, 0);
    assert!(unrecorded_file.is_file());
    assert!(!library.path().join(".trash").exists());
}

#[test]
fn sweep_ignores_files_outside_the_session_layout() {
    let library = tempfile::tempdir().expect("library");
    fs::write(library.path().join("notes.txt"), b"note").expect("note");
    let removed = cleanup_orphaned_copies_older_than(
        &["/some/referenced.jpg".to_string()],
        &std::collections::HashSet::new(),
        library.path(),
        std::time::Duration::ZERO,
    );
    assert_eq!(removed, 0);
    assert!(library.path().join("notes.txt").is_file());
}

#[test]
fn pair_insert_failure_removes_both_copies() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let jpeg = write_jpeg(source_dir.path(), "DJI_0030.JPG");
    let dng = write_dng(source_dir.path(), "DJI_0030.DNG", 4000, 3000);

    let project_id = {
        let conn = db.lock().expect("db lock");
        crate::modules::module_01::get_session(&conn, session_id)
            .unwrap()
            .project_id
    };
    let dest_dir = session_images_dir(
        library.path(),
        &project_id.to_string(),
        &session_id.to_string(),
    );
    fs::create_dir_all(&dest_dir).expect("dest dir");
    let jpeg_dest = dest_dir.join("DJI_0030.JPG");
    fs::write(&jpeg_dest, b"placeholder").expect("placeholder");
    let canonical = dunce::canonicalize(&jpeg_dest).expect("canonical");
    fs::remove_file(&jpeg_dest).expect("remove placeholder");
    {
        let conn = db.lock().expect("db lock");
        insert_image(
            &conn,
            &image_row(session_id, &canonical.display().to_string(), "other-hash"),
        )
        .expect("conflicting row");
    }

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[jpeg, dng]),
        false,
        |_, _, _| {},
    )
    .expect("import");
    assert!(report.imported_image_ids.is_empty());
    assert!(matches!(
        report.rejected.first().map(|file| &file.reason),
        Some(ImportError::RecordFailed { .. })
    ));
    assert!(!canonical.exists());
    assert!(!dest_dir.join("DJI_0030.DNG").exists());
    assert!(!dest_dir.join("DJI_0030 (2).JPG").exists());
    assert!(!dest_dir.join("DJI_0030 (2).DNG").exists());
}

/// Full pipeline: the JPEG of a stem pair is already in the project, so
/// the planner flags the re-imported JPEG as a duplicate, but the DNG
/// still links retroactively to the original JPEG row already in the
/// session — it does not have to arrive in the same batch to be found.
#[test]
fn pair_with_jpeg_already_in_project_links_retroactively() {
    let first_dir = tempfile::tempdir().expect("first dir");
    let pair_dir = tempfile::tempdir().expect("pair dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);

    let jpeg_seed = write_jpeg(first_dir.path(), "DJI_0005.JPG");
    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[jpeg_seed]),
        false,
        |_, _, _| {},
    )
    .expect("jpeg-only import");
    assert_eq!(report.imported_image_ids.len(), 1);
    let jpeg_id = report.imported_image_ids[0].clone();

    // Same bytes, so the same content hash: the pair's JPEG re-imports
    // as a known duplicate and the DNG rides in for free.
    let jpeg_pair = write_jpeg(pair_dir.path(), "DJI_0005.JPG");
    let _ = jpeg_pair;
    write_dng(pair_dir.path(), "DJI_0005.DNG", 4000, 3000);
    let pair_report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[pair_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("pair import beside a known jpeg");

    assert_eq!(
        pair_report.imported_image_ids.len(),
        1,
        "only the dng imports"
    );
    assert_eq!(pair_report.duplicates.len(), 1);
    assert!(
        pair_report.duplicates[0]
            .source_path
            .ends_with("DJI_0005.JPG"),
        "the jpeg is the duplicate: {:?}",
        pair_report.duplicates[0]
    );
    assert!(
        pair_report.not_analysis_ready.is_empty(),
        "the dng links to the existing jpeg, so it is analysis-ready: {pair_report:?}"
    );
    assert!(pair_report.rejected.is_empty());

    // The recorded dng is linked to the pre-existing jpeg, and the jpeg
    // now points back at it; the library keeps the original jpeg and
    // now holds the dng copy.
    let project_id = {
        let conn = db.lock().expect("db lock");
        crate::modules::module_01::get_session(&conn, session_id)
            .unwrap()
            .project_id
    };
    {
        let conn = db.lock().expect("db lock");
        let rows =
            crate::modules::module_01::get_images_by_session(&conn, session_id).expect("rows");
        assert_eq!(rows.len(), 2);
        let dng_row = rows
            .iter()
            .find(|row| row.file_path.ends_with("DJI_0005.DNG"))
            .expect("dng row");
        assert_eq!(
            dng_row.raw_sibling_id,
            Some(Uuid::parse_str(&jpeg_id).expect("jpeg id")),
            "the dng links to the jpeg from the earlier import"
        );
        assert_eq!(dng_row.analysis_ready, Some(true));
        let jpeg_row = rows
            .iter()
            .find(|row| row.id.to_string() == jpeg_id)
            .expect("jpeg row");
        assert_eq!(
            jpeg_row.raw_sibling_id,
            Some(dng_row.id),
            "the pre-existing jpeg points back at the new dng"
        );
    }
    let dest_dir = session_images_dir(
        library.path(),
        &project_id.to_string(),
        &session_id.to_string(),
    );
    let mut leftover: Vec<String> = fs::read_dir(&dest_dir)
        .expect("session folder")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    leftover.sort();
    assert_eq!(
        leftover,
        vec!["DJI_0005.DNG".to_string(), "DJI_0005.JPG".to_string()],
        "the dng copy landed beside the original: {leftover:?}"
    );
}

/// The symmetric case: a standalone DNG is already in the project, and a
/// later, separate import brings in its matching-stem JPEG. The JPEG
/// links back to the existing DNG, flipping the DNG's `analysis_ready`
/// from `false` to `true`.
#[test]
fn dng_already_in_project_links_retroactively_to_a_later_jpeg() {
    let dng_dir = tempfile::tempdir().expect("dng dir");
    let jpeg_dir = tempfile::tempdir().expect("jpeg dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);

    write_dng(dng_dir.path(), "DJI_0007.DNG", 4000, 3000);
    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[dng_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("dng-only import");
    assert_eq!(report.imported_image_ids.len(), 1);
    let dng_id = report.imported_image_ids[0].clone();
    assert_eq!(report.not_analysis_ready, vec![dng_id.clone()]);

    write_jpeg(jpeg_dir.path(), "DJI_0007.JPG");
    let jpeg_report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[jpeg_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("jpeg import beside a known dng");

    assert_eq!(jpeg_report.imported_image_ids.len(), 1);
    assert!(jpeg_report.not_analysis_ready.is_empty());
    assert!(jpeg_report.duplicates.is_empty());
    assert!(jpeg_report.rejected.is_empty());

    let conn = db.lock().expect("db lock");
    let dng_row =
        crate::modules::module_01::get_image(&conn, Uuid::parse_str(&dng_id).expect("dng id"))
            .expect("dng row");
    assert_eq!(
        dng_row.raw_sibling_id,
        Some(Uuid::parse_str(&jpeg_report.imported_image_ids[0]).expect("jpeg id")),
        "the pre-existing dng links to the new jpeg"
    );
    assert_eq!(
        dng_row.analysis_ready,
        Some(true),
        "retroactively linking flips the dng's analysis_ready to true"
    );
}

/// An ambiguous stem across batches — two existing DNGs already share
/// the new JPEG's stem — must not guess. The JPEG imports standalone,
/// same as the in-batch ambiguity guard in `pair_raw_siblings`.
#[test]
fn retroactive_linking_skips_an_ambiguous_stem() {
    let dng_dir = tempfile::tempdir().expect("dng dir");
    let jpeg_dir = tempfile::tempdir().expect("jpeg dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);

    // Same stem, two separate imports into the same session (different
    // dimensions/bytes so neither trips the content-hash duplicate
    // check), so the lookup — scoped per session — sees both as
    // unpaired candidates for the jpeg's stem.
    write_dng(dng_dir.path(), "DJI_0009.DNG", 4000, 3000);
    run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[dng_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("first dng import");

    let dng_dir_2 = tempfile::tempdir().expect("second dng dir");
    write_dng(dng_dir_2.path(), "DJI_0009.DNG", 4001, 3001);
    run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[dng_dir_2.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("second dng import");

    write_jpeg(jpeg_dir.path(), "DJI_0009.JPG");
    let jpeg_report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[jpeg_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("jpeg import");

    assert_eq!(jpeg_report.imported_image_ids.len(), 1);
    let conn = db.lock().expect("db lock");
    let jpeg_row = crate::modules::module_01::get_image(
        &conn,
        Uuid::parse_str(&jpeg_report.imported_image_ids[0]).expect("jpeg id"),
    )
    .expect("jpeg row");
    assert_eq!(
        jpeg_row.raw_sibling_id, None,
        "two same-stem dngs make the stem ambiguous; the jpeg must not guess"
    );
}

/// An ambiguous stem *within the current batch* — `A.JPG` and `A.jpeg`
/// imported together, same as `pair_raw_siblings`'s own ambiguity test —
/// must not let the retroactive fallback guess which one an existing
/// `A.DNG` belongs to. Before this guard, whichever of the two the loop
/// reached first would silently claim the DNG.
#[test]
fn retroactive_linking_skips_a_stem_ambiguous_within_the_batch() {
    let dng_dir = tempfile::tempdir().expect("dng dir");
    let jpeg_dir = tempfile::tempdir().expect("jpeg dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);

    write_dng(dng_dir.path(), "DJI_0011.DNG", 4000, 3000);
    run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[dng_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("dng import");

    write_jpeg_seeded(jpeg_dir.path(), "DJI_0011.JPG", 1);
    write_jpeg_seeded(jpeg_dir.path(), "DJI_0011.jpeg", 2);
    let jpeg_report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[jpeg_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("ambiguous jpeg pair import");

    assert_eq!(jpeg_report.imported_image_ids.len(), 2);
    let conn = db.lock().expect("db lock");
    for id in &jpeg_report.imported_image_ids {
        let row =
            crate::modules::module_01::get_image(&conn, Uuid::parse_str(id).expect("jpeg id"))
                .expect("jpeg row");
        assert_eq!(
            row.raw_sibling_id, None,
            "two same-stem jpegs in one batch are ambiguous; neither may claim the dng"
        );
    }
}

/// Insert-time race: the planner approved both halves, but between the
/// hash snapshot and the insert the JPEG's content got into the image
/// table. The duplicate must be reported and the DNG rescued alone.
#[test]
fn pair_survivor_is_imported_when_jpeg_becomes_duplicate_at_insert() {
    pair_survivor_case(PairSide::Jpeg);
}

/// Mirror of the above: the DNG loses the race. The JPEG survives and
/// stays analysis-ready.
#[test]
fn pair_survivor_is_imported_when_dng_becomes_duplicate_at_insert() {
    pair_survivor_case(PairSide::Dng);
}

#[derive(Clone, Copy)]
enum PairSide {
    Jpeg,
    Dng,
}

fn pair_survivor_case(lossing_side: PairSide) {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let jpeg = write_jpeg(source_dir.path(), "DJI_0009.JPG");
    let dng = write_dng(source_dir.path(), "DJI_0009.DNG", 4000, 3000);

    let project_id = {
        let conn = db.lock().expect("db lock");
        crate::modules::module_01::get_session(&conn, session_id)
            .unwrap()
            .project_id
    };
    let dest_dir = session_images_dir(
        library.path(),
        &project_id.to_string(),
        &session_id.to_string(),
    );
    fs::create_dir_all(&dest_dir).expect("dest dir");

    let jpeg_candidate = hash_file(&jpeg).expect("hash jpeg");
    let dng_candidate = hash_file(&dng).expect("hash dng");
    let (losing, losing_name): (&ImportCandidate, &str) = match lossing_side {
        PairSide::Jpeg => (&jpeg_candidate, "DJI_0009.JPG"),
        PairSide::Dng => (&dng_candidate, "DJI_0009.DNG"),
    };
    // The raced row carries exactly the losing half's content hash.
    {
        let conn = db.lock().expect("db lock");
        insert_image(
            &conn,
            &image_row(
                session_id,
                "/elsewhere/already-there.jpg",
                &losing.content_hash.0,
            ),
        )
        .expect("racing row in place");
    }

    let store = store_for(&db.lock().expect("db lock"));
    let outcomes = ImportScope {
        db: &db,
        store: &store,
        dest_dir: &dest_dir,
        session_id,
        profiles: &[],
    }
    .pair(&jpeg_candidate, &dng_candidate);
    let duplicate = outcomes
        .iter()
        .find_map(|outcome| match outcome {
            CandidateOutcome::Duplicate { flag, .. } => Some(flag),
            _ => None,
        })
        .expect("one half is reported as duplicate");
    assert!(
        duplicate.source_path.ends_with(losing_name),
        "the {} is the duplicate: {:?}",
        losing_name,
        duplicate
    );
    let imported = outcomes
        .iter()
        .filter_map(|outcome| match outcome {
            CandidateOutcome::Imported(file) => Some(file),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(imported.len(), 1);
    match lossing_side {
        // DNG survived but is no longer analysable without its pair.
        PairSide::Jpeg => assert!(
            imported[0].not_analysis_ready,
            "rescued dng alone must be not-analysis-ready"
        ),
        PairSide::Dng => assert!(
            !imported[0].not_analysis_ready,
            "rescued jpeg is analysis-ready by itself"
        ),
    }
    // No half-written copies: the losing file was cleaned up, the
    // survivor is a real copy in the session folder.
    let on_disk: Vec<String> = fs::read_dir(&dest_dir)
        .expect("session folder")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    match lossing_side {
        PairSide::Jpeg => assert_eq!(
            on_disk,
            vec!["DJI_0009.DNG".to_string()],
            "only the rescued dng remains: {on_disk:?}"
        ),
        PairSide::Dng => assert_eq!(
            on_disk,
            vec!["DJI_0009.JPG".to_string()],
            "only the rescued jpeg remains: {on_disk:?}"
        ),
    }
}

#[test]
fn folder_import_reports_skipped_subtrees_even_without_candidates() {
    let source = tempfile::tempdir().expect("source");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let deep = source.path().join("1/2/3/4/5/6");
    fs::create_dir_all(&deep).expect("deep subtree");
    write_jpeg(&deep, "hidden-by-depth.jpg");
    let absent = source.path().join("removed");
    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[source.path().to_owned(), absent.clone()]),
        true,
        |_, _, _| {},
    )
    .expect("scan report");
    assert!(report.imported_image_ids.is_empty());
    assert_eq!(report.warnings.len(), 2);
    assert_eq!(report.warnings[0].source_path, deep.display().to_string());
    assert_eq!(report.warnings[1].source_path, absent.display().to_string());
}

#[test]
fn metadata_error_is_reported_while_untagged_and_damaged_images_are_kept() {
    let source = tempfile::tempdir().expect("source");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let good = write_jpeg(source.path(), "untagged.jpg");
    let bad = source.path().join("damaged.jpg");
    fs::write(&bad, [0xff, 0xd8, 0xff, 0xd9]).expect("truncated JPEG");
    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[good, bad.clone()]),
        false,
        |_, _, _| {},
    )
    .expect("report");
    assert_eq!(report.imported_image_ids.len(), 2);
    assert_eq!(report.warnings.len(), 1);
    assert_eq!(report.warnings[0].source_path, bad.display().to_string());
    assert_eq!(report.warnings[0].reason, "MALFORMED_EXIF");
}

#[test]
fn folder_scan_ignores_other_extensions() {
    let source_dir = tempfile::tempdir().expect("source dir");
    write_jpeg(source_dir.path(), "keep.JPG");
    write_dng(source_dir.path(), "keep.DNG", 10, 10);
    fs::write(source_dir.path().join("notes.txt"), b"ignore me").expect("txt");

    let entries = scan_sources(
        &sources(&[source_dir.path().to_path_buf()]),
        true,
        &mut Vec::new(),
    );
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(Result::is_ok));
}

#[test]
fn folder_scan_walks_subfolders() {
    let source_dir = tempfile::tempdir().expect("source dir");
    write_jpeg(source_dir.path(), "top.JPG");
    let nested = source_dir.path().join("DCIM").join("100MEDIA");
    fs::create_dir_all(&nested).expect("nested");
    write_jpeg(&nested, "DJI_0001.JPG");
    write_dng(&nested, "DJI_0001.DNG", 10, 10);
    fs::write(nested.join("notes.txt"), b"ignore me").expect("txt");
    // Camera-style cards drop a `.trash` or other hidden dir; skip it.
    let hidden = source_dir.path().join(".trash");
    fs::create_dir_all(&hidden).expect("hidden");
    write_jpeg(&hidden, "old.JPG");

    let entries = scan_sources(
        &sources(&[source_dir.path().to_path_buf()]),
        true,
        &mut Vec::new(),
    );
    assert_eq!(
        entries.len(),
        3,
        "the top-level image and the nested pair all import"
    );
    assert!(entries.iter().all(Result::is_ok));
}

#[test]
fn nested_folder_with_duplicate_file_names_imports_with_suffixes() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);

    let sub1 = source_dir.path().join("sub1");
    let sub2 = source_dir.path().join("sub2");
    fs::create_dir_all(&sub1).expect("sub1");
    fs::create_dir_all(&sub2).expect("sub2");

    // Same file name in different subfolders, but distinct content seeds so
    // they are not rejected as content duplicates.
    write_jpeg_seeded(&sub1, "DJI_0001.JPG", 1);
    write_jpeg_seeded(&sub2, "DJI_0001.JPG", 2);

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import");

    assert_eq!(report.imported_image_ids.len(), 2, "both files import");
    assert!(
        report.duplicates.is_empty(),
        "distinct bytes are not duplicates"
    );

    let project_id = {
        let conn = db.lock().expect("db lock");
        crate::modules::module_01::get_session(&conn, session_id)
            .unwrap()
            .project_id
    };
    let dest_dir = session_images_dir(
        library.path(),
        &project_id.to_string(),
        &session_id.to_string(),
    );
    let mut on_disk: Vec<String> = fs::read_dir(&dest_dir)
        .expect("session folder")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    on_disk.sort();
    assert_eq!(
        on_disk,
        vec!["DJI_0001 (2).JPG".to_string(), "DJI_0001.JPG".to_string()],
        "the second same-named file gets a suffix: {on_disk:?}"
    );
}

#[cfg(unix)]
#[test]
fn folder_scan_includes_symlinked_image_files_and_skips_symlinked_directories() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let outside_dir = tempfile::tempdir().expect("outside dir");

    // A real file outside, symlinked into source_dir
    let real_file = write_jpeg(outside_dir.path(), "real.JPG");
    let symlinked_file = source_dir.path().join("symlinked.JPG");
    std::os::unix::fs::symlink(&real_file, &symlinked_file).expect("symlink file");

    // A directory outside, symlinked into source_dir (must not be traversed)
    let outside_sub = outside_dir.path().join("sub");
    fs::create_dir_all(&outside_sub).expect("outside sub");
    write_jpeg(&outside_sub, "should_be_skipped.JPG");
    let symlinked_dir = source_dir.path().join("symdir");
    std::os::unix::fs::symlink(&outside_sub, &symlinked_dir).expect("symlink dir");

    let entries = scan_sources(
        &sources(&[source_dir.path().to_path_buf()]),
        true,
        &mut Vec::new(),
    );
    assert_eq!(
        entries.len(),
        1,
        "symlinked file is included, but symlinked directory is skipped"
    );
    assert!(entries[0]
        .as_ref()
        .unwrap()
        .source_path
        .ends_with("symlinked.JPG"));
}

#[test]
fn import_warms_the_list_thumbnail_cache_in_the_background() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    // Distinct content (the plain helper writes identical bytes for every
    // name, which the planner would correctly dedupe as a duplicate).
    write_jpeg_seeded(source_dir.path(), "DJI_0001.JPG", 1);
    write_jpeg_seeded(source_dir.path(), "DJI_0002.JPG", 2);

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[source_dir.path().to_path_buf()]),
        true,
        |_, _, _| {},
    )
    .expect("import");
    assert_eq!(report.imported_image_ids.len(), 2);

    // The warm-up runs on a detached thread, so the cache is awaited
    // rather than assumed present the moment the import returns.
    let thumbs = library.path().join(".thumbs");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let count = fs::read_dir(&thumbs).map(Iterator::count).unwrap_or(0);
        if count == 2 {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the background warm-up wrote {count} of 2 thumbnails"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn warm_imported_thumbnails_caches_every_destination() {
    let cache = tempfile::tempdir().expect("cache");
    let first = tempfile::tempdir().expect("first");
    let second = tempfile::tempdir().expect("second");
    let a = write_jpeg_seeded(first.path(), "a.JPG", 1);
    let b = write_jpeg_seeded(second.path(), "b.JPG", 2);

    warm_imported_thumbnails(vec![a, b], cache.path().to_path_buf());

    assert_eq!(
        fs::read_dir(cache.path()).expect("cache dir").count(),
        2,
        "one cached thumbnail per warmed destination"
    );
}

#[test]
fn picked_non_image_is_rejected_before_being_read() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let video = source_dir.path().join("flight.mp4");
    fs::write(&video, b"not an image").expect("video");

    let entries = scan_sources(&sources(&[video]), false, &mut Vec::new());
    assert_eq!(entries.len(), 1);
    match &entries[0] {
        Err(RejectedFile {
            reason: ImportError::UnsupportedFormat { .. },
            ..
        }) => {}
        other => panic!("expected UnsupportedFormat, got {other:?}"),
    }
}

/// Every file under `<library_root>/.trash/`, for layout assertions.
fn trash_files(library_root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(root) = fs::read_dir(library_root.join(".trash")) else {
        return out;
    };
    let mut stack: Vec<PathBuf> = root.flatten().map(|entry| entry.path()).collect();
    while let Some(path) = stack.pop() {
        if path.is_dir() {
            if let Ok(entries) = fs::read_dir(&path) {
                stack.extend(entries.flatten().map(|entry| entry.path()));
            }
        } else {
            out.push(path);
        }
    }
    out.sort();
    out
}

#[test]
fn orphan_sweep_keeps_rows_and_deletes_unreferenced_copies() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    // A file database: the sweep reads through the ORM's own connection.
    let data = tempfile::tempdir().expect("data dir");
    let db_path = data.path().join("aerial.db");
    let conn = Connection::open(&db_path).expect("db");
    init_schema(&conn).expect("schema");
    let db = Mutex::new(conn);
    let store = crate::modules::module_01::orm::SessionStore::new(db_path);
    let session_id = session(&db);
    let source = write_jpeg(source_dir.path(), "DJI_0008.JPG");
    run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[source]),
        false,
        |_, _, _| {},
    )
    .expect("import");

    let project_id = {
        let conn = db.lock().expect("db lock");
        crate::modules::module_01::get_session(&conn, session_id)
            .unwrap()
            .project_id
    };
    let dest_dir = session_images_dir(
        library.path(),
        &project_id.to_string(),
        &session_id.to_string(),
    );
    let stray = dest_dir.join("stray.JPG");
    fs::write(&stray, b"ownerless").expect("stray");

    let conn = db.lock().expect("db lock");
    let paths = store.all_image_paths().expect("paths");
    let scopes = store.known_session_scopes().expect("scopes");
    let removed = cleanup_orphaned_copies_older_than(
        &paths,
        &scopes,
        library.path(),
        std::time::Duration::ZERO,
    );
    assert_eq!(removed, 1);
    assert!(!stray.exists());
    // Verify the orphan was moved into .trash rather than permanently
    // deleted, keeping its session-relative path inside one batch folder.
    assert!(library.path().join(".trash").is_dir());
    let trashed = trash_files(library.path());
    assert_eq!(trashed.len(), 1);
    let relative = trashed[0]
        .strip_prefix(library.path())
        .expect("relative to library root");
    assert!(
        relative.to_string_lossy().ends_with("images/stray.JPG"),
        "orphan must keep its session-relative path: {relative:?}"
    );
    assert_eq!(get_images_by_session(&conn, session_id).unwrap().len(), 1);
    let stored = get_images_by_session(&conn, session_id).unwrap();
    assert!(Path::new(&stored[0].file_path).is_file());
}

#[test]
fn sweep_trashes_two_same_named_orphans_without_overwrite() {
    let library = tempfile::tempdir().expect("library");
    // Drone folders repeat the same file names in every session, so two
    // known sessions can hold identically named orphans with different
    // contents. Neither copy may overwrite the other in `.trash`.
    let layouts = [
        (
            ("p1".to_string(), "s1".to_string()),
            b"first one".as_slice(),
        ),
        (
            ("p2".to_string(), "s2".to_string()),
            b"second two".as_slice(),
        ),
    ];
    let mut orphans = Vec::new();
    for ((project, session), content) in &layouts {
        let images = library
            .path()
            .join("projects")
            .join(project)
            .join("sessions")
            .join(session)
            .join("images");
        fs::create_dir_all(&images).expect("layout");
        let orphan = images.join("DJI_0001.JPG");
        fs::write(&orphan, content).expect("orphan");
        orphans.push(orphan);
    }

    let scopes = std::collections::HashSet::from([
        ("p1".to_string(), "s1".to_string()),
        ("p2".to_string(), "s2".to_string()),
    ]);
    let removed = cleanup_orphaned_copies_older_than(
        &["/some/referenced.jpg".to_string()],
        &scopes,
        library.path(),
        std::time::Duration::ZERO,
    );
    assert_eq!(removed, 2);

    let trashed = trash_files(library.path());
    // One sweep batch, two files, both copies intact, same names kept.
    let batches: std::collections::HashSet<_> = trashed
        .iter()
        .filter_map(|path| path.strip_prefix(library.path().join(".trash")).ok())
        .map(|rel| rel.iter().next().map(|component| component.to_os_string()))
        .collect();
    assert_eq!(batches.len(), 1, "one batch folder per sweep");
    assert_eq!(
        trashed
            .iter()
            .filter(|path| path.file_name().and_then(|name| name.to_str()) == Some("DJI_0001.JPG"))
            .count(),
        2
    );
    let mut contents: Vec<String> = trashed
        .iter()
        .map(|path| fs::read_to_string(path).expect("content"))
        .collect();
    contents.sort();
    assert_eq!(contents, ["first one", "second two"]);
    assert!(orphans.iter().all(|path| !path.exists()));
}

#[test]
fn trash_keeps_session_relative_path() {
    let library = tempfile::tempdir().expect("library");
    let images = library
        .path()
        .join("projects")
        .join("px")
        .join("sessions")
        .join("sx")
        .join("images");
    fs::create_dir_all(&images).expect("layout");
    let orphan = images.join("DJI_0002.JPG");
    fs::write(&orphan, b"wanderer").expect("orphan");

    let scopes = std::collections::HashSet::from([("px".to_string(), "sx".to_string())]);
    let removed = cleanup_orphaned_copies_older_than(
        &["/some/referenced.jpg".to_string()],
        &scopes,
        library.path(),
        std::time::Duration::ZERO,
    );
    assert_eq!(removed, 1);
    let trashed = trash_files(library.path());
    assert_eq!(trashed.len(), 1);
    let relative = trashed[0]
        .strip_prefix(library.path())
        .expect("relative to library root");
    assert!(
        relative
            .to_string_lossy()
            .ends_with("sessions/sx/images/DJI_0002.JPG"),
        "orphan keeps its session-relative path: {relative:?}"
    );
}

#[cfg(unix)]
#[test]
fn trash_move_failure_leaves_source_and_no_partial_copy() {
    use std::os::unix::fs::PermissionsExt;
    let library = tempfile::tempdir().expect("library");
    let images = library
        .path()
        .join("projects")
        .join("px")
        .join("sessions")
        .join("sx")
        .join("images");
    fs::create_dir_all(&images).expect("layout");
    let orphan = images.join("DJI_0003.JPG");
    fs::write(&orphan, b"stuck").expect("orphan");
    // Read-only parent: the source can be linked elsewhere, but the final
    // `remove_file` must fail — the worst move outcome there is.
    fs::set_permissions(&images, std::fs::Permissions::from_mode(0o555)).expect("freeze");

    let scopes = std::collections::HashSet::from([("px".to_string(), "sx".to_string())]);
    let removed = cleanup_orphaned_copies_older_than(
        &["/some/referenced.jpg".to_string()],
        &scopes,
        library.path(),
        std::time::Duration::ZERO,
    );
    assert_eq!(removed, 0, "the move failed and nothing was counted");
    assert!(orphan.is_file(), "the source survived untouched");
    assert!(
        trash_files(library.path()).is_empty(),
        "no half-moved or partial file may be left in the trash"
    );

    fs::set_permissions(&images, std::fs::Permissions::from_mode(0o755)).expect("thaw");
}

#[test]
fn trash_batches_older_than_retention_are_purged() {
    let library = tempfile::tempdir().expect("library");
    let ancient = library.path().join(".trash").join("1000000-123");
    fs::create_dir_all(&ancient).expect("ancient batch");
    fs::write(ancient.join("orphan.JPG"), b"old copy").expect("file");
    let scopes = std::collections::HashSet::new();

    cleanup_orphaned_copies_older_than(
        &["/some/referenced.jpg".to_string()],
        &scopes,
        library.path(),
        std::time::Duration::ZERO,
    );

    assert!(!ancient.exists(), "retention purged the ancient batch");
}

#[test]
fn recent_trash_batches_are_kept() {
    let library = tempfile::tempdir().expect("library");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let fresh = library.path().join(".trash").join(format!("{now}-123"));
    fs::create_dir_all(&fresh).expect("fresh batch");
    let treasure = fresh.join("recoverable.JPG");
    fs::write(&treasure, b"recent copy").expect("file");
    let scopes = std::collections::HashSet::new();

    cleanup_orphaned_copies_older_than(
        &["/some/referenced.jpg".to_string()],
        &scopes,
        library.path(),
        std::time::Duration::ZERO,
    );

    assert!(
        treasure.is_file(),
        "a batch inside the retention window survives the sweep"
    );
}

#[test]
fn non_batch_entries_in_trash_are_ignored() {
    let library = tempfile::tempdir().expect("library");
    fs::create_dir_all(library.path().join(".trash")).expect("trash");
    // A stray file in .trash is not a batch folder: leave it alone.
    let stray = library.path().join(".trash").join("keep-me.txt");
    fs::write(&stray, b"not ours").expect("stray");
    let folder = library.path().join(".trash").join("1000000-notes");
    fs::create_dir_all(&folder).expect("non-batch folder");
    let scopes = std::collections::HashSet::new();

    cleanup_orphaned_copies_older_than(
        &["/some/referenced.jpg".to_string()],
        &scopes,
        library.path(),
        std::time::Duration::ZERO,
    );

    assert!(stray.is_file());
    assert!(
        folder.is_dir(),
        "a timestamp prefix alone does not identify a trash batch"
    );
}

#[test]
fn removing_session_files_deletes_copies_and_empty_folders() {
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let source = write_jpeg(source_dir.path(), "DJI_0009.JPG");
    run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[source]),
        false,
        |_, _, _| {},
    )
    .expect("import");

    let project_id = {
        let conn = db.lock().expect("db lock");
        crate::modules::module_01::get_session(&conn, session_id)
            .unwrap()
            .project_id
    };
    let project_dir = library.path().join("projects").join(project_id.to_string());
    assert!(remove_session_files(
        library.path(),
        &project_id.to_string(),
        &session_id.to_string()
    ));
    assert!(!project_dir.exists());
    // The library root itself is never removed.
    assert!(library.path().is_dir());
}

#[test]
fn rescue_fallback_reports_remaining_files() {
    let library = tempfile::tempdir().expect("library");
    let images = session_images_dir(library.path(), "p", "s");
    let batch = library.path().join(".trash/batch");
    let dest = batch.join("p/sessions/s/images");
    fs::create_dir_all(&dest).expect("trash folder");
    fs::write(dest.join("kept"), b"existing").expect("force rename fallback");
    fs::create_dir_all(images.join("nested")).expect("nested images");
    fs::write(images.join("nested/a.jpg"), b"rescued").expect("image");
    fs::write(images.join("b.jpg"), b"blocked").expect("second image");
    fs::create_dir_all(dest.join("b.jpg")).expect("occupied");
    // Block publication by replacing the nested target directory with a file.
    fs::write(dest.join("nested"), b"occupied").expect("collision");
    assert!(!rescue_session_into(library.path(), "p", "s", &batch));
    assert!(images.join("nested/a.jpg").exists());
    assert!(!images.join("b.jpg").exists());
    fs::remove_file(dest.join("nested")).expect("unblock");
    assert!(rescue_session_into(library.path(), "p", "s", &batch));
    assert!(!images.exists());
    assert_eq!(
        fs::read(dest.join("nested/a.jpg")).expect("rescued"),
        b"rescued"
    );
}

#[cfg(unix)]
#[test]
fn delete_session_moves_folder_to_trash_when_remove_fails() {
    use std::os::unix::fs::PermissionsExt;
    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    let source = write_jpeg(source_dir.path(), "DJI_0010.JPG");
    run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[source]),
        false,
        |_, _, _| {},
    )
    .expect("import");

    let project_id = {
        let conn = db.lock().expect("db lock");
        crate::modules::module_01::get_session(&conn, session_id)
            .unwrap()
            .project_id
    };
    let dest_dir = session_images_dir(
        library.path(),
        &project_id.to_string(),
        &session_id.to_string(),
    );
    // A read-only subfolder makes remove_dir_all fail part-way, leaving
    // the session folder empty-ish but the folder itself still writable.
    // Once the rows are gone the sweep never revisits this folder, so
    // without the rescue these files would be unreachable forever.
    let locked_sub = dest_dir.join("locked");
    fs::create_dir_all(&locked_sub).expect("sub folder");
    let locked_file = locked_sub.join("DJI_0001.JPG");
    fs::write(&locked_file, b"locked away").expect("file");
    fs::set_permissions(&locked_sub, std::fs::Permissions::from_mode(0o555))
        .expect("freeze sub folder");
    assert!(
        !remove_session_files(
            library.path(),
            &project_id.to_string(),
            &session_id.to_string()
        ),
        "the removal must fail for this scenario to exist"
    );

    // The rescue: the whole images folder moves into the current .trash
    // batch (rename succeeds because the folder itself is writable).
    assert!(trash_session_folder(
        library.path(),
        &project_id.to_string(),
        &session_id.to_string()
    ));
    let trashed = trash_files(library.path());
    assert!(!dest_dir.exists(), "emptied folder chain is pruned");
    assert!(
        trashed.iter().any(|path| path
            .to_string_lossy()
            .ends_with("images/locked/DJI_0001.JPG")),
        "rescued folder keeps its session-relative layout: {trashed:?}"
    );
    let rescued = trashed
        .iter()
        .find(|path| path.file_name().and_then(|name| name.to_str()) == Some("DJI_0001.JPG"))
        .expect("rescued file present");
    assert_eq!(fs::read(rescued).expect("content"), b"locked away");

    // Restore so the temp file cleanup can remove the frozen folder too.
    let rescued_parent = rescued.parent().expect("rescued sub folder");
    fs::set_permissions(rescued_parent, std::fs::Permissions::from_mode(0o755))
        .expect("thaw sub folder");
}

#[test]
fn session_dir_is_pure_and_nested() {
    let dir = session_images_dir(Path::new("/library"), "p1", "s1");
    assert_eq!(
        dir,
        PathBuf::from("/library/projects/p1/sessions/s1/images")
    );
}

#[test]
fn legacy_dng_row_is_not_analysis_ready() {
    let conn = file_db();
    init_schema(&conn).expect("schema");
    let session = seed_session(
        &conn,
        seed_project(&conn, "Test Project".to_string(), None)
            .expect("project")
            .id,
        None,
    )
    .expect("session");
    let legacy = Image {
        id: Uuid::new_v4(),
        session_id: session.id,
        file_path: "/originals/DJI.DNG".to_string(),
        location_lat: None,
        location_lon: None,
        captured_at: None,
        gps_altitude_m: None,
        width: None,
        height: None,
        format: Some("dng".to_string()),
        make: None,
        camera_model: None,
        source_path: None,
        content_hash: None,
        file_size: None,
        raw_sibling_id: None,
        analysis_ready: None,
        blur_score: None,
        is_blurry: None,
        heading_deg: None,
        exposure_status: None,
        focal_length_mm: None,
        focal_length_35mm: None,
        relative_altitude_m: None,
        gsd_m: None,
        gsd_source: None,
        footprint_bounds: None,
    };
    insert_image(&conn, &legacy).expect("legacy row");
    assert!(matches!(
        analysis_input(&store_for(&conn), legacy.id),
        Err(ImportFailure::Import(ImportError::NotAnalysisReady { .. }))
    ));
    assert_eq!(session.status, SessionStatus::Active);
}

#[test]
fn metadata_merge_fills_only_missing_fields() {
    let mut jpeg = ImageMetadata {
        format: Some(ImageFormat::Jpeg),
        width: Some(640),
        ..ImageMetadata::default()
    };
    let dng = ImageMetadata {
        format: Some(ImageFormat::Dng),
        width: Some(4000),
        height: Some(3000),
        gps_latitude: Some(-7.5),
        ..ImageMetadata::default()
    };
    fill_missing(&mut jpeg, &dng);
    assert_eq!(jpeg.width, Some(640), "present values are kept");
    assert_eq!(jpeg.height, Some(3000));
    assert_eq!(jpeg.gps_latitude, Some(-7.5));
    assert_eq!(jpeg.format, Some(ImageFormat::Jpeg));
}

/// A JPEG carrying EXIF `Make`/`Model` and an XMP packet, as a non-DJI
/// drone would write them.
fn write_tagged_jpeg(dir: &Path, name: &str, make: &str, model: &str, xmp: &str) -> PathBuf {
    let plain = fs::read(write_jpeg(dir, &format!("plain-{name}"))).expect("read plain jpeg");
    // TIFF (little endian): IFD0 with Make (0x010F) and Model (0x0110).
    let strings = [make, model];
    let data_start = 8 + 2 + 12 * strings.len() + 4;
    let mut tiff = vec![0x49, 0x49, 0x2A, 0x00];
    tiff.extend_from_slice(&8u32.to_le_bytes());
    tiff.extend_from_slice(&(strings.len() as u16).to_le_bytes());
    let mut data = Vec::new();
    for (tag, text) in [0x010Fu16, 0x0110].into_iter().zip(strings) {
        tiff.extend_from_slice(&tag.to_le_bytes());
        tiff.extend_from_slice(&2u16.to_le_bytes()); // ASCII
        tiff.extend_from_slice(&(text.len() as u32 + 1).to_le_bytes());
        tiff.extend_from_slice(&((data_start + data.len()) as u32).to_le_bytes());
        data.extend_from_slice(text.as_bytes());
        data.push(0);
    }
    tiff.extend_from_slice(&0u32.to_le_bytes());
    tiff.extend_from_slice(&data);
    let segment = |payload: Vec<u8>| {
        let mut out = vec![0xFF, 0xE1];
        out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
        out.extend_from_slice(&payload);
        out
    };
    let exif = segment([b"Exif\0\0".as_slice(), &tiff].concat());
    let xmp = segment([b"http://ns.adobe.com/xap/1.0/\0".as_slice(), xmp.as_bytes()].concat());
    let bytes = [&plain[..2], &exif, &xmp, &plain[2..]].concat();
    let path = dir.join(name);
    fs::write(&path, bytes).expect("write tagged jpeg");
    path
}

#[test]
fn import_applies_the_matching_drone_profile() {
    use crate::models::drone_profile::DroneProfileSource;
    use crate::modules::module_01::drone_profile_store::{
        migrate_drone_profile_schema, save_profile,
    };

    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let session_id = session(&db);
    {
        let conn = db.lock().expect("db lock");
        migrate_drone_profile_schema(&conn).expect("profile schema");
        save_profile(
            &conn,
            "schema: aap-drone-recipe/v1
drone: { make: Autel Robotics, model: XT705 }
recipe:
  - map: { from: 'XMP:Camera:Yaw', to: heading_deg }
  - offset: { field: heading_deg, add: 90 }
  - map: { from: 'XMP:Camera:AboveGround', to: relative_altitude_m }
",
            DroneProfileSource::User,
            "profile-1",
            "2026-12-12T00:00:00Z",
        )
        .expect("save profile");
    }
    let packet = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF><rdf:Description Camera:Yaw="300" Camera:AboveGround="+60.5"/></rdf:RDF></x:xmpmeta>"#;
    let autel = write_tagged_jpeg(
        source_dir.path(),
        "AUTEL.JPG",
        "Autel Robotics",
        "XT705",
        packet,
    );
    let other = write_tagged_jpeg(source_dir.path(), "OTHER.JPG", "Other Corp", "Z1", packet);

    let report = run_import(
        &db,
        library.path(),
        session_id,
        &sources(&[autel, other]),
        false,
        |_, _, _| {},
    )
    .expect("import");
    assert_eq!(report.imported_image_ids.len(), 2, "{:?}", report.rejected);

    let conn = db.lock().expect("db lock");
    let images = get_images_by_session(&conn, session_id).expect("images");
    let by_make = |make: &str| {
        images
            .iter()
            .find(|image| image.make.as_deref() == Some(make))
            .unwrap_or_else(|| panic!("no {make} image"))
    };
    let autel = by_make("Autel Robotics");
    assert_eq!(autel.heading_deg, Some(30.0));
    assert_eq!(autel.relative_altitude_m, Some(60.5));
    let other = by_make("Other Corp");
    assert_eq!(other.heading_deg, None);
    assert_eq!(other.relative_altitude_m, None);
}

#[test]
fn profiles_preview_and_apply_to_an_imported_session() {
    use crate::models::drone_profile::{CheckCode, CheckStatus, DroneProfileSource};
    use crate::modules::module_01::drone_profile_io::{
        apply_profiles_to_session, build_session_prompt, list_session_drones, preview_recipe,
    };
    use crate::modules::module_01::drone_profile_store::{
        migrate_drone_profile_schema, save_profile,
    };

    let source_dir = tempfile::tempdir().expect("source dir");
    let library = tempfile::tempdir().expect("library");
    let db = test_db();
    let store = store_for(&db.lock().unwrap());
    let session_id = session(&db);
    migrate_drone_profile_schema(&db.lock().unwrap()).expect("profile schema");
    let packet = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:Description Camera:Yaw="300" Camera:AboveGround="+60.5" Camera:SerialNumber="SN-9"/></x:xmpmeta>"#;
    let sources_list: Vec<PathBuf> = (0..2)
        .map(|i| {
            write_tagged_jpeg(
                source_dir.path(),
                &format!("A{i}.JPG"),
                "Autel Robotics",
                "XT705",
                // Distinct bytes, or the second file is a duplicate.
                &packet.replace("/>", &format!(" Camera:Index=\"{i}\"/>")),
            )
        })
        .collect();
    run_import(
        &db,
        library.path(),
        session_id,
        &sources(&sources_list),
        false,
        |_, _, _| {},
    )
    .expect("import");

    // Imported before any profile: telemetry missing.
    let drones = list_session_drones(&db.lock().unwrap(), &store, session_id).expect("drones");
    assert_eq!(drones.len(), 1);
    assert_eq!((drones[0].image_count, drones[0].missing_heading), (2, 2));
    assert!(drones[0].profile.is_none());

    let prompt =
        build_session_prompt(&db, &store, session_id, "Autel Robotics", "XT705").expect("prompt");
    assert!(
        prompt.contains("XMP:Camera:Yaw") && !prompt.contains("SN-9"),
        "{prompt}"
    );

    let recipe = "```yaml
schema: aap-drone-recipe/v1
drone: { make: Autel Robotics, model: XT705 }
recipe:
  - map: { from: 'XMP:Camera:Yaw', to: heading_deg }
  - map: { from: 'XMP:Camera:AboveGround', to: relative_altitude_m }
  - map: { from: 'XMP:Camera:Missing', to: gimbal_pitch_degree }
```";
    let preview = preview_recipe(&db, &store, session_id, recipe).expect("preview");
    assert_eq!((preview.matched_images, preview.sampled_images), (2, 2));
    // The synthetic images are 8 px wide, so 60 m altitude gives a GSD of
    // metres per pixel: the check must refuse it.
    let gsd = preview
        .checks
        .iter()
        .find(|c| c.code == CheckCode::GsdRange)
        .unwrap();
    assert_eq!(gsd.status, CheckStatus::Fail);
    assert_eq!(preview.status, CheckStatus::Fail);
    assert_eq!(preview.notes.len(), 1);
    assert_eq!((preview.notes[0].step, preview.notes[0].images), (3, 2));
    let notes = preview
        .checks
        .iter()
        .find(|c| c.code == CheckCode::StepNotes)
        .unwrap();
    assert_eq!(notes.status, CheckStatus::Warn);
    // A dry run stores nothing.
    assert!(
        list_session_drones(&db.lock().unwrap(), &store, session_id).unwrap()[0]
            .profile
            .is_none()
    );

    save_profile(
        &db.lock().unwrap(),
        recipe,
        DroneProfileSource::User,
        "p1",
        "2026-12-12T00:00:00Z",
    )
    .expect("save");
    let report = apply_profiles_to_session(&db, &store, session_id).expect("apply");
    assert_eq!(
        (report.updated, report.unmatched, report.unreadable),
        (2, 0, 0)
    );
    let images = get_images_by_session(&db.lock().unwrap(), session_id).unwrap();
    assert!(images
        .iter()
        .all(|i| i.heading_deg == Some(300.0) && i.relative_altitude_m == Some(60.5)));
    // GSD was re-estimated (implausible for 8 px images, so "unavailable").
    assert!(images
        .iter()
        .all(|i| i.gsd_source.as_deref() == Some("unavailable")));
    // Running it again changes nothing.
    assert_eq!(
        apply_profiles_to_session(&db, &store, session_id)
            .unwrap()
            .updated,
        2
    );
    assert_eq!(
        get_images_by_session(&db.lock().unwrap(), session_id).unwrap(),
        images
    );
}
