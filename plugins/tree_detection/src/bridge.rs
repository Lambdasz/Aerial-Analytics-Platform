//! The only place Python runs: DeepForest RetinaNet inference through
//! `bridge/deepforest_bridge.py`, because the PyTorch RetinaNet model weights
//! are executed via PyTorch/CUDA.
//!
//! Protocol: every view is written as raw RGB8 (row-major, `width * height * 3`
//! bytes) into a temporary folder using Rayon parallel iterators; the request
//! (JSON) goes to the script's stdin; the script answers with one JSON line per
//! view, `{"boxes": [[x_min, y_min, x_max, y_max, score], ...], "inference_ms": ...}`,
//! followed by one `{"meta": {...}}` summary line (device, CUDA status, cache hit,
//! synchronized load/inference timings), or one `{"error": "..."}` line.
//! Its stderr passes through to ours. The script is a child of this process, so
//! Module 2's timeout and process-tree kill cover it too.

use std::borrow::Cow;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

use image::imageops::{flip_horizontal, flip_vertical};
use image::RgbImage;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::{PluginError, Result};
use crate::imaging::{rescaled, scaled_size};
use crate::views::{Flip, RawRow, View};

const SCRIPT: &str = "bridge/deepforest_bridge.py";
/// DeepForest tile size and overlap for tiled views.
pub const PATCH_PX: u32 = 400;
pub const PATCH_OVERLAP: f64 = 0.40;

/// Verified runtime telemetry returned by the Python PyTorch inference bridge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BridgeTelemetry {
    pub device: String,
    pub device_name: String,
    pub cuda_available: bool,
    pub mixed_precision: bool,
    #[serde(default)]
    pub batch_size: usize,
    #[serde(default)]
    pub fallback_reason: Option<String>,
    #[serde(default)]
    pub cache_hit: bool,
    #[serde(default)]
    pub cache_dir: Option<String>,
    #[serde(default)]
    pub model_version: Option<String>,
    #[serde(default)]
    pub model_load_time_ms: f64,
    #[serde(default)]
    pub inference_time_ms: f64,
    #[serde(default)]
    pub view_prep_time_ms: f64,
}

impl Default for BridgeTelemetry {
    fn default() -> Self {
        Self {
            device: "cpu".to_string(),
            device_name: "CPU".to_string(),
            cuda_available: false,
            mixed_precision: false,
            batch_size: 1,
            fallback_reason: None,
            cache_hit: false,
            cache_dir: None,
            model_version: None,
            model_load_time_ms: 0.0,
            inference_time_ms: 0.0,
            view_prep_time_ms: 0.0,
        }
    }
}

#[derive(Serialize)]
struct ViewFile {
    path: String,
    width: u32,
    height: u32,
    tiled: bool,
}

#[derive(Serialize)]
struct Request<'a> {
    model_path: &'a str,
    patch_px: u32,
    patch_overlap: f64,
    device: &'a str,
    mixed_precision: bool,
    views: Vec<ViewFile>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Reply {
    Boxes {
        boxes: Vec<RawRow>,
        #[serde(default)]
        inference_ms: f64,
    },
    Meta {
        meta: BridgeTelemetry,
    },
    Error {
        error: String,
    },
}

fn bridge_error(message: impl Into<String>) -> PluginError {
    PluginError::Bridge(message.into())
}

/// The plugin's `.venv` interpreter when it exists, else the one on `PATH`.
pub fn python_interpreter(plugin_root: &Path) -> PathBuf {
    let venv = if cfg!(windows) {
        plugin_root.join(".venv").join("Scripts").join("python.exe")
    } else {
        plugin_root.join(".venv").join("bin").join("python")
    };
    match (venv.is_file(), cfg!(windows)) {
        (true, _) => venv,
        (false, true) => PathBuf::from("python"),
        (false, false) => PathBuf::from("python3"),
    }
}

