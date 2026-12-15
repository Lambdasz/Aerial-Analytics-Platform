use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{fs, path::Path};

use image::{Rgb, RgbImage};
use serde_json::{json, Value};

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "rgb-vegetation-yaml-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).expect("create test directory");
        Self(path)
    }

    fn run(&self, args: &[&Path]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_main"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .expect("execute vegetation plugin")
    }

    fn analyze(&self, input: &Path, output: &Path) -> std::process::Output {
        self.run(&[Path::new("--input"), input, Path::new("--output"), output])
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn cli_reads_block_yaml_and_writes_results_with_artifacts() {
    let dir = TestDir::new();
    let image = dir.0.join("input.png");
    let input = dir.0.join("payload.yaml");
    let output = dir.0.join("result.yaml");
    RgbImage::from_fn(2, 2, |x, _| {
        if x == 0 {
            Rgb([0, 255, 0])
        } else {
            Rgb([100, 100, 100])
        }
    })
    .save(&image)
    .unwrap();

    for method in ["ExG", "ExR", "VARI", "VDVI", "RGRI", "RGBVI"] {
        let payload = json!({
            "execution_id": format!("yaml-{method}"),
            "output_dir": dir.0,
            "target": { "image_path": image },
            "parameters": { "method": method, "threshold_value": "auto" },
        });
        let yaml = serde_yaml::to_string(&payload).unwrap();
        assert!(!yaml.starts_with('{'));
        fs::write(&input, yaml).unwrap();

        let run = dir.analyze(&input, &output);
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        let text = fs::read_to_string(&output).unwrap();
        assert!(!text.trim_start().starts_with('{'));
        let result: Value = serde_yaml::from_str(&text).unwrap();
        assert_eq!(result["status"], "success");
        assert_eq!(result["execution_id"], payload["execution_id"]);
        assert_eq!(result["metrics"]["method_used"], method);
        assert_eq!(result["metrics"]["green_coverage"], 2);
        for name in ["vegetation_mask", "detection_overlay"] {
            let path = result["artifacts"][name]["file_path"].as_str().unwrap();
            let artifact = image::open(path).unwrap();
            assert_eq!((artifact.width(), artifact.height()), (2, 2));
        }
    }
}

#[test]
fn cli_writes_yaml_failure_for_invalid_or_non_mapping_payloads() {
    let dir = TestDir::new();
    let input = dir.0.join("payload.yaml");
    let output = dir.0.join("result.yaml");
    for bad_input in ["", "- unexpected", "target: ["] {
        fs::write(&input, bad_input).unwrap();
        assert_eq!(dir.analyze(&input, &output).status.code(), Some(1));
        let text = fs::read_to_string(&output).unwrap();
        assert!(!text.trim_start().starts_with('{'));
        let result: Value = serde_yaml::from_str(&text).unwrap();
        assert_eq!(result["status"], "failure");
        assert!(result["error"].as_str().is_some_and(|s| !s.is_empty()));
    }
}

#[test]
fn healthcheck_reads_metadata_from_plugin_yaml() {
    let dir = TestDir::new();
    fs::write(
        dir.0.join("plugin.yaml"),
        "metadata:\n  id: yaml-test-plugin\n  version: '9.8.7'\n",
    )
    .unwrap();

    let run = dir.run(&[Path::new("--healthcheck")]);
    assert!(run.status.success());
    let result: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(result["status"], "healthy");
    assert_eq!(result["plugin_id"], "yaml-test-plugin");
    assert_eq!(result["version"], "9.8.7");
}

#[test]
fn aoi_polygon_limits_metrics_and_leaves_the_outside_transparent() {
    let dir = TestDir::new();
    let image_path = dir.0.join("half_green.png");
    // Green everywhere: only the AOI can make a pixel count as outside.
    RgbImage::from_pixel(10, 10, Rgb([10, 200, 10]))
        .save(&image_path)
        .expect("write test image");
    let input = dir.0.join("payload.yaml");
    let output = dir.0.join("result.yaml");
    let payload = json!({
        "execution_id": "aoi",
        "output_dir": dir.0,
        "target": {"image_path": image_path, "mime_type": "image/png"},
        "parameters": {"image_bounds": [0.0, 0.0, 10.0, 10.0]},
        "aoi": {"geometry": {
            "type": "Polygon",
            "coordinates": [[[0.0, 0.0], [5.0, 0.0], [5.0, 10.0], [0.0, 10.0], [0.0, 0.0]]]
        }}
    });
    fs::write(
        &input,
        serde_yaml::to_string(&payload).expect("payload yaml"),
    )
    .expect("write");

    assert!(dir.analyze(&input, &output).status.success());

    let result: Value =
        serde_yaml::from_str(&fs::read_to_string(&output).expect("result")).expect("result yaml");
    assert_eq!(result["metrics"]["green_coverage"], 50);
    for name in ["vegetation_mask", "detection_overlay"] {
        let path = result["artifacts"][name]["file_path"]
            .as_str()
            .expect("path");
        let artifact = image::open(path).expect("artifact").to_rgba8();
        assert_eq!(artifact.get_pixel(2, 5)[3], 255, "{name} inside");
        assert_eq!(artifact.get_pixel(7, 5).0, [0, 0, 0, 0], "{name} outside");
    }
}
