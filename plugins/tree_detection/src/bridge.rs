//! The only place Python runs: DeepForest inference through
//! `bridge/deepforest_bridge.py`, because the model exists only for PyTorch.
//!
//! Protocol: every view is written as raw RGB8 (row-major, `width * height * 3`
//! bytes) into a temporary folder; the request (JSON) goes to the script's
//! stdin; the script answers with one JSON line per view, in request order,
//! `{"boxes": [[x_min, y_min, x_max, y_max, score], ...]}`, or one
//! `{"error": "..."}` line. Its stderr (model logs) passes through to ours.
//! The script is a child of this process, so Module 2's timeout and
//! process-tree kill cover it too.
//!
//! The weights come from the plugin's downloaded assets ([`crate::assets`]):
//! the request names their folder, `TORCH_HOME` points torchvision at the
//! downloaded backbone, and `HF_HUB_OFFLINE` keeps the Hugging Face client
//! from reaching the network, so a run is fully offline.

use std::borrow::Cow;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use image::imageops::{flip_horizontal, flip_vertical};
use image::RgbImage;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::assets::Weights;
use crate::error::{PluginError, Result};
use crate::imaging::{rescaled, scaled_size};
use crate::views::{Flip, RawRow, View};

const SCRIPT: &str = "bridge/deepforest_bridge.py";
/// DeepForest tile size and overlap for tiled views.
pub const PATCH_PX: u32 = 400;
pub const PATCH_OVERLAP: f64 = 0.40;

#[derive(Serialize)]
struct ViewFile {
    path: String,
    width: u32,
    height: u32,
    tiled: bool,
}

