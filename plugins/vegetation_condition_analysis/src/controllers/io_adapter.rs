//! Lapisan adaptor I/O disk (*Imperative Shell Boundary*) bagi citra, YAML, GeoJSON, PNG, dan CSV.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use image::RgbaImage;
use serde_json::Value;

use crate::domain::{
    detect_canopy_chromatic, detect_canopy_module4, normalize_rgb, validate_mask_dimensions,
    Module4MaskSpec,
};
use crate::models::{
    ArtifactRecord, BinaryMask, CanopyMaskSource, GeoBounds, PluginError, RasterExtent, Result,
    VegetationAnalysisOutput, BROWNING_TINT_RGB, YELLOWING_TINT_RGB,
};
use crate::views::{
    format_summary_csv, plots_geojson, project_condition_rgba, project_tinted_mask_rgba,
    render_multipanel_image, zonation_geojson_with_aoi, ExperimentSummaryRow, PanelRenderSpec,
};

const SUPPORTED_IMAGE_EXTS: [&str; 5] = [".jpg", ".jpeg", ".png", ".webp", ".tif"];
const SUPPORTED_TIFF_EXT: &str = ".tiff";
const IGNORED_DIRS: [&str; 5] = [".git", "experiment_results", "target", "bin", "__pycache__"];

/// Konteks tujuan penulisan berkas artefak pada mode eksekusi plugin Module 2.
pub struct ArtifactWriteContext<'a> {
    /// Pengenal eksekusi dari payload YAML.
    pub exec_id: &'a str,
    /// Direktori tujuan penyimpanan seluruh berkas artefak.
    pub output_dir: &'a Path,
    /// Batas georeferensi citra apabila tersedia.
    pub bounds: Option<GeoBounds>,
    /// Cincin poligon AOI opsional untuk memotong sel GeoJSON zonasi.
    pub aoi_ring: Option<&'a [(f64, f64)]>,
}

/// Spesifikasi penulisan berkas PNG masker biner berwarna transparan.
pub struct MaskPngSpec<'a> {
    /// Path berkas PNG tujuan.
    pub path: &'a Path,
    /// Warna RGB foreground `[r, g, b]` bagi piksel aktif.
    pub tint: [u8; 3],
}

/// Memastikan direktori induk berkas target sudah tersedia di disk sebelum penulisan.
fn ensure_parent_dir(path: &Path) -> Result<()> {
    match path.parent().filter(|p| !p.as_os_str().is_empty()) {
        Some(parent) => fs::create_dir_all(parent).map_err(|e| PluginError::Io(e.to_string())),
        None => Ok(()),
    }
}

/// Memeriksa apakah path berada di dalam direktori terabaikan saat pemindaian aset.
fn is_ignored_path(path: &Path) -> bool {
    path.components().any(|comp| {
        let name = comp.as_os_str().to_string_lossy();
        IGNORED_DIRS.iter().any(|ignored| name == *ignored)
    })
}

/// Memeriksa apakah ekstensi berkas termasuk format citra aerial yang didukung.
fn is_supported_image_file(path: &Path) -> bool {
    let lower = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let is_image_ext = SUPPORTED_IMAGE_EXTS.iter().any(|ext| lower.ends_with(ext))
        || lower.ends_with(SUPPORTED_TIFF_EXT);
    path.is_file() && is_image_ext && !lower.contains("_vegetation_mask")
}

/// Mengembangkan satu path direktori/berkas menjadi daftar berkas citra valid secara rekursif.
fn expand_asset_path(path: PathBuf) -> Vec<PathBuf> {
    if path.is_dir() {
        collect_images_recursive(&path)
    } else if is_supported_image_file(&path) {
        vec![path]
    } else {
        Vec::new()
    }
}

/// Menjelajahi direktori secara rekursif murni guna mengumpulkan path berkas citra.
fn collect_images_recursive(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| !is_ignored_path(path))
        .flat_map(expand_asset_path)
        .collect()
}