pub fn script_path(plugin_root: &Path) -> PathBuf {
    plugin_root.join(SCRIPT)
}

fn view_file_name(view: &View) -> String {
    format!("level{}-{:?}.rgb", view.level, view.flip).to_lowercase()
}

/// Write each distinct `(level, flip)` image once in parallel using Rayon.
/// Each pyramid level operates independently on an immutable `&RgbImage`
/// and writes to its own distinct filename, avoiding shared mutable state.
fn write_view_images(dir: &Path, enhanced: &RgbImage, views: &[View]) -> Result<()> {
    let mut levels: Vec<(usize, f64)> = views.iter().map(|v| (v.level, v.scale)).collect();
    levels.dedup();
    levels.into_par_iter().try_for_each(|(level, scale)| {
        let scaled = rescaled(enhanced, scale);
        let at_level: Vec<&View> = views.iter().filter(|v| v.level == level).collect();
        for flip in [Flip::None, Flip::Horizontal, Flip::Vertical] {
            let Some(view) = at_level.iter().copied().find(|v| v.flip == flip) else {
                continue;
            };
            let pixels: Cow<[u8]> = match flip {
                Flip::None => Cow::Borrowed(scaled.as_raw()),
                Flip::Horizontal => Cow::Owned(flip_horizontal(&scaled).into_raw()),
                Flip::Vertical => Cow::Owned(flip_vertical(&scaled).into_raw()),
            };
            let path = dir.join(view_file_name(view));
            fs::write(&path, pixels)
                .map_err(|e| PluginError::Io(format!("{}: {e}", path.display())))?;
        }
        Ok(())
    })
}

fn request<'a>(
    dir: &Path,
    enhanced: &RgbImage,
    views: &[View],
    model_path: &'a str,
    device: &'a str,
) -> Request<'a> {
    Request {
        model_path,
        patch_px: PATCH_PX,
        patch_overlap: PATCH_OVERLAP,
        device,
        mixed_precision: true,
        views: views
            .iter()
            .map(|view| {
                let (width, height) = scaled_size(enhanced.dimensions(), view.scale);
                ViewFile {
                    path: dir
                        .join(view_file_name(view))
                        .to_string_lossy()
                        .into_owned(),
                    width,
                    height,
                    tiled: view.tiled,
                }
            })
            .collect(),
    }
}

/// Reads Module 2's `execution.gpu` section directly from this plugin's `plugin.yaml`
/// and passes `AAP_GPU_SUPPORT` / `AAP_GPU_DRIVER` to the Python bridge when not already
/// overridden in the environment.
fn apply_manifest_gpu_env(cmd: &mut Command, plugin_root: &Path) {
    let manifest_path = plugin_root.join("plugin.yaml");
    let Ok(raw) = fs::read_to_string(&manifest_path) else {
        return;
    };
    let Ok(doc) = serde_yaml::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
        return;
    };
    let gpu = &doc["execution"]["gpu"];
    if std::env::var_os("AAP_GPU_SUPPORT").is_none() {
        if let Some(support) = gpu["support"].as_str() {
            cmd.env("AAP_GPU_SUPPORT", support);
        }
    }
    if std::env::var_os("AAP_GPU_DRIVER").is_none() {
        if let Some(driver) = gpu["driver"].as_str() {
            cmd.env("AAP_GPU_DRIVER", driver);
        }
    }
}

