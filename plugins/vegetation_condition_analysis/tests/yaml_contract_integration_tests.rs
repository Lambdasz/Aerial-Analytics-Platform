use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use vegetation_condition::controllers::{
    discover_image_assets, healthcheck_info, load_manifest_metadata, parse_experiment_cli,
    parse_main_cli, run_analysis, ExperimentCliAction, MainCliAction,
};

fn with_temp_dir(tag: &str, body: fn(&Path)) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "aap_m6_it_{}_{}_{}",
        tag,
        std::process::id(),
        stamp
    ));
    fs::create_dir_all(&dir).expect("create temp test dir");
    body(&dir);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn plugin_yaml_contract_exists_without_manifest_json_and_uses_valid_layer_types() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let yaml_path = root.join("plugin.yaml");
    assert!(yaml_path.is_file(), "plugin.yaml must exist");
    assert!(
        !root.join("manifest.json").exists(),
        "manifest.json must stay removed"
    );

    let raw = fs::read_to_string(&yaml_path).expect("read plugin.yaml");
    let doc: Value = serde_yaml::from_str(&raw).expect("parse plugin.yaml");
    assert_eq!(doc["manifest_version"], 1);
    assert_eq!(doc["metadata"]["id"], "vegetation-condition-analysis");

    let mask_opts = doc["parameters"]
        .as_array()
        .and_then(|arr| arr.iter().find(|p| p["name"] == "mask_source"))
        .and_then(|p| p["options"].as_array())
        .expect("mask_source options");
    let opt_strs: Vec<&str> = mask_opts.iter().filter_map(Value::as_str).collect();
    assert_eq!(opt_strs, vec!["auto", "module4", "file"]);

    let artifacts = doc["outputs"]["artifacts"]
        .as_array()
        .expect("artifacts list");
    assert!(artifacts
        .iter()
        .filter(|a| a["type"] == "vector")
        .all(|a| a["layer_hint"]["layer_type"] == "polygon_boundary"));

    let (id, version) = load_manifest_metadata();
    assert_eq!(id, "vegetation-condition-analysis");
    assert_eq!(version, env!("CARGO_PKG_VERSION"));
    assert_eq!(healthcheck_info()["status"], "healthy");
}

#[test]
fn cli_parsers_handle_main_and_experiment_flags_purely() {
    let main_exec = parse_main_cli(&[
        "--input".into(),
        "payload.yaml".into(),
        "--output".into(),
        "result.yaml".into(),
    ]);
    assert!(matches!(main_exec, MainCliAction::Execute { .. }));
    assert!(matches!(parse_main_cli(&[]), MainCliAction::Help));

    let exp_m4 = parse_experiment_cli(&[
        "--mask-source".into(),
        "module4".into(),
        "--method".into(),
        "VARI".into(),
    ])
    .expect("module4 cli");
    assert!(matches!(exp_m4, ExperimentCliAction::Run { .. }));
    assert!(parse_experiment_cli(&["--mask-source".into(), "bad".into()]).is_err());
}

#[test]
fn run_analysis_executes_yaml_payload_in_auto_and_module4_modes() {
    with_temp_dir("yaml_exec", |dir| {
        let img_path = dir.join("sample.png");
        let img = image::RgbImage::from_fn(4, 4, |_, _| image::Rgb([30, 160, 30]));
        img.save(&img_path).expect("save synthetic green image");

        let out_dir = dir.join("out");
        let auto_payload = dir.join("payload_auto.yaml");
        let auto_result = dir.join("result_auto.yaml");
        let auto_yaml = format!(
            "execution_id: exec_auto\noutput_dir: {}\ntarget:\n  granularity: single_image\n  image_path: {}\n  mime_type: image/png\n  metadata:\n    resolution: [4, 4]\n    gps: {{ lat: 29.76, lon: 115.97 }}\n    altitude: 120.0\nparameters:\n  mask_source: auto\n  grid_size: 2\n",
            serde_yaml::to_string(&out_dir.to_string_lossy().into_owned()).unwrap().trim(),
            serde_yaml::to_string(&img_path.to_string_lossy().into_owned()).unwrap().trim(),
        );
        fs::write(&auto_payload, auto_yaml).expect("write auto payload yaml");

        assert_eq!(
            run_analysis(
                &auto_payload.to_string_lossy(),
                &auto_result.to_string_lossy()
            ),
            0
        );
        let parsed: Value =
            serde_yaml::from_str(&fs::read_to_string(&auto_result).expect("read auto result yaml"))
                .expect("parse auto result yaml");
        assert_eq!(parsed["status"], "success");
        assert_eq!(parsed["metrics"]["total_pixels"], 16);
        assert_eq!(parsed["metrics"]["vegetation_pixels"], 16);
        assert_eq!(parsed["metrics"]["grid_cells"], 4);
        assert!(out_dir.join("exec_auto_condition_map.png").is_file());
        assert!(out_dir
            .join("exec_auto_condition_zonation.geojson")
            .is_file());

        let m4_payload = dir.join("payload_m4.yaml");
        let m4_result = dir.join("result_m4.yaml");
        let m4_yaml = format!(
            "execution_id: exec_m4\noutput_dir: {}\ntarget:\n  granularity: single_image\n  image_path: {}\n  mime_type: image/png\n  metadata:\n    resolution: [4, 4]\nparameters:\n  mask_source: module4\n  module4_method: ExG\n  module4_threshold: 0.1\n  grid_size: 2\n",
            serde_yaml::to_string(&out_dir.to_string_lossy().into_owned()).unwrap().trim(),
            serde_yaml::to_string(&img_path.to_string_lossy().into_owned()).unwrap().trim(),
        );
        fs::write(&m4_payload, m4_yaml).expect("write m4 payload yaml");

        assert_eq!(
            run_analysis(&m4_payload.to_string_lossy(), &m4_result.to_string_lossy()),
            0
        );
        let m4_parsed: Value =
            serde_yaml::from_str(&fs::read_to_string(&m4_result).expect("read m4 result yaml"))
                .expect("parse m4 result yaml");
        assert_eq!(m4_parsed["metrics"]["vegetation_pixels"], 16);
        assert!(discover_image_assets(dir)
            .iter()
            .any(|p| p.ends_with("sample.png")));
    });
}

#[test]
fn run_analysis_missing_payload_writes_failure_yaml() {
    with_temp_dir("missing", |dir| {
        let missing = dir.join("missing.yaml");
        let result = dir.join("failure.yaml");
        assert_eq!(
            run_analysis(&missing.to_string_lossy(), &result.to_string_lossy()),
            1
        );
        let parsed: Value =
            serde_yaml::from_str(&fs::read_to_string(&result).expect("read failure yaml"))
                .expect("parse failure yaml");
        assert_eq!(parsed["status"], "failure");
        assert!(parsed["error"].as_str().is_some());
    });
}