/// Menentukan direktori sumber citra bagi binary `experiment` dari argumen atau kandidat baku.
///
/// # Arguments
/// * `explicit` - Nilai flag `--images` opsional.
///
/// # Returns
/// `PathBuf` menuju direktori citra sasaran.
pub fn resolve_default_images_dir(explicit: Option<&str>) -> PathBuf {
    if let Some(raw) = explicit {
        return PathBuf::from(raw);
    }
    [
        "assets",
        "../Module-6-Experiment/assets",
        "../../Module-6-Experiment/assets",
        "../../test-data",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_dir())
    .unwrap_or_else(|| PathBuf::from("assets"))
}

/// Memindai direktori secara rekursif guna menemukan seluruh aset citra aerial terurut leksikografis.
///
/// # Arguments
/// * `root_dir` - Path direktori akar pemindaian.
///
/// # Returns
/// Vektor `Vec<PathBuf>` terurut berisi berkas citra valid.
pub fn discover_image_assets(root_dir: &Path) -> Vec<PathBuf> {
    collect_images_recursive(root_dir)
        .into_iter()
        .collect::<BTreeSet<PathBuf>>()
        .into_iter()
        .collect()
}

/// Membaca berkas citra RGB dari disk menggunakan pemuat resmi Modul 4 `rgb_vegetation::load_image`.
///
/// # Arguments
/// * `image_path` - Path berkas citra masukan.
///
/// # Returns
/// [`rgb_vegetation::RgbArray`] dalam rentang `[0.0, 255.0]`.
///
/// # Errors
/// Mengembalikan [`PluginError`] jika berkas tidak ditemukan, korup, atau kosong.
pub fn load_raw_image(image_path: &Path) -> Result<rgb_vegetation::RgbArray> {
    let raw = rgb_vegetation::load_image(&image_path.to_string_lossy())
        .map_err(PluginError::from_module4)?;
    if raw.width == 0 || raw.height == 0 {
        Err(PluginError::Value("image has no pixels".into()))
    } else {
        Ok(raw)
    }
}

/// Membaca berkas PNG masker kanopi biner dari disk (`piksel > 0` aktif `1`).
///
/// # Arguments
/// * `mask_path` - Path berkas PNG masker.
///
/// # Returns
/// [`BinaryMask`] berdimensi sama dengan berkas masker.
///
/// # Errors
/// Mengembalikan [`PluginError::FileNotFound`] atau [`PluginError::Io`] bila pembacaan gagal.
pub fn load_mask_file(mask_path: &Path) -> Result<BinaryMask> {
    if !mask_path.is_file() {
        return Err(PluginError::FileNotFound(format!(
            "Mask file not found: {}",
            mask_path.display()
        )));
    }
    let luma = image::open(mask_path)
        .map_err(|e| PluginError::Io(e.to_string()))?
        .to_luma8();
    Ok(BinaryMask {
        width: luma.width() as usize,
        height: luma.height() as usize,
        data: luma.pixels().map(|p| u8::from(p[0] > 0)).collect(),
    })
}

/// Menghasilkan [`BinaryMask`] kanopi sesuai varian [`CanopyMaskSource`] pilihan pengguna.
///
/// # Arguments
/// * `raw` - Referensi citra RGB mentah Modul 4 (`[0.0, 255.0]`).
/// * `source` - Mode sumber masker kanopi ([`CanopyMaskSource`]).
///
/// # Returns
/// [`BinaryMask`] tervalidasi berdimensi identik dengan citra `raw`.
///
/// # Errors
/// Mengembalikan [`PluginError`] jika panggilan Modul 4 gagal, berkas tidak ada, atau dimensi tidak cocok.
pub fn resolve_canopy_from_source(
    raw: &rgb_vegetation::RgbArray,
    source: &CanopyMaskSource,
) -> Result<BinaryMask> {
    match source {
        CanopyMaskSource::Module4Index { method, threshold } => detect_canopy_module4(
            raw,
            &Module4MaskSpec {
                method: method.clone(),
                threshold: *threshold,
            },
        ),
        CanopyMaskSource::AutoChromatic(config) => {
            let norm = normalize_rgb(raw);
            Ok(detect_canopy_chromatic(&norm, config))
        }
        CanopyMaskSource::MaskFile(path) => load_mask_file(path)
            .and_then(|mask| validate_mask_dimensions(mask, (raw.width, raw.height))),
    }
}

