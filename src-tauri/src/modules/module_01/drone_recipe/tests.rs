use super::*;
use crate::models::drone_profile::RecipeNoteCode;

const AUTEL: &str = r#"
schema: aap-drone-recipe/v1
drone:
  make: "  Autel   Robotics "
  model: XT705
  firmware: ""
recipe:
  - map: { from: "XMP:Camera:Yaw", to: heading_deg }
  - offset: { field: heading_deg, add: 90 }
  - map: { from: "XMP:Camera:AboveGround", to: relative_altitude_m }
  - scale: { field: relative_altitude_m, by: 0.3048 }
  - focal_35mm_from_sensor: { sensor_width_mm: 13.2 }
"#;

fn tags(pairs: &[(&str, &str)]) -> RawTags {
    pairs
        .iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

fn autel_metadata() -> ImageMetadata {
    ImageMetadata {
        make: Some("Autel Robotics".into()),
        camera_model_name: Some("XT705".into()),
        focal_length_mm: Some(4.4),
        ..ImageMetadata::default()
    }
}

#[test]
fn parses_and_normalises_a_recipe() {
    let doc = parse_recipe(AUTEL).expect("valid recipe");
    assert_eq!(doc.drone.make, "Autel   Robotics");
    assert_eq!(doc.drone.firmware, None);
    assert_eq!(doc.recipe.len(), 5);
}

#[test]
fn accepts_a_markdown_fenced_reply() {
    let fenced = format!("Here you go:\n```yaml\n{AUTEL}\n```");
    // Text before the fence is not stripped: only a reply that *is* a fence.
    assert!(parse_recipe(&fenced).is_err());
    let fenced = format!("```yaml\n{AUTEL}\n```\n");
    assert!(parse_recipe(&fenced).is_ok());
}

#[test]
fn canonical_yaml_round_trips() {
    let doc = parse_recipe(AUTEL).unwrap();
    let yaml = recipe_to_yaml(&doc).unwrap();
    assert!(yaml.contains("map:"), "steps are singleton maps: {yaml}");
    assert_eq!(parse_recipe(&yaml).unwrap(), doc);
}

#[test]
fn rejects_with_stable_codes() {
    let cases = [
        ("schema: [unclosed", RecipeErrorCode::InvalidYaml),
        ("schema: aap-drone-recipe/v1\ndrone: {make: A, model: B}\nrecipe:\n  - rm_rf: {}\n", RecipeErrorCode::InvalidRecipe),
        ("schema: aap-drone-recipe/v9\ndrone: {make: A, model: B}\nrecipe:\n  - offset: {field: heading_deg, add: 1}\n", RecipeErrorCode::UnsupportedSchema),
        ("schema: aap-drone-recipe/v1\ndrone: {make: ' ', model: B}\nrecipe:\n  - offset: {field: heading_deg, add: 1}\n", RecipeErrorCode::MissingIdentity),
        ("schema: aap-drone-recipe/v1\ndrone: {make: A, model: B}\nrecipe: []\n", RecipeErrorCode::EmptyRecipe),
        ("schema: aap-drone-recipe/v1\ndrone: {make: A, model: B}\nrecipe:\n  - scale: {field: heading_deg, by: 0}\n", RecipeErrorCode::InvalidValue),
        ("schema: aap-drone-recipe/v1\ndrone: {make: A, model: B}\nrecipe:\n  - copy: {from: heading_deg, to: heading_deg}\n", RecipeErrorCode::SameField),
        ("schema: aap-drone-recipe/v1\ndrone: {make: A, model: B}\nrecipe:\n  - map: {from: X, to: date_time_original}\n", RecipeErrorCode::InvalidRecipe),
        ("schema: aap-drone-recipe/v1\ndrone: {make: A, model: B, extra: 1}\nrecipe:\n  - offset: {field: heading_deg, add: 1}\n", RecipeErrorCode::InvalidRecipe),
    ];
    for (text, code) in cases {
        let err = parse_recipe(text).expect_err(text);
        assert_eq!(err.code, code, "{text}: {err}");
    }
}

#[test]
fn step_errors_carry_the_step_number() {
    let text = "schema: aap-drone-recipe/v1\ndrone: {make: A, model: B}\nrecipe:\n  - offset: {field: heading_deg, add: 1}\n  - focal_35mm_from_sensor: {sensor_width_mm: 0}\n";
    let err = parse_recipe(text).unwrap_err();
    assert_eq!(
        (err.code, err.step),
        (RecipeErrorCode::InvalidValue, Some(2))
    );
}

#[test]
fn too_many_steps_are_refused() {
    let steps = "  - offset: {field: heading_deg, add: 1}\n".repeat(MAX_RECIPE_STEPS + 1);
    let text =
        format!("schema: aap-drone-recipe/v1\ndrone: {{make: A, model: B}}\nrecipe:\n{steps}");
    assert_eq!(
        parse_recipe(&text).unwrap_err().code,
        RecipeErrorCode::TooManySteps
    );
}

#[test]
fn applies_map_offset_scale_and_focal() {
    let doc = parse_recipe(AUTEL).unwrap();
    let image_tags = tags(&[
        ("XMP:Camera:Yaw", "+300.5"),
        ("XMP:Camera:AboveGround", "200"),
    ]);
    let out = apply_recipe(&doc.recipe, &image_tags, &autel_metadata());
    assert!(out.notes.is_empty(), "{:?}", out.notes);
    // 300.5 + 90 wraps to 30.5.
    assert!((out.metadata.heading_deg.unwrap() - 30.5).abs() < 1e-9);
    assert!((out.metadata.relative_altitude_m.unwrap() - 60.96).abs() < 1e-9);
    // 4.4 × 36 / 13.2 = 12.
    assert_eq!(out.metadata.focal_length_35mm, Some(12));
}

#[test]
fn missing_tags_leave_fields_and_add_notes() {
    let doc = parse_recipe(AUTEL).unwrap();
    let image_tags = tags(&[("XMP:Camera:Yaw", "north")]);
    let metadata = ImageMetadata {
        focal_length_mm: None,
        ..autel_metadata()
    };
    let out = apply_recipe(&doc.recipe, &image_tags, &metadata);
    let codes: Vec<_> = out
        .notes
        .iter()
        .map(|note| (note.code, note.step))
        .collect();
    assert_eq!(
        codes,
        vec![
            (RecipeNoteCode::TagNotNumeric, 1),
            (RecipeNoteCode::FieldEmpty, 2),
            (RecipeNoteCode::TagNotFound, 3),
            (RecipeNoteCode::FieldEmpty, 4),
            (RecipeNoteCode::FieldEmpty, 5),
        ]
    );
    assert_eq!(out.metadata, metadata);
}

#[test]
fn if_missing_keeps_existing_values() {
    let steps = vec![
        RecipeStep::Copy {
            from: RecipeField::GimbalYawDegree,
            to: RecipeField::HeadingDeg,
            if_missing: true,
        },
        RecipeStep::Map {
            from: "EXIF:FocalLength".into(),
            to: RecipeField::FocalLengthMm,
            if_missing: true,
        },
    ];
    let metadata = ImageMetadata {
        heading_deg: Some(10.0),
        gimbal_yaw_degree: Some(-90.0),
        focal_length_mm: Some(8.0),
        ..ImageMetadata::default()
    };
    let out = apply_recipe(&steps, &tags(&[("EXIF:FocalLength", "4.3")]), &metadata);
    assert_eq!(out.metadata, metadata);
    assert!(out.notes.is_empty());

    let empty = ImageMetadata {
        gimbal_yaw_degree: Some(-90.0),
        ..ImageMetadata::default()
    };
    let out = apply_recipe(&steps, &tags(&[("exif:focallength", "43/10")]), &empty);
    assert_eq!(out.metadata.heading_deg, Some(270.0));
    assert!((out.metadata.focal_length_mm.unwrap() - 4.3).abs() < 1e-6);
}

#[test]
fn out_of_range_values_are_not_written() {
    let steps = vec![RecipeStep::Map {
        from: "EXIF:FocalLength".into(),
        to: RecipeField::FocalLengthMm,
        if_missing: false,
    }];
    let out = apply_recipe(
        &steps,
        &tags(&[("EXIF:FocalLength", "-4")]),
        &ImageMetadata::default(),
    );
    assert_eq!(out.metadata.focal_length_mm, None);
    assert_eq!(out.notes[0].code, RecipeNoteCode::ValueOutOfRange);
}

#[test]
fn yaw_is_normalised_only_when_written() {
    let steps = vec![RecipeStep::Offset {
        field: RecipeField::FlightYawDegree,
        add: 200.0,
    }];
    let metadata = ImageMetadata {
        flight_yaw_degree: Some(170.0),
        gimbal_yaw_degree: Some(500.0),
        ..ImageMetadata::default()
    };
    let out = apply_recipe(&steps, &RawTags::new(), &metadata);
    assert_eq!(out.metadata.flight_yaw_degree, Some(10.0));
    assert_eq!(out.metadata.gimbal_yaw_degree, Some(500.0));
}

#[test]
fn parses_tag_numbers() {
    assert_eq!(parse_tag_number(" +60.20 "), Some(60.2));
    assert_eq!(parse_tag_number("43/10"), Some(4.3));
    assert_eq!(parse_tag_number("4.3 mm"), Some(4.3));
    assert_eq!(parse_tag_number("1/0"), None);
    assert_eq!(parse_tag_number("NaN"), None);
    assert_eq!(parse_tag_number("north"), None);
}

fn prepared(id: &str, firmware: Option<&str>) -> PreparedProfile {
    let mut doc = parse_recipe(AUTEL).unwrap();
    doc.drone.firmware = firmware.map(str::to_string);
    prepare_profile(id, &doc)
}

#[test]
fn selects_the_firmware_specific_profile_first() {
    let profiles = vec![prepared("any", None), prepared("pinned", Some("V1.2"))];
    let pick = |firmware| {
        select_profile(&profiles, Some("autel robotics"), Some(" XT705"), firmware)
            .map(|profile| profile.id.as_str())
    };
    assert_eq!(pick(Some("v1.2")), Some("pinned"));
    assert_eq!(pick(Some("v9")), Some("any"));
    assert_eq!(pick(None), Some("any"));
    assert_eq!(
        select_profile(&profiles, Some("DJI"), Some("XT705"), None),
        None
    );
    assert_eq!(select_profile(&profiles, None, Some("XT705"), None), None);
}

#[test]
fn unmatched_images_are_untouched() {
    let profiles = vec![prepared("any", None)];
    let dji = ImageMetadata {
        make: Some("DJI".into()),
        camera_model_name: Some("FC6310".into()),
        ..ImageMetadata::default()
    };
    let image_tags = tags(&[("XMP:Camera:Yaw", "10")]);
    assert_eq!(
        apply_matching_profile(&profiles, &image_tags, dji.clone()),
        dji
    );
    let applied = apply_matching_profile(&profiles, &image_tags, autel_metadata());
    assert_eq!(applied.heading_deg, Some(100.0));
}
