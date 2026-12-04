//! Parser argumen baris perintah (*CLI*) yang murni dan deterministik bagi binary `main` serta `experiment`.

use std::path::PathBuf;

use crate::models::{
    CanopyFilterConfig, CanopyMaskSource, PluginError, Result, DEFAULT_MODULE4_METHOD,
    DEFAULT_MODULE4_THRESHOLD,
};

/// Aksi baris perintah bagi binary plugin Module 2 (`main`).
pub enum MainCliAction {
    /// Mencetak diagnostik kesiapan dependensi dan manifest plugin (`--healthcheck`).
    Healthcheck,
    /// Mengeksekusi pipeline analisis dari berkas `payload.yaml` menuju `result.yaml`.
    Execute {
        /// Path berkas YAML payload masukan.
        input: String,
        /// Path berkas YAML hasil keluaran.
        output: String,
    },
    /// Menampilkan pesan panduan penggunaan ke stdout.
    Help,
}

/// Konfigurasi baris perintah bagi binary eksperimen batch (`experiment`).
pub enum ExperimentCliAction {
    /// Menjalankan pemrosesan batch pada direktori citra dan keluaran yang ditentukan.
    Run {
        /// Path eksplisit dari `--images`, atau `None` bila memakai direktori bawaan.
        images_arg: Option<String>,
        /// Direktori penyimpanan hasil eksperimen (`--out`).
        output_dir: PathBuf,
        /// Strategi sumber masker kanopi (`--mask-source`).
        mask_source: CanopyMaskSource,
    },
    /// Menampilkan panduan penggunaan CLI `experiment`.
    Help,
}

/// Mengambil nilai argumen tepat setelah sebuah flag pada daftar argumen CLI.
///
/// # Arguments
/// * `args` - Irisan daftar argumen baris perintah.
/// * `flag` - Nama flag sasaran (misalnya `"--input"` atau `"--images"`).
///
/// # Returns
/// `Some(&str)` apabila flag ditemukan dan diikuti oleh sebuah nilai.
///
/// # Examples
/// ```
/// use vegetation_condition::controllers::flag_value;
///
/// let args = vec!["--input".into(), "payload.yaml".into()];
/// assert_eq!(flag_value(&args, "--input"), Some("payload.yaml"));
/// ```
pub fn flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// Mem-parsing argumen CLI bagi entrypoint utama plugin Module 2 (`main`).
///
/// # Arguments
/// * `args` - Irisan argumen baris perintah tanpa nama biner program.
///
/// # Returns
/// Varian [`MainCliAction`] sesuai flag yang diberikan.
///
/// # Examples
/// ```
/// use vegetation_condition::controllers::{parse_main_cli, MainCliAction};
///
/// assert!(matches!(parse_main_cli(&["--healthcheck".into()]), MainCliAction::Healthcheck));
/// ```
pub fn parse_main_cli(args: &[String]) -> MainCliAction {
    if args.iter().any(|a| a == "--healthcheck") {
        return MainCliAction::Healthcheck;
    }
    match (flag_value(args, "--input"), flag_value(args, "--output")) {
        (Some(input), Some(output)) => MainCliAction::Execute {
            input: input.to_string(),
            output: output.to_string(),
        },
        _ => MainCliAction::Help,
    }
}

/// Mem-parsing argumen CLI bagi binary eksperimen batch (`experiment`) secara murni.
///
/// # Arguments
/// * `args` - Irisan argumen baris perintah tanpa nama biner program.
///
/// # Returns
/// Varian [`ExperimentCliAction`] tervalidasi.
///
/// # Errors
/// Mengembalikan [`PluginError::Value`] jika nilai `--mask-source` atau `--threshold` tidak valid.
///
/// # Examples
/// ```
/// use vegetation_condition::controllers::{parse_experiment_cli, ExperimentCliAction};
///
/// let act = parse_experiment_cli(&["--mask-source".into(), "auto".into()])?;
/// assert!(matches!(act, ExperimentCliAction::Run { .. }));
/// # Ok::<(), vegetation_condition::models::PluginError>(())
/// ```
pub fn parse_experiment_cli(args: &[String]) -> Result<ExperimentCliAction> {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        return Ok(ExperimentCliAction::Help);
    }

    let images_arg = flag_value(args, "--images").map(str::to_string);
    let output_dir = PathBuf::from(flag_value(args, "--out").unwrap_or("experiment_results"));
    let source_mode = flag_value(args, "--mask-source").unwrap_or("auto");

    let mask_source = match source_mode {
        "auto" => CanopyMaskSource::AutoChromatic(CanopyFilterConfig::canonical()),
        "module4" => {
            let method = flag_value(args, "--method")
                .unwrap_or(DEFAULT_MODULE4_METHOD)
                .to_string();
            let threshold = match flag_value(args, "--threshold") {
                Some(raw) => raw.parse::<f64>().map_err(|_| {
                    PluginError::Value(format!("Invalid --threshold value: {raw:?}"))
                })?,
                None => {
                    rgb_vegetation::default_threshold(&method).unwrap_or(DEFAULT_MODULE4_THRESHOLD)
                }
            };
            CanopyMaskSource::Module4Index { method, threshold }
        }
        other => {
            return Err(PluginError::Value(format!(
                "Invalid --mask-source {other:?}; expected 'auto' or 'module4'"
            )));
        }
    };

    Ok(ExperimentCliAction::Run {
        images_arg,
        output_dir,
        mask_source,
    })
}