/// Memastikan nilai YAML terurai berbentuk objek/mapping di tingkat teratas.
fn ensure_yaml_mapping(val: Value) -> Result<Value> {
    if val.is_object() {
        Ok(val)
    } else {
        Err(PluginError::Value(
            "Input YAML payload must be a mapping".into(),
        ))
    }
}

/// Membaca berkas payload YAML dari disk serta memvalidasi bentuk mapping teratas.
///
/// # Arguments
/// * `input_path` - Path berkas payload YAML.
///
/// # Returns
/// Nilai [`Value`] terparsing yang dipastikan berupa objek/mapping.
///
/// # Errors
/// Mengembalikan [`PluginError::FileNotFound`], [`PluginError::Io`], atau [`PluginError::Value`].
pub fn read_yaml_payload(input_path: &Path) -> Result<Value> {
    if !input_path.is_file() {
        return Err(PluginError::FileNotFound(format!(
            "Input payload file not found: {}",
            input_path.display()
        )));
    }
    let raw = fs::read_to_string(input_path).map_err(|e| PluginError::Io(e.to_string()))?;
    serde_yaml::from_str::<Value>(raw.trim_start_matches('\u{feff}'))
        .map_err(|e| PluginError::Value(e.to_string()))
        .and_then(ensure_yaml_mapping)
}

/// Menulis nilai [`Value`] ke disk dalam format YAML terstruktur sesuai kontrak Module 2.
///
/// # Arguments
/// * `path` - Path berkas `.yaml` tujuan.
/// * `value` - Referensi objek nilai yang akan diserialisasi.
///
/// # Returns
/// `Ok(())` bila berkas berhasil ditulis.
///
/// # Errors
/// Mengembalikan [`PluginError::Io`] bila gagal membuat direktori atau menulis berkas.
pub fn write_yaml_file(path: &Path, value: &Value) -> Result<()> {
    ensure_parent_dir(path)?;
    let text = serde_yaml::to_string(value).map_err(|e| PluginError::Io(e.to_string()))?;
    fs::write(path, text).map_err(|e| PluginError::Io(e.to_string()))
}

/// Menulis objek [`Value`] ke disk dalam format JSON (*pretty-printed*) bagi berkas GeoJSON.
///
/// # Arguments
/// * `path` - Path berkas `.geojson` tujuan.
/// * `value` - Referensi objek GeoJSON.
///
/// # Returns
/// `Ok(())` bila berkas berhasil ditulis.
///
/// # Errors
/// Mengembalikan [`PluginError::Io`] bila serialisasi atau penulisan gagal.
pub fn write_json_file(path: &Path, value: &Value) -> Result<()> {
    ensure_parent_dir(path)?;
    let text = serde_json::to_string_pretty(value).map_err(|e| PluginError::Io(e.to_string()))?;
    fs::write(path, text).map_err(|e| PluginError::Io(e.to_string()))
}

/// Menyimpan [`RgbaImage`] ke disk sebagai berkas PNG.
fn save_rgba_png(img: &RgbaImage, path: &Path) -> Result<()> {
    ensure_parent_dir(path)?;
    img.save(path).map_err(|e| PluginError::Io(e.to_string()))
}

/// Menyimpan peta klasifikasi kondisi tiga tingkat sebagai citra RGBA PNG transparan.
///
/// # Arguments
/// * `output` - Referensi hasil lengkap [`VegetationAnalysisOutput`].
/// * `path` - Path berkas PNG tujuan.
///
/// # Returns
/// `Ok(())` apabila penyimpanan berhasil.
///
/// # Errors
/// Mengembalikan [`PluginError`] bila proyeksi atau penulisan PNG gagal.
pub fn write_condition_png(output: &VegetationAnalysisOutput, path: &Path) -> Result<()> {
    project_condition_rgba(output).and_then(|img| save_rgba_png(&img, path))
}