fn spawn(plugin_root: &Path) -> Result<Child> {
    let python = python_interpreter(plugin_root);
    let script = script_path(plugin_root);
    if !script.is_file() {
        return Err(bridge_error(format!(
            "script not found: {}",
            script.display()
        )));
    }
    let mut cmd = Command::new(&python);
    cmd.arg(&script)
        .current_dir(plugin_root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    apply_manifest_gpu_env(&mut cmd, plugin_root);
    cmd.spawn().map_err(|e| {
        bridge_error(format!(
            "cannot start Python ({}): {e}. Create the plugin environment: \
             python -m venv .venv, then pip install -r requirements.txt",
            python.display()
        ))
    })
}

/// Read one reply line per view plus optional trailing `meta` summary line;
/// `on_view` hears `(done, total)` after each view completes.
fn read_replies(
    child: &mut Child,
    total: usize,
    mut on_view: impl FnMut(usize, usize),
) -> Result<(Vec<Vec<RawRow>>, BridgeTelemetry)> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| bridge_error("no stdout"))?;
    let mut rows = Vec::with_capacity(total);
    let mut telemetry: Option<BridgeTelemetry> = None;
    let mut summed_inference_ms = 0.0;

    for line in BufReader::new(stdout).lines() {
        let line = line.map_err(|e| bridge_error(format!("reading reply: {e}")))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let reply = serde_json::from_str(trimmed)
            .map_err(|e| bridge_error(format!("bad reply {trimmed:?}: {e}")))?;
        match reply {
            Reply::Boxes {
                boxes,
                inference_ms,
            } => {
                summed_inference_ms += inference_ms;
                rows.push(boxes);
                on_view(rows.len(), total);
            }
            Reply::Meta { meta } => {
                telemetry = Some(meta);
            }
            Reply::Error { error } => return Err(bridge_error(error)),
        }
    }

    let mut final_meta = telemetry.unwrap_or_default();
    if final_meta.inference_time_ms <= 0.0 && summed_inference_ms > 0.0 {
        final_meta.inference_time_ms = summed_inference_ms;
    }
    Ok((rows, final_meta))
}

/// Run RetinaNet inference on every view of the enhanced photo; returns raw boxes
/// per view in plan order alongside verified hardware & timing telemetry.
pub fn predict(
    plugin_root: &Path,
    model_path: &str,
    device: &str,
    enhanced: &RgbImage,
    views: &[View],
    on_view: impl FnMut(usize, usize),
) -> Result<(Vec<Vec<RawRow>>, BridgeTelemetry)> {
    let dir = tempfile::Builder::new()
        .prefix("treedet-views-")
        .tempdir()
        .map_err(|e| PluginError::Io(format!("temporary folder: {e}")))?;

    let prep_started = Instant::now();
    write_view_images(dir.path(), enhanced, views)?;
    let view_prep_time_ms = prep_started.elapsed().as_secs_f64() * 1000.0;

    let mut child = spawn(plugin_root)?;
    let sent = child
        .stdin
        .take()
        .ok_or_else(|| bridge_error("no stdin"))
        .and_then(|mut stdin| {
            let body =
                serde_json::to_vec(&request(dir.path(), enhanced, views, model_path, device))
                    .map_err(|e| bridge_error(e.to_string()))?;
            stdin
                .write_all(&body)
                .map_err(|e| bridge_error(format!("sending request: {e}")))
        });
    let replies = sent.and_then(|()| read_replies(&mut child, views.len(), on_view));
    if replies.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| bridge_error(e.to_string()))?;
    let (rows, mut telemetry) = replies?;
    if !status.success() {
        return Err(bridge_error(format!("Python exited with {status}")));
    }
    if rows.len() != views.len() {
        return Err(bridge_error(format!(
            "answered {} of {} views",
            rows.len(),
            views.len()
        )));
    }
    telemetry.view_prep_time_ms = view_prep_time_ms;
    Ok((rows, telemetry))
}

