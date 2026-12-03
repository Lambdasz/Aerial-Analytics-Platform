//! Orkestrator pipeline analitik murni dari masukan citra + konfigurasi menuju luaran terstruktur.

use crate::domain::adapter::{apply_aoi_selector, normalize_rgb, summarize_module4_metrics};
use crate::domain::browning::detect_browning;
use crate::domain::condition::{classify_vegetation_condition, dominant_condition};
use crate::domain::georef::polygon_pixel_mask;
use crate::domain::greenness::{calculate_mean_canopy_vari, calculate_vari_grid};
use crate::domain::spectral::analyze_color_characteristics;
use crate::domain::yellowing::detect_yellowing;
use crate::domain::zonation::{compare_plots, evaluate_plot, generate_zonation};
use crate::models::{
    AnalysisInput, CanopyContext, CanopyView, PlotQuery, PlotResult, PlotRingEntry, PluginError,
    RasterExtent, Result, VegetationAnalysisOutput,
};
use crate::utils::safe_percentage;

/// Hasil agregasi evaluasi seluruh plot pada sebuah citra beserta daftar peringatan luar batas.
struct EvaluatedPlots {
    plots: Vec<PlotResult>,
    rings: Vec<PlotRingEntry>,
    warnings: Vec<String>,
}

/// Hasil evaluasi satu poligon plot terhadap batas raster citra.
enum PlotEvalOutcome {
    Matched {
        result: PlotResult,
        ring: PlotRingEntry,
    },
    OutOfBounds(String),
}

