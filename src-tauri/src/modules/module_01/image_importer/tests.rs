use super::pairing::NameFolding;
use super::*;
use crate::modules::module_01::metadata_extractor::REQUIRED_METADATA_FIELDS;

fn candidate(id: &str) -> ImportCandidate {
    ImportCandidate {
        id: id.to_string(),
        source_path: format!("/photos/{id}.jpg"),
        file_name: format!("{id}.jpg"),
        header: vec![0xFF, 0xD8, 0xFF, 0xE0],
        content_hash: ContentHash(format!("hash-{id}")),
    }
}

fn candidate_named(id: &str, source_path: &str, file_name: &str, hash: &str) -> ImportCandidate {
    ImportCandidate {
        id: id.to_string(),
        source_path: source_path.to_string(),
        file_name: file_name.to_string(),
        header: vec![0xFF, 0xD8, 0xFF, 0xE0],
        content_hash: ContentHash(hash.to_string()),
    }
}

fn import_request(candidates: Vec<ImportCandidate>) -> ImportRequest {
    ImportRequest {
        from_folder: false,
        session: SessionTarget::New {
            id: "session-1".to_string(),
            label: "Session".to_string(),
        },
        candidates,
    }
}

fn complete_metadata() -> ImageMetadata {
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
fn flags_only_incomplete_in_import_order() {
    let imported = vec![candidate("a"), candidate("b"), candidate("c")];
    let metadata: HashMap<String, ImageMetadata> = [
        ("a".to_string(), complete_metadata()),
        (
            "b".to_string(),
            ImageMetadata {
                date_time_original: None,
                ..complete_metadata()
            },
        ),
        // "c" has no entry: never extracted (unknown) — skipped, not flagged.
    ]
    .into_iter()
    .collect();

    let flags = flag_incomplete_metadata(&imported, &metadata);
    assert_eq!(flags.len(), 1);
    assert_eq!(flags[0].candidate_id, "b");
    assert_eq!(flags[0].source_path, "/photos/b.jpg");
    assert_eq!(flags[0].missing, vec!["date_time_original".to_string()]);
}

#[test]
fn absent_metadata_means_unknown_not_flagged() {
    // Stub-era scenario: extraction unavailable, so the map is empty.
    // Nothing is reported "incomplete" — completeness cannot be judged.
    let imported = vec![candidate("a"), candidate("b")];
    assert!(flag_incomplete_metadata(&imported, &HashMap::new()).is_empty());
}

#[test]
fn default_metadata_flags_every_required_field() {
    // Corrupt/unreadable convention: the I/O layer records
    // `ImageMetadata::default()` when extraction was attempted but
    // failed, so the candidate is flagged with all required fields.
    let imported = vec![candidate("a")];
    let metadata: HashMap<String, ImageMetadata> = [("a".to_string(), ImageMetadata::default())]
        .into_iter()
        .collect();
    let flags = flag_incomplete_metadata(&imported, &metadata);
    assert_eq!(flags.len(), 1);
    assert_eq!(
        flags[0].missing,
        REQUIRED_METADATA_FIELDS
            .iter()
            .map(|name| (*name).to_string())
            .collect::<Vec<_>>()
    );
}

#[test]
fn empty_when_all_complete_or_no_imports() {
    let imported = vec![candidate("a")];
    let metadata: HashMap<String, ImageMetadata> = [("a".to_string(), complete_metadata())]
        .into_iter()
        .collect();
    assert!(flag_incomplete_metadata(&imported, &metadata).is_empty());
    assert!(flag_incomplete_metadata(&[], &HashMap::new()).is_empty());
}

#[test]
fn identical_files_sharing_a_name_are_duplicates_not_a_conflict() {
    // The same photo picked from two folders: no rename prompt, the
    // second is a plain duplicate of the first.
    let request = import_request(vec![
        candidate_named("a", "/in/a/x.jpg", "x.jpg", "H"),
        candidate_named("b", "/in/b/x.jpg", "x.jpg", "H"),
    ]);
    let report = import_images(&request, &[]).expect("import runs");
    assert_eq!(report.imported_image_ids, vec!["a".to_string()]);
    assert_eq!(report.duplicates.len(), 1);
    assert_eq!(report.duplicates[0].source_path, "/in/b/x.jpg");
    assert_eq!(report.duplicates[0].existing_image_id, "a");
}

#[test]
fn known_duplicate_with_conflicting_name_is_a_duplicate() {
    let request = import_request(vec![candidate_named("a", "/in/a.jpg", "x.jpg", "H")]);
    let known = vec![("old".to_string(), ContentHash("H".to_string()))];
    let report = import_images(&request, &known).expect("import runs");
    assert!(report.imported_image_ids.is_empty());
    assert_eq!(report.duplicates[0].existing_image_id, "old");
}

#[test]
fn first_stored_image_keeps_the_hash_and_invalid_candidates_are_rejected() {
    let request = import_request(vec![
        candidate_named("invalid", "/in/bad.jpg", "..", "H"),
        candidate_named("valid", "/in/good.jpg", "good.jpg", "H"),
    ]);
    let known = [
        ("first".to_string(), ContentHash("H".to_string())),
        ("second".to_string(), ContentHash("H".to_string())),
    ];

    let report = import_images(&request, &known).expect("import runs");

    assert!(report.imported_image_ids.is_empty());
    assert_eq!(report.duplicates.len(), 1);
    assert_eq!(report.duplicates[0].existing_image_id, "first");
    assert!(matches!(
        report.rejected.as_slice(),
        [RejectedFile {
            reason: ImportError::InvalidFileName { .. },
            ..
        }]
    ));
}

#[test]
fn first_claimant_wins_without_conflicts() {
    let request = import_request(vec![
        candidate_named("x", "/in/x.jpg", "x.jpg", "H"),
        candidate_named("y", "/in/y.jpg", "y.jpg", "H"),
    ]);
    let report = import_images(&request, &[]).expect("import runs");
    assert_eq!(report.imported_image_ids, vec!["x".to_string()]);
    assert_eq!(report.duplicates.len(), 1);
    assert_eq!(report.duplicates[0].existing_image_id, "x".to_string());
}

#[test]
fn identical_later_file_is_a_duplicate_even_with_a_conflicting_name() {
    // The earlier claimant owns the hash. A (conflicting name, identical
    // content) is a duplicate of B, so it is neither held back nor a
    // conflict candidate.
    let request = import_request(vec![
        candidate_named("b", "/in/b.jpg", "y.jpg", "H"),
        candidate_named("a", "/in/a.jpg", "x.jpg", "H"),
    ]);
    let report = import_images(&request, &[]).expect("import runs");
    assert_eq!(report.imported_image_ids, vec!["b".to_string()]);
    assert_eq!(report.duplicates.len(), 1);
}

#[test]
fn invalid_file_names_rejected_with_dedicated_reason() {
    let request = import_request(vec![
        candidate_named("empty", "/in/a.jpg", "", "H1"),
        candidate_named("dot", "/in/b.jpg", ".", "H2"),
        candidate_named("dotdot", "/in/c.jpg", "..", "H3"),
        candidate_named("trailing", "/in/d.jpg", "photos/", "H4"),
        candidate_named("ok", "/in/e.jpg", "e.jpg", "H5"),
    ]);
    let report = import_images(&request, &[]).expect("import runs");
    // Only the well-named file imports; invalid names never reach
    // conflict or duplicate detection.
    assert_eq!(report.imported_image_ids, vec!["ok".to_string()]);
    assert!(report.duplicates.is_empty());
    assert_eq!(
        report
            .rejected
            .iter()
            .map(|r| r.reason.clone())
            .collect::<Vec<_>>(),
        vec![
            ImportError::InvalidFileName {
                path: "/in/a.jpg".to_string(),
            },
            ImportError::InvalidFileName {
                path: "/in/b.jpg".to_string(),
            },
            ImportError::InvalidFileName {
                path: "/in/c.jpg".to_string(),
            },
            ImportError::InvalidFileName {
                path: "/in/d.jpg".to_string(),
            },
        ]
    );
}

#[test]
fn empty_content_hash_is_rejected_not_deduplicated() {
    let request = import_request(vec![
        candidate_named("a", "/in/a.jpg", "a.jpg", ""),
        candidate_named("b", "/in/b.jpg", "b.jpg", ""),
        candidate_named("c", "/in/c.jpg", "c.jpg", "H"),
    ]);
    let report = import_images(&request, &[]).expect("import runs");
    assert_eq!(report.imported_image_ids, vec!["c".to_string()]);
    assert!(report.duplicates.is_empty());
    assert_eq!(
        report
            .rejected
            .iter()
            .map(|r| r.reason.clone())
            .collect::<Vec<_>>(),
        vec![
            ImportError::MissingContentHash {
                path: "/in/a.jpg".to_string()
            },
            ImportError::MissingContentHash {
                path: "/in/b.jpg".to_string()
            },
        ]
    );
}

#[test]
fn empty_known_hash_does_not_match_anything() {
    let request = import_request(vec![candidate_named("a", "/in/a.jpg", "a.jpg", "H")]);
    let known = vec![("old".to_string(), ContentHash(String::new()))];
    let report = import_images(&request, &known).expect("import runs");
    assert_eq!(report.imported_image_ids, vec!["a".to_string()]);
    assert!(report.duplicates.is_empty());
}

#[test]
fn pairs_same_stem_jpeg_and_dng() {
    let candidates = vec![
        candidate_named("j", "/in/DJI_1.JPG", "DJI_1.JPG", "h1"),
        candidate_named("d", "/in/DJI_1.DNG", "DJI_1.DNG", "h2"),
        candidate_named("lonely", "/in/DJI_2.JPG", "DJI_2.JPG", "h3"),
    ];
    assert_eq!(
        pair_raw_siblings(&candidates, NameFolding::Exact),
        vec![("j".to_string(), "d".to_string())]
    );
}

#[test]
fn pairing_respects_folding_and_ignores_ambiguous_stems() {
    let candidates = vec![
        candidate_named("upper", "/in/IMG_1.JPG", "IMG_1.JPG", "h1"),
        candidate_named("lower", "/in/img_1.dng", "img_1.dng", "h2"),
        candidate_named("a", "/in/two.jpg", "two.jpg", "h3"),
        candidate_named("b", "/in/two.jpeg", "two.jpeg", "h4"),
        candidate_named("c", "/in/two.dng", "two.dng", "h5"),
    ];
    assert!(pair_raw_siblings(&candidates, NameFolding::Exact).is_empty());
    assert_eq!(
        pair_raw_siblings(&candidates, NameFolding::Ntfs),
        vec![("upper".to_string(), "lower".to_string())],
        "two JPEGs for one stem stay unpaired"
    );
}

#[test]
fn pairing_requires_the_same_stem_not_just_the_same_folder() {
    let candidates = vec![
        candidate_named("j", "/in/A.JPG", "A.JPG", "h1"),
        candidate_named("d", "/in/B.DNG", "B.DNG", "h2"),
    ];
    assert!(pair_raw_siblings(&candidates, NameFolding::Exact).is_empty());
}

#[test]
fn folding_for_os_matches_the_platform_default() {
    let expected = if cfg!(target_os = "windows") {
        NameFolding::Ntfs
    } else if cfg!(target_os = "macos") {
        NameFolding::Apfs
    } else {
        NameFolding::Exact
    };
    assert_eq!(folding_for_os(), expected);
}