#[derive(Serialize)]
struct Request<'a> {
    weights_dir: String,
    model_path: &'a str,
    patch_px: u32,
    patch_overlap: f64,
    views: Vec<ViewFile>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Reply {
    Boxes { boxes: Vec<RawRow> },
    Error { error: String },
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

/// Write each distinct (level, flip) image once; views share files. One
/// resized image is held in memory at a time.
fn write_view_images(dir: &Path, enhanced: &RgbImage, views: &[View]) -> Result<()> {
    // Views come grouped by level, so a consecutive dedup lists each level once.
    let mut levels: Vec<(usize, f64)> = views.iter().map(|v| (v.level, v.scale)).collect();
    levels.dedup();
    for (level, scale) in levels {
        let scaled = rescaled(enhanced, scale);
        let at_level = views.iter().filter(|v| v.level == level);
        for flip in [Flip::None, Flip::Horizontal, Flip::Vertical] {
            let Some(view) = at_level.clone().find(|v| v.flip == flip) else {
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
    }
    Ok(())
}

fn request<'a>(
    dir: &Path,
    enhanced: &RgbImage,
    views: &[View],
    weights: &Weights,
    model_path: &'a str,
) -> Request<'a> {
    Request {
        weights_dir: weights.pretrained_dir.to_string_lossy().into_owned(),
        model_path,
        patch_px: PATCH_PX,
        patch_overlap: PATCH_OVERLAP,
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

fn spawn(plugin_root: &Path, weights: &Weights) -> Result<Child> {
    let python = python_interpreter(plugin_root);
    let script = script_path(plugin_root);
    if !script.is_file() {
        return Err(bridge_error(format!(
            "script not found: {}",
            script.display()
        )));
    }
    Command::new(&python)
        .arg(&script)
        .current_dir(plugin_root)
        .env("TORCH_HOME", &weights.torch_home)
        .env("HF_HUB_OFFLINE", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| {
            bridge_error(format!(
                "cannot start Python ({}): {e}. Create the plugin environment: \
                 python -m venv .venv, then pip install -r requirements.txt",
                python.display()
            ))
        })
}

/// One reply line per view; `on_view` hears `(done, total)` after each.
fn read_replies(
    child: &mut Child,
    total: usize,
    mut on_view: impl FnMut(usize, usize),
) -> Result<Vec<Vec<RawRow>>> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| bridge_error("no stdout"))?;
    BufReader::new(stdout)
        .lines()
        .enumerate()
        .map(|(index, line)| {
            let line = line.map_err(|e| bridge_error(format!("reading reply: {e}")))?;
            let reply = serde_json::from_str(&line)
                .map_err(|e| bridge_error(format!("bad reply {line:?}: {e}")))?;
            match reply {
                Reply::Boxes { boxes } => {
                    on_view(index + 1, total);
                    Ok(boxes)
                }
                Reply::Error { error } => Err(bridge_error(error)),
            }
        })
        .collect()
}

/// Run DeepForest on every view of the enhanced photo; raw boxes per view, in
/// order. `model_path` is a fine-tuned checkpoint, `""` for the released
/// weights; DeepForest builds both on the downloaded `weights`.
pub fn predict(
    plugin_root: &Path,
    weights: &Weights,
    model_path: &str,
    enhanced: &RgbImage,
    views: &[View],
    on_view: impl FnMut(usize, usize),
) -> Result<Vec<Vec<RawRow>>> {
    if !weights.ready() {
        return Err(bridge_error(weights.missing_message()));
    }
    let dir = tempfile::Builder::new()
        .prefix("treedet-views-")
        .tempdir()
        .map_err(|e| PluginError::Io(format!("temporary folder: {e}")))?;
    write_view_images(dir.path(), enhanced, views)?;

    let mut child = spawn(plugin_root, weights)?;
    let sent = child
        .stdin
        .take()
        .ok_or_else(|| bridge_error("no stdin"))
        .and_then(|mut stdin| {
            let body =
                serde_json::to_vec(&request(dir.path(), enhanced, views, weights, model_path))
                    .map_err(|e| bridge_error(e.to_string()))?;
            stdin
                .write_all(&body)
                .map_err(|e| bridge_error(format!("sending request: {e}")))
        });
    let replies = sent.and_then(|()| read_replies(&mut child, views.len(), on_view));
    if replies.is_err() {
        // Best effort: the error below is what gets reported.
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| bridge_error(e.to_string()))?;
    let rows = replies?;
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
    Ok(rows)
}

/// Healthcheck report: interpreter, script, which ML packages Python can
/// find (`deepforest_ready`), and whether the weights are downloaded
/// (`weights_ready`).
pub fn probe(plugin_root: &Path, weights: &Weights) -> Value {
    let python = python_interpreter(plugin_root);
    let script = script_path(plugin_root);
    let packages = Command::new(&python)
        .arg(&script)
        .arg("--healthcheck")
        .current_dir(plugin_root)
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| serde_json::from_slice::<Value>(&output.stdout).ok());
    let ready = packages
        .as_ref()
        .and_then(Value::as_object)
        .is_some_and(|found| !found.is_empty() && found.values().all(|v| v == true));
    json!({
        "interpreter": python.display().to_string(),
        "script_found": script.is_file(),
        "packages": packages.unwrap_or_else(|| json!("python not runnable")),
        "deepforest_ready": ready,
        "weights_dir": weights.pretrained_dir.display().to_string(),
        "weights_ready": weights.ready(),
        "weights_missing": weights
            .missing
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>(),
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
        let weights = Weights {
            pretrained_dir: PathBuf::from("/assets/models/deepforest-tree"),
            torch_home: PathBuf::from("/assets/models/torch"),
            missing: Vec::new(),
        };
        let sent = request(dir.path(), &photo, &views, &weights, "");
        assert_eq!(
            Path::new(&sent.weights_dir),
            weights.pretrained_dir,
            "the bridge loads the downloaded snapshot folder"
        );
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
    fn replies_parse_boxes_or_error() {
        let boxes: Reply = serde_json::from_str(r#"{"boxes": [[1, 2, 3, 4, 0.5]]}"#).unwrap();
        assert!(
            matches!(boxes, Reply::Boxes { boxes } if boxes == vec![[1.0, 2.0, 3.0, 4.0, 0.5]])
        );
        let error: Reply = serde_json::from_str(r#"{"error": "no model"}"#).unwrap();
        assert!(matches!(error, Reply::Error { error } if error == "no model"));
    }
}
