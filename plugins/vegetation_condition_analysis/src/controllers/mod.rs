//! Lapisan Controller (*MVC Controller* & *Imperative Shell*) pada Modul 6.
//!
//! Mengisolasi koordinasi CLI, aliran progres eksekusi, serta seluruh operasi baca/tulis disk
//! sehingga lapisan `models`, `utils`, `domain`, dan `views` tetap 100% murni.

pub mod cli_controller;
pub mod io_adapter;
pub mod plugin_controller;

pub use cli_controller::{
    flag_value, parse_experiment_cli, parse_main_cli, ExperimentCliAction, MainCliAction,
};
pub use io_adapter::{
    discover_image_assets, generate_multipanel_visualization, load_manifest_metadata,
    load_mask_file, load_raw_image, read_yaml_payload, resolve_canopy_from_source,
    resolve_default_images_dir, write_condition_png, write_json_file, write_mask_png,
    write_plugin_artifacts, write_summary_csv, write_yaml_file, ArtifactWriteContext, MaskPngSpec,
};
pub use plugin_controller::{execute_payload, healthcheck_info, run_analysis};