/// Mengevaluasi seluruh poligon plot pada citra bergeoreferensi secara murni tanpa mutasi.
fn evaluate_all_plots(
    ctx: &CanopyContext<'_>,
    input_and_extent: (&AnalysisInput<'_>, Option<&RasterExtent>),
) -> EvaluatedPlots {
    let (input, extent_opt) = input_and_extent;
    let Some(extent) = extent_opt else {
        let warnings = if input.plot_requests.is_empty() {
            Vec::new()
        } else {
            vec!["plots ignored because the image has no georeference".to_string()]
        };
        return EvaluatedPlots {
            plots: Vec::new(),
            rings: Vec::new(),
            warnings,
        };
    };

    let evaluated: Vec<PlotEvalOutcome> = input
        .plot_requests
        .iter()
        .map(|req| {
            let selector = polygon_pixel_mask(extent, &req.ring);
            if selector.iter().any(|&k| k) {
                let query = PlotQuery {
                    plot_id: &req.plot_id,
                    keep: &selector,
                };
                PlotEvalOutcome::Matched {
                    result: evaluate_plot(ctx, &query),
                    ring: (req.plot_id.clone(), req.ring.clone()),
                }
            } else {
                PlotEvalOutcome::OutOfBounds(format!(
                    "plot '{}' does not overlap the image extent",
                    req.plot_id
                ))
            }
        })
        .collect();

    let plots = evaluated
        .iter()
        .filter_map(|item| match item {
            PlotEvalOutcome::Matched { result, .. } => Some(result.clone()),
            PlotEvalOutcome::OutOfBounds(_) => None,
        })
        .collect();
    let rings = evaluated
        .iter()
        .filter_map(|item| match item {
            PlotEvalOutcome::Matched { ring, .. } => Some(ring.clone()),
            PlotEvalOutcome::OutOfBounds(_) => None,
        })
        .collect();
    let warnings = evaluated
        .iter()
        .filter_map(|item| match item {
            PlotEvalOutcome::OutOfBounds(warn) => Some(warn.clone()),
            PlotEvalOutcome::Matched { .. } => None,
        })
        .collect();

    EvaluatedPlots {
        plots,
        rings,
        warnings,
    }
}

/// Menjalankan seluruh pipeline analitik murni Modul 6 (M6.1 s/d M6.7) atas satu citra masukan.
///
/// Bebas efek samping disk, menggunakan metrik hijau langsung dari Modul 4 (`rgb_vegetation`),
/// dan melakukan pembatasan AOI apabila georeferensi valid tersedia.
///
/// # Arguments
/// * `input` - Konteks masukan lengkap ([`AnalysisInput`]).
///
/// # Returns
/// Struktur keluaran komprehensif [`VegetationAnalysisOutput`].
///
/// # Errors
/// Mengembalikan [`PluginError::Value`] jika citra berdimensi nol atau konfigurasi grid zonasi tidak valid.
///
/// # Examples
/// ```
/// use rgb_vegetation::RgbArray;
/// use vegetation_condition::domain::analyze_vegetation_scene;
/// use vegetation_condition::models::{AnalysisInput, BinaryMask, PipelineConfig};
///
/// let raw = RgbArray {
///     width: 2,
///     height: 2,
///     pixels: vec![[30.0, 180.0, 30.0], [30.0, 180.0, 30.0], [100.0, 100.0, 100.0], [100.0, 100.0, 100.0]],
/// };
/// let canopy = BinaryMask { width: 2, height: 2, data: vec![1, 1, 0, 0] };
/// let cfg = PipelineConfig::canonical();
/// let input = AnalysisInput {
///     image_name: "sample.png",
///     raw_rgb: &raw,
///     canopy: &canopy,
///     config: &cfg,
///     bounds: None,
///     aoi_ring: None,
///     plot_requests: &[],
/// };
/// let out = analyze_vegetation_scene(&input)?;
/// assert_eq!(out.vegetation_pixels, 2);
/// assert!((out.vegetation_coverage_pct - 50.0).abs() < 1e-6);
/// # Ok::<(), vegetation_condition::models::PluginError>(())
/// ```
pub fn analyze_vegetation_scene(input: &AnalysisInput<'_>) -> Result<VegetationAnalysisOutput> {
    let width = input.raw_rgb.width;
    let height = input.raw_rgb.height;
    if width == 0 || height == 0 {
        return Err(PluginError::Value("image has no pixels".into()));
    }

    let extent_opt = input.bounds.map(|bounds| RasterExtent {
        bounds,
        width,
        height,
    });

    let aoi_selector = input
        .aoi_ring
        .and_then(|ring| extent_opt.as_ref().map(|ex| polygon_pixel_mask(ex, ring)));

    let effective_canopy = match &aoi_selector {
        Some(selector) => apply_aoi_selector(input.canopy, selector),
        None => input.canopy.clone(),
    };

    let no_georef_warning = input
        .bounds
        .is_none()
        .then(|| "no georeference available; vector artifacts omitted".to_string());
    let aoi_ignored_warning = (input.aoi_ring.is_some() && aoi_selector.is_none())
        .then(|| "AOI ignored because the image has no georeference".to_string());

    let normalized_rgb = normalize_rgb(input.raw_rgb);
    let vari_grid = calculate_vari_grid(&normalized_rgb, &effective_canopy);
    let mean_vari = calculate_mean_canopy_vari(&vari_grid, &effective_canopy);
    let color_stats = analyze_color_characteristics(&normalized_rgb, &effective_canopy);

    let (classes, condition_stats) =
        classify_vegetation_condition((&vari_grid, &effective_canopy), input.config.thresholds);
    let dominant = dominant_condition(&condition_stats);

    let canopy_view = CanopyView {
        rgb: &normalized_rgb,
        canopy: &effective_canopy,
    };
    let (yellowing_mask, yellowing_pct) = detect_yellowing(&canopy_view, &input.config.yellowing);
    let (browning_mask, browning_pct) = detect_browning(&canopy_view, &input.config.browning);
    let module4_metrics = summarize_module4_metrics(input.raw_rgb, &effective_canopy);

    let canopy_ctx = CanopyContext {
        canopy: &effective_canopy,
        vari_grid: &vari_grid,
        classes: &classes,
    };
    let cells = generate_zonation(&canopy_ctx, input.config.grid_size)?;
    let evaluated_plots = evaluate_all_plots(&canopy_ctx, (input, extent_opt.as_ref()));
    let (highest_plot_id, lowest_plot_id) = compare_plots(&evaluated_plots.plots);

    let total_pixels = match &aoi_selector {
        Some(sel) => sel.iter().filter(|&&k| k).count(),
        None => width * height,
    };
    let vegetation_pixels = condition_stats.total_vegetation_pixels;
    let vegetation_coverage_pct = safe_percentage(vegetation_pixels, total_pixels);

    let warnings: Vec<String> = [no_georef_warning, aoi_ignored_warning]
        .into_iter()
        .flatten()
        .chain(evaluated_plots.warnings)
        .collect();

    Ok(VegetationAnalysisOutput {
        image_name: input.image_name.to_string(),
        total_pixels,
        vegetation_pixels,
        vegetation_coverage_pct,
        normalized_rgb,
        canopy: effective_canopy,
        vari_grid,
        mean_vari,
        color_stats,
        classes,
        condition_stats,
        dominant_condition: dominant,
        yellowing_mask,
        yellowing_pct,
        browning_mask,
        browning_pct,
        module4_metrics,
        cells,
        plots: evaluated_plots.plots,
        plot_rings: evaluated_plots.rings,
        highest_plot_id,
        lowest_plot_id,
        warnings,
    })
}