/// Menyimpan masker biner gejala (klorosis atau nekrosis) sebagai PNG RGBA transparan.
///
/// # Arguments
/// * `mask` - Referensi masker biner [`BinaryMask`].
/// * `spec` - Spesifikasi path tujuan dan warna tint RGB ([`MaskPngSpec`]).
///
/// # Returns
/// `Ok(())` bila penyimpanan berhasil.
///
/// # Errors
/// Mengembalikan [`PluginError`] bila dimensi masker tidak cocok atau penulisan gagal.
pub fn write_mask_png(mask: &BinaryMask, spec: &MaskPngSpec<'_>) -> Result<()> {
    project_tinted_mask_rgba(mask, spec.tint).and_then(|img| save_rgba_png(&img, spec.path))
}

/// Mengekspor daftar [`ExperimentSummaryRow`] menjadi berkas CSV `module6_experiment_summary.csv`.
///
/// # Arguments
/// * `rows` - Irisan daftar baris hasil eksperimen.
/// * `output_path` - Path berkas CSV tujuan.
///
/// # Returns
/// `Ok(())` apabila berkas CSV berhasil ditulis.
///
/// # Errors
/// Mengembalikan [`PluginError::Io`] bila gagal membuat direktori atau menulis berkas.
pub fn write_summary_csv(rows: &[ExperimentSummaryRow], output_path: &Path) -> Result<()> {
    ensure_parent_dir(output_path)?;
    fs::write(output_path, format_summary_csv(rows)).map_err(|e| PluginError::Io(e.to_string()))
}

/// Merender panel komparatif 2x3 resolusi tinggi dan menyimpannya ke `{output_dir}/{stem}_module6_analysis.png`.
///
/// # Arguments
/// * `output` - Referensi hasil analisis lengkap Modul 6.
/// * `output_dir` - Direktori tujuan penyimpanan PNG panel.
///
/// # Returns
/// `PathBuf` berkas PNG yang berhasil disimpan.
///
/// # Errors
/// Mengembalikan [`PluginError`] bila perenderan atau penyimpanan PNG gagal.
pub fn generate_multipanel_visualization(
    output: &VegetationAnalysisOutput,
    output_dir: &Path,
) -> Result<PathBuf> {
    fs::create_dir_all(output_dir).map_err(|e| PluginError::Io(e.to_string()))?;
    let stem = Path::new(&output.image_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "analysis".to_string());
    let save_path = output_dir.join(format!("{stem}_module6_analysis.png"));
    render_multipanel_image(&PanelRenderSpec { output })?
        .save(&save_path)
        .map_err(|e| PluginError::Io(e.to_string()))?;
    Ok(save_path)
}

/// Membaca metadata `(id, version)` plugin dari berkas kontrak `plugin.yaml` tanpa memakai `manifest.json`.
///
/// # Returns
/// Pasangan `(plugin_id, version)`, atau nilai bawaan kargo apabila berkas tidak ditemukan.
pub fn load_manifest_metadata() -> (String, String) {
    let candidates = [
        std::env::current_dir().ok().map(|d| d.join("plugin.yaml")),
        std::env::current_exe()
            .ok()
            .and_then(|e| e.parent().map(|p| p.join("plugin.yaml"))),
        Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin.yaml")),
    ];

    let meta = candidates
        .into_iter()
        .flatten()
        .find_map(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_yaml::from_str::<Value>(&s).ok())
        .map(|v| v["metadata"].clone())
        .unwrap_or(Value::Null);

    (
        meta["id"]
            .as_str()
            .unwrap_or("vegetation-condition-analysis")
            .to_string(),
        meta["version"]
            .as_str()
            .unwrap_or(env!("CARGO_PKG_VERSION"))
            .to_string(),
    )
}

