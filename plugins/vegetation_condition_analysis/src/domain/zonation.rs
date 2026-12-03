//! Submodul M6.6 & M6.7: Zonasi Grid Spasial dan Evaluasi Kondisi Per-Plot Poligon.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::domain::condition::{dominant_condition, stats_from_accumulator};
use crate::models::{
    CanopyContext, ConditionAccumulator, GridCell, GridCoord, GridSpec, PlotAccumulator, PlotQuery,
    PlotResult, PluginError, Result, MAX_GRID_SIZE,
};
use crate::utils::{safe_percentage, sortable_f64_key};

/// Menghitung rentang indeks piksel `[awal, akhir)` pada partisi grid satu dimensi.
fn axis_bounds(total: usize, parts: (usize, usize)) -> (usize, usize) {
    let (grid_size, index) = parts;
    (index * total / grid_size, (index + 1) * total / grid_size)
}

/// Mengagregasikan satu sel zonasi grid menggunakan produk Kartesius piksel dan *fold*.
fn summarize_grid_cell(ctx: &CanopyContext<'_>, loc: (&GridSpec, GridCoord)) -> GridCell {
    let (spec, coord) = loc;
    let (y0, y1) = axis_bounds(spec.height, (spec.grid_size, coord.row));
    let (x0, x1) = axis_bounds(spec.width, (spec.grid_size, coord.col));
    let total_pixels = (y1.saturating_sub(y0)) * (x1.saturating_sub(x0));

    let acc = (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| y * spec.width + x))
        .map(|idx| {
            (
                ctx.canopy.data.get(idx).copied().unwrap_or(0),
                ctx.classes.get(idx).copied().unwrap_or(0),
            )
        })
        .fold(ConditionAccumulator::ZERO, ConditionAccumulator::next);

    GridCell {
        row: coord.row,
        col: coord.col,
        x0,
        y0,
        x1,
        y1,
        canopy_pixels: acc.canopy,
        total_pixels,
        vigorous: acc.vigorous,
        moderate: acc.moderate,
        severe: acc.severe,
    }
}

/// Membagi citra menjadi `grid_size x grid_size` sel zonasi dan merangkum distribusi kelas tiap sel.
///
/// # Arguments
/// * `ctx` - Konteks kanopi, grid VARI, dan kelas kondisi ([`CanopyContext`]).
/// * `grid_size` - Jumlah partisi per sumbu pada rentang `1..=64`.
///
/// # Returns
/// Daftar [`GridCell`] berjumlah `grid_size * grid_size`.
///
/// # Errors
/// Mengembalikan [`PluginError::Value`] jika `grid_size` di luar `1..=64` atau citra kosong.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::generate_zonation;
/// use vegetation_condition::models::{BinaryMask, CanopyContext};
///
/// let canopy = BinaryMask { width: 7, height: 5, data: vec![1; 35] };
/// let vari = vec![0.4; 35];
/// let classes = vec![3; 35];
/// let ctx = CanopyContext { canopy: &canopy, vari_grid: &vari, classes: &classes };
/// assert_eq!(generate_zonation(&ctx, 3)?.len(), 9);
/// # Ok::<(), vegetation_condition::models::PluginError>(())
/// ```
pub fn generate_zonation(ctx: &CanopyContext<'_>, grid_size: usize) -> Result<Vec<GridCell>> {
    if grid_size == 0 || grid_size > MAX_GRID_SIZE {
        return Err(PluginError::Value(format!(
            "grid_size must be between 1 and {MAX_GRID_SIZE}, got {grid_size}"
        )));
    }
    if ctx.canopy.width == 0 || ctx.canopy.height == 0 {
        return Err(PluginError::Value("image has no pixels".into()));
    }
    let spec = GridSpec {
        width: ctx.canopy.width,
        height: ctx.canopy.height,
        grid_size,
    };
    Ok((0..grid_size)
        .flat_map(|row| (0..grid_size).map(move |col| GridCoord { row, col }))
        .map(|coord| summarize_grid_cell(ctx, (&spec, coord)))
        .collect())
}

/// Menentukan kelas kondisi dominan beserta persentase porsinya pada satu sel zonasi.
///
/// # Arguments
/// * `cell` - Referensi [`GridCell`].
///
/// # Returns
/// Pasangan `(nama_kelas_dominan, persentase_porsi)`.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::cell_dominant;
/// use vegetation_condition::models::GridCell;
///
/// let cell = GridCell {
///     row: 0, col: 0, x0: 0, y0: 0, x1: 4, y1: 4,
///     canopy_pixels: 10, total_pixels: 16, vigorous: 2, moderate: 6, severe: 2,
/// };
/// let (label, share) = cell_dominant(&cell);
/// assert_eq!(label, "moderate_stress");
/// assert!((share - 60.0).abs() < 1e-9);
/// ```
pub fn cell_dominant(cell: &GridCell) -> (&'static str, f64) {
    if cell.canopy_pixels == 0 {
        return ("none", 0.0);
    }
    let pick = [
        ("vigorous", cell.vigorous),
        ("moderate_stress", cell.moderate),
        ("severe_stress", cell.severe),
    ]
    .into_iter()
    .max_by_key(|&(_, count)| count)
    .unwrap_or(("none", 0));
    (pick.0, safe_percentage(pick.1, cell.canopy_pixels))
}

