//! Where the DeepForest weights are. They are not shipped with the plugin:
//! `plugin.yaml` lists them under `assets:`, the app downloads them once on
//! the user's request (Plugin Manager) into its own folder, and passes that
//! folder in `AAP_PLUGIN_ASSETS_DIR` to every run and health check. Runs then
//! load them from disk and never reach the network.
//!
//! ```text
//! <assets dir>/models/
//! ├── deepforest-tree/                  released tree-crown model (Hugging Face snapshot)
//! │   ├── config.json
//! │   └── model.safetensors
//! └── torch/hub/checkpoints/            TORCH_HOME for the bridge: torchvision loads this
//!     └── resnet50-0676ba61.pth         backbone while it builds RetinaNet
//! ```
//!
//! A relative path is looked up in the asset folder first, then next to the
//! plugin (`<exe>/../..`, the layout of a source checkout), like Module 8's
//! `src/paths.rs`. Pure: file existence is a function argument.

use std::path::{Path, PathBuf};

/// Environment variable naming the app's asset folder for this plugin.
pub const ASSETS_ENV: &str = "AAP_PLUGIN_ASSETS_DIR";
/// Every file the `deepforest` detector needs; each one is an `assets:` entry
/// in `plugin.yaml` with the same `path`.
pub const REQUIRED: [&str; 3] = [CONFIG, WEIGHTS, BACKBONE];
const CONFIG: &str = "models/deepforest-tree/config.json";
const WEIGHTS: &str = "models/deepforest-tree/model.safetensors";
const BACKBONE: &str = "models/torch/hub/checkpoints/resnet50-0676ba61.pth";
/// Folders between `TORCH_HOME` and [`BACKBONE`]: `hub/checkpoints`.
const BACKBONE_DEPTH: usize = 3;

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

/// The weights as the bridge loads them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Weights {
    /// Folder holding `config.json` and `model.safetensors`.
    pub pretrained_dir: PathBuf,
    /// `TORCH_HOME` under which torchvision finds the backbone.
    pub torch_home: PathBuf,
    /// Required files found nowhere, at the path the download would take.
    pub missing: Vec<PathBuf>,
}

impl Weights {
    pub fn ready(&self) -> bool {
        self.missing.is_empty()
    }

    /// What a run or health check reports while files are missing.
    pub fn missing_message(&self) -> String {
        let files: Vec<String> = self
            .missing
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        format!(
            "DeepForest model weights are not downloaded ({}); download them once from \
             the Plugin Manager",
            files.join(", ")
        )
    }
}

/// Locate the [`REQUIRED`] files with [`resolve_plugin_file`]. The model
/// folder is where `model.safetensors` resolves, and `config.json` must sit
/// beside it, since the bridge loads the folder as one snapshot.
pub fn locate_weights(
    assets_dir: Option<&Path>,
    plugin_root: Option<&Path>,
    is_file: impl Fn(&Path) -> bool,
) -> Weights {
    // Rebuilt from components so the platform's separator is used throughout
    // (`plugin.yaml` paths are written with `/`).
    let resolve = |relative: &str| {
        let relative: PathBuf = Path::new(relative).components().collect();
        resolve_plugin_file(&relative, assets_dir, plugin_root, &is_file)
    };
    let ancestor = |path: &Path, levels: usize| {
        path.ancestors()
            .nth(levels)
            .map_or_else(PathBuf::new, Path::to_path_buf)
    };
    let weights = resolve(WEIGHTS);
    let pretrained_dir = ancestor(&weights, 1);
    let config = pretrained_dir.join(Path::new(CONFIG).file_name().unwrap_or_default());
    let backbone = resolve(BACKBONE);
    let missing = [config, weights, backbone.clone()]
        .into_iter()
        .filter(|path| !is_file(path))
        .collect();
    Weights {
        pretrained_dir,
        torch_home: ancestor(&backbone, BACKBONE_DEPTH),
        missing,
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
    fn downloaded_weights_give_the_folders_the_bridge_needs() {
        let downloaded: Vec<String> = REQUIRED.iter().map(|p| format!("{ASSETS}/{p}")).collect();
        let downloaded: Vec<&str> = downloaded.iter().map(String::as_str).collect();
        let weights = locate_weights(
            Some(Path::new(ASSETS)),
            Some(Path::new(PLUGIN)),
            exists(&downloaded),
        );
        assert!(weights.ready());
        assert_eq!(
            weights.pretrained_dir,
            Path::new("/data/assets/models/deepforest-tree")
        );
        assert_eq!(weights.torch_home, Path::new("/data/assets/models/torch"));
    }

    #[test]
    fn missing_weights_are_listed_in_the_asset_folder() {
        // A stray config.json next to the plugin does not complete the
        // snapshot: both files must sit in the folder the bridge loads.
        let weights = locate_weights(
            Some(Path::new(ASSETS)),
            Some(Path::new(PLUGIN)),
            exists(&["/opt/plugin/models/deepforest-tree/config.json"]),
        );
        assert!(!weights.ready());
        assert_eq!(
            weights.missing,
            [
                Path::new("/data/assets/models/deepforest-tree/config.json"),
                Path::new("/data/assets/models/deepforest-tree/model.safetensors"),
                Path::new("/data/assets/models/torch/hub/checkpoints/resnet50-0676ba61.pth"),
            ]
        );
    }

    #[test]
    fn a_source_checkout_can_hold_the_weights() {
        let local: Vec<String> = REQUIRED.iter().map(|p| format!("{PLUGIN}/{p}")).collect();
        let local: Vec<&str> = local.iter().map(String::as_str).collect();
        let weights = locate_weights(None, Some(Path::new(PLUGIN)), exists(&local));
        assert!(weights.ready());
        assert_eq!(weights.torch_home, Path::new("/opt/plugin/models/torch"));
    }
}