/// Menentukan direktori keluaran eksekusi plugin dari `payload["output_dir"]` atau direktori berkas hasil.
pub(crate) fn resolve_output_dir(payload: &Value, output_path: &Path) -> Result<PathBuf> {
    let fallback = std::path::absolute(output_path)
        .map_err(|e| PluginError::Io(e.to_string()))?
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    let raw = payload["output_dir"].as_str().unwrap_or("");
    let dir = if raw.trim().is_empty() || raw.starts_with("/absolute/") {
        fallback.clone()
    } else if fs::create_dir_all(raw).is_ok() {
        PathBuf::from(raw)
    } else {
        fallback
    };
    fs::create_dir_all(&dir).map_err(|e| PluginError::Io(e.to_string()))?;
    Ok(dir)
}

/// Menyimpan seluruh artefak raster PNG dan vektor GeoJSON plugin Module 2 ke disk.
///
/// # Arguments
/// * `output` - Referensi hasil analisis lengkap Modul 6.
/// * `ctx` - Konteks pengenal eksekusi, direktori keluaran, dan batas georeferensi ([`ArtifactWriteContext`]).
///
/// # Returns
/// Daftar [`ArtifactRecord`] bagi setiap berkas artefak yang tersimpan.
///
/// # Errors
/// Mengembalikan [`PluginError`] apabila penulisan berkas PNG atau GeoJSON gagal.
pub fn write_plugin_artifacts(
    output: &VegetationAnalysisOutput,
    ctx: &ArtifactWriteContext<'_>,
) -> Result<Vec<ArtifactRecord>> {
    let class_path = ctx
        .output_dir
        .join(format!("{}_condition_map.png", ctx.exec_id));
    write_condition_png(output, &class_path)?;

    let yellow_path = ctx
        .output_dir
        .join(format!("{}_yellowing_mask.png", ctx.exec_id));
    write_mask_png(
        &output.yellowing_mask,
        &MaskPngSpec {
            path: &yellow_path,
            tint: YELLOWING_TINT_RGB,
        },
    )?;

    let brown_path = ctx
        .output_dir
        .join(format!("{}_browning_mask.png", ctx.exec_id));
    write_mask_png(
        &output.browning_mask,
        &MaskPngSpec {
            path: &brown_path,
            tint: BROWNING_TINT_RGB,
        },
    )?;

    let base_artifacts = vec![
        ArtifactRecord {
            key: "condition_map".to_string(),
            file_path: class_path.to_string_lossy().into_owned(),
            format: "image/png",
            bounds: ctx.bounds,
        },
        ArtifactRecord {
            key: "yellowing_mask".to_string(),
            file_path: yellow_path.to_string_lossy().into_owned(),
            format: "image/png",
            bounds: ctx.bounds,
        },
        ArtifactRecord {
            key: "browning_mask".to_string(),
            file_path: brown_path.to_string_lossy().into_owned(),
            format: "image/png",
            bounds: ctx.bounds,
        },
    ];

    let vector_artifacts = match ctx.bounds {
        None => Vec::new(),
        Some(bounds) => {
            let extent = RasterExtent {
                bounds,
                width: output.canopy.width,
                height: output.canopy.height,
            };
            let zonation_path = ctx
                .output_dir
                .join(format!("{}_condition_zonation.geojson", ctx.exec_id));
            write_json_file(
                &zonation_path,
                &zonation_geojson_with_aoi(&output.cells, (&extent, ctx.aoi_ring)),
            )?;

            let plot_entry = if output.plots.is_empty() {
                None
            } else {
                let plots_path = ctx
                    .output_dir
                    .join(format!("{}_plot_condition.geojson", ctx.exec_id));
                write_json_file(
                    &plots_path,
                    &plots_geojson(&output.plots, &output.plot_rings),
                )?;
                Some(ArtifactRecord {
                    key: "plot_condition".to_string(),
                    file_path: plots_path.to_string_lossy().into_owned(),
                    format: "application/geo+json",
                    bounds: Some(bounds),
                })
            };

            std::iter::once(ArtifactRecord {
                key: "condition_zonation".to_string(),
                file_path: zonation_path.to_string_lossy().into_owned(),
                format: "application/geo+json",
                bounds: Some(bounds),
            })
            .chain(plot_entry)
            .collect()
        }
    };

    Ok(base_artifacts.into_iter().chain(vector_artifacts).collect())
}