/// Mengevaluasi ringkasan kondisi kanopi di dalam satu plot poligon secara fungsional murni.
///
/// # Arguments
/// * `ctx` - Konteks kanopi, grid VARI, dan kelas kondisi ([`CanopyContext`]).
/// * `query` - Pengenal plot serta mask selektor boolean poligon ([`PlotQuery`]).
///
/// # Returns
/// Struktur [`PlotResult`] berisi rata-rata VARI, sebaran kelas, dan kondisi dominan.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::evaluate_plot;
/// use vegetation_condition::models::{BinaryMask, CanopyContext, PlotQuery};
///
/// let canopy = BinaryMask { width: 4, height: 1, data: vec![1, 1, 0, 1] };
/// let vari = [0.4, 0.1, 0.0, 0.3];
/// let classes = [3, 2, 0, 3];
/// let ctx = CanopyContext { canopy: &canopy, vari_grid: &vari, classes: &classes };
/// let res = evaluate_plot(&ctx, &PlotQuery { plot_id: "A", keep: &[true, true, true, false] });
/// assert_eq!(res.canopy_pixels, 2);
/// assert!((res.mean_vari - 0.25).abs() < 1e-9);
/// ```
pub fn evaluate_plot(ctx: &CanopyContext<'_>, query: &PlotQuery<'_>) -> PlotResult {
    let acc = query
        .keep
        .iter()
        .copied()
        .zip(ctx.canopy.data.iter().copied().enumerate().map(|(i, m)| {
            (
                m,
                ctx.classes.get(i).copied().unwrap_or(0),
                ctx.vari_grid.get(i).copied().unwrap_or(0.0),
            )
        }))
        .fold(PlotAccumulator::ZERO, PlotAccumulator::next);

    let stats = stats_from_accumulator(&acc.condition);
    let mean_vari = if acc.vari.count == 0 {
        0.0
    } else {
        acc.vari.sum / acc.vari.count as f64
    };

    PlotResult {
        plot_id: query.plot_id.to_string(),
        canopy_pixels: acc.condition.canopy,
        total_pixels: acc.total_pixels,
        mean_vari,
        vigorous_pct: stats.vigorous_pct,
        moderate_pct: stats.moderate_pct,
        severe_pct: stats.severe_pct,
        dominant_condition: dominant_condition(&stats).to_string(),
    }
}

/// Mengurutkan daftar [`PlotResult`] dari rata-rata VARI tertinggi ke terendah melalui `BTreeMap` tanpa mutasi *in-place*.
///
/// # Arguments
/// * `plots` - Irisan daftar [`PlotResult`].
///
/// # Returns
/// Vektor [`PlotResult`] terurut menurun berdasarkan `mean_vari`.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::rank_plots_descending;
/// use vegetation_condition::models::PlotResult;
///
/// let mk = |id: &str, v: f64| PlotResult {
///     plot_id: id.into(), canopy_pixels: 5, total_pixels: 5, mean_vari: v,
///     vigorous_pct: 0.0, moderate_pct: 0.0, severe_pct: 0.0, dominant_condition: "vigorous".into(),
/// };
/// let ranked = rank_plots_descending(&[mk("A", 0.1), mk("B", 0.4), mk("C", 0.2)]);
/// assert_eq!(ranked[0].plot_id, "B");
/// ```
pub fn rank_plots_descending(plots: &[PlotResult]) -> Vec<PlotResult> {
    plots
        .iter()
        .enumerate()
        .map(|(idx, plot)| {
            (
                (Reverse(sortable_f64_key(plot.mean_vari)), idx),
                plot.clone(),
            )
        })
        .collect::<BTreeMap<_, _>>()
        .into_values()
        .collect()
}

/// Mengidentifikasi pengenal plot tersehat (`highest`) dan paling stres (`lowest`) menurut rata-rata VARI.
///
/// # Arguments
/// * `plots` - Irisan daftar [`PlotResult`].
///
/// # Returns
/// Pasangan `(highest_plot_id, lowest_plot_id)`, atau `(None, None)` apabila daftar kosong.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::compare_plots;
///
/// assert_eq!(compare_plots(&[]), (None, None));
/// ```
pub fn compare_plots(plots: &[PlotResult]) -> (Option<String>, Option<String>) {
    let ranked = rank_plots_descending(plots);
    (
        ranked.first().map(|p| p.plot_id.clone()),
        ranked.last().map(|p| p.plot_id.clone()),
    )
}
