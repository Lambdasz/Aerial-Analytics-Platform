//! Where the DeepForest model is. It is not shipped with the plugin:
//! `plugin.yaml` lists it under `assets:`, the app downloads it once on the
//! user's request (Plugin Manager) into its own folder, and passes that folder
//! in `AAP_PLUGIN_ASSETS_DIR` to every run and health check. Runs then load it
//! from disk and never reach the network.
//!
//! ```text
//! <assets dir>/models/
//! └── deepforest-tree.onnx    released tree-crown RetinaNet, exported by training/export_onnx.py
//! ```
//!
//! A relative path is looked up in the asset folder first, then next to the
//! plugin (`<exe>/../..`, the layout of a source checkout), like Module 8's
//! `src/paths.rs`. Pure: file existence is a function argument.

use std::path::{Path, PathBuf};

/// Environment variable naming the app's asset folder for this plugin.
pub const ASSETS_ENV: &str = "AAP_PLUGIN_ASSETS_DIR";
/// The one file the `deepforest` detector needs; an `assets:` entry in
/// `plugin.yaml` with the same `path`.
pub const MODEL: &str = "models/deepforest-tree.onnx";

/// Resolves `relative` against the asset folder, then the plugin folder.
///
/// An absolute path is returned as is. When the file exists in neither
/// place, the path in the asset folder is returned (or, without one, the
/// plugin-folder path), so a "not found" message names where the app would
/// put the download.
pub fn resolve_plugin_file(
    relative: &Path,
    assets_dir: Option<&Path>,
    plugin_root: Option<&Path>,
    is_file: impl Fn(&Path) -> bool,
) -> PathBuf {
    if relative.is_absolute() {
        return relative.to_path_buf();
    }
    let candidates: Vec<PathBuf> = [assets_dir, plugin_root]
        .into_iter()
        .flatten()
        .map(|dir| dir.join(relative))
        .collect();
    candidates
        .iter()
        .find(|path| is_file(path))
        .or_else(|| candidates.first())
        .cloned()
        .unwrap_or_else(|| relative.to_path_buf())
}

/// The ONNX model a run loads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelFile {
    pub path: PathBuf,
    /// The file exists; otherwise `path` is where the download would go.
    pub found: bool,
}

impl ModelFile {
    /// What a run or health check reports while the file is missing.
    pub fn missing_message(&self) -> String {
        format!(
            "DeepForest model is not downloaded ({}); download it once from the Plugin Manager",
            self.path.display()
        )
    }
}

/// Locate [`MODEL`] with [`resolve_plugin_file`].
pub fn locate_model(
    assets_dir: Option<&Path>,
    plugin_root: Option<&Path>,
    is_file: impl Fn(&Path) -> bool,
) -> ModelFile {
    // Rebuilt from components so the platform's separator is used throughout
    // (`plugin.yaml` paths are written with `/`).
    let relative: PathBuf = Path::new(MODEL).components().collect();
    let path = resolve_plugin_file(&relative, assets_dir, plugin_root, &is_file);
    ModelFile {
        found: is_file(&path),
        path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exists<'a>(paths: &'a [&'a str]) -> impl Fn(&Path) -> bool + 'a {
        move |p| paths.iter().any(|q| Path::new(q) == p)
    }

    const ASSETS: &str = "/data/assets";
    const PLUGIN: &str = "/opt/plugin";

    #[test]
    fn the_asset_folder_wins_over_the_plugin_folder() {
        let found = resolve_plugin_file(
            Path::new("models/w.bin"),
            Some(Path::new(ASSETS)),
            Some(Path::new(PLUGIN)),
            exists(&["/data/assets/models/w.bin", "/opt/plugin/models/w.bin"]),
        );
        assert_eq!(found, Path::new("/data/assets/models/w.bin"));
        let fallback = resolve_plugin_file(
            Path::new("models/w.bin"),
            Some(Path::new(ASSETS)),
            Some(Path::new(PLUGIN)),
            exists(&["/opt/plugin/models/w.bin"]),
        );
        assert_eq!(fallback, Path::new("/opt/plugin/models/w.bin"));
    }

    #[test]
    fn a_missing_file_names_where_the_download_goes() {
        let found = resolve_plugin_file(
            Path::new("models/w.bin"),
            Some(Path::new(ASSETS)),
            Some(Path::new(PLUGIN)),
            exists(&[]),
        );
        assert_eq!(found, Path::new("/data/assets/models/w.bin"));
        let without_assets = resolve_plugin_file(
            Path::new("models/w.bin"),
            None,
            Some(Path::new(PLUGIN)),
            exists(&[]),
        );
        assert_eq!(without_assets, Path::new("/opt/plugin/models/w.bin"));
        let absolute = resolve_plugin_file(
            Path::new("/x/w.bin"),
            Some(Path::new(ASSETS)),
            None,
            exists(&[]),
        );
        assert_eq!(absolute, Path::new("/x/w.bin"));
    }

    #[test]
    fn the_downloaded_model_is_found_in_the_asset_folder() {
        let model = locate_model(
            Some(Path::new(ASSETS)),
            Some(Path::new(PLUGIN)),
            exists(&["/data/assets/models/deepforest-tree.onnx"]),
        );
        assert!(model.found);
        assert_eq!(
            model.path,
            Path::new("/data/assets/models/deepforest-tree.onnx")
        );
    }

    #[test]
    fn a_missing_model_names_the_download_and_the_plugin_manager() {
        let model = locate_model(
            Some(Path::new(ASSETS)),
            Some(Path::new(PLUGIN)),
            exists(&[]),
        );
        assert!(!model.found);
        let message = model.missing_message();
        let expected_path = Path::new(ASSETS)
            .join("models")
            .join("deepforest-tree.onnx")
            .display()
            .to_string();
        assert!(message.contains(&expected_path), "{message}");
        assert!(message.contains("Plugin Manager"), "{message}");
    }

    #[test]
    fn a_source_checkout_can_hold_the_model() {
        let model = locate_model(
            None,
            Some(Path::new(PLUGIN)),
            exists(&["/opt/plugin/models/deepforest-tree.onnx"]),
        );
        assert!(model.found);
    }
}