/// Healthcheck report: interpreter, script, ML packages, CUDA hardware, and model cache.
pub fn probe(plugin_root: &Path) -> Value {
    let python = python_interpreter(plugin_root);
    let script = script_path(plugin_root);
    let mut cmd = Command::new(&python);
    cmd.arg(&script)
        .arg("--healthcheck")
        .current_dir(plugin_root)
        .stderr(Stdio::null());
    apply_manifest_gpu_env(&mut cmd, plugin_root);
    let parsed = cmd
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| serde_json::from_slice::<Value>(&output.stdout).ok());

    let ready = parsed.as_ref().is_some_and(|report| {
        report
            .get("ready")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| {
                report
                    .as_object()
                    .is_some_and(|found| !found.is_empty() && found.values().all(|v| v == true))
            })
    });

    let packages = parsed
        .as_ref()
        .and_then(|r| r.get("packages").cloned().or_else(|| Some(r.clone())))
        .unwrap_or_else(|| json!("python not runnable"));

    let hardware = parsed
        .as_ref()
        .and_then(|r| r.get("hardware").cloned())
        .unwrap_or(Value::Null);
    let selected_device = parsed
        .as_ref()
        .and_then(|r| r.get("selected_device").cloned())
        .unwrap_or_else(|| json!("cpu"));
    let fallback_reason = parsed
        .as_ref()
        .and_then(|r| r.get("fallback_reason").cloned())
        .unwrap_or(Value::Null);
    let model_cache = parsed
        .as_ref()
        .and_then(|r| r.get("model_cache").cloned())
        .unwrap_or(Value::Null);
    let gpu_policy = parsed
        .as_ref()
        .and_then(|r| r.get("gpu_policy").cloned())
        .unwrap_or(Value::Null);

    json!({
        "interpreter": python.display().to_string(),
        "script_found": script.is_file(),
        "packages": packages,
        "deepforest_ready": ready,
        "selected_device": selected_device,
        "fallback_reason": fallback_reason,
        "gpu_policy": gpu_policy,
        "hardware": hardware,
        "model_cache": model_cache,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::plan_views;
    use image::Rgb;

    #[test]
    fn views_sharing_a_level_and_flip_share_one_file() {
        let views = plan_views(&[0.5, 1.0]);
        let names: Vec<String> = views.iter().map(view_file_name).collect();
        assert_eq!(names[0], "level0-none.rgb");
        assert_eq!(names[2], names[0], "full-frame view reuses the tiled image");
        assert!(names.contains(&"level1-vertical.rgb".to_string()));
    }

    #[test]
    fn view_files_hold_raw_rgb_of_the_announced_size() {
        let photo = RgbImage::from_fn(10, 6, |x, _| Rgb([x as u8, 0, 0]));
        let views = plan_views(&[0.5, 1.0]);
        let dir = tempfile::tempdir().unwrap();
        write_view_images(dir.path(), &photo, &views).unwrap();
        let sent = request(dir.path(), &photo, &views, "", "auto");
        for file in &sent.views {
            let bytes = fs::read(&file.path).unwrap();
            assert_eq!(bytes.len() as u32, file.width * file.height * 3);
        }
        let mirrored = fs::read(dir.path().join("level1-horizontal.rgb")).unwrap();
        assert_eq!(
            mirrored[0], 9,
            "first pixel of the mirrored row is the last one of the photo"
        );
    }

    #[test]
    fn replies_parse_boxes_meta_or_error() {
        let boxes: Reply =
            serde_json::from_str(r#"{"boxes": [[1, 2, 3, 4, 0.5]], "inference_ms": 12.5}"#)
                .unwrap();
        assert!(
            matches!(boxes, Reply::Boxes { boxes, inference_ms } if boxes == vec![[1.0, 2.0, 3.0, 4.0, 0.5]] && (inference_ms - 12.5).abs() < 1e-9)
        );
        let meta: Reply = serde_json::from_str(
            r#"{"meta": {"device": "cuda", "device_name": "RTX 2050", "cuda_available": true, "mixed_precision": true, "cache_hit": true, "model_load_time_ms": 200.0, "inference_time_ms": 80.0}}"#,
        )
        .unwrap();
        assert!(matches!(meta, Reply::Meta { meta } if meta.device == "cuda" && meta.cache_hit));
        let error: Reply = serde_json::from_str(r#"{"error": "no model"}"#).unwrap();
        assert!(matches!(error, Reply::Error { error } if error == "no model"));
    }
}
