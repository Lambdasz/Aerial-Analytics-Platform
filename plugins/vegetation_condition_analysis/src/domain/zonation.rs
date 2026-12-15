//! Submodul M6.6 & M6.7: Zonasi Grid Spasial dan Evaluasi Kondisi Per-Plot Poligon.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::domain::condition::{dominant_condition, stats_from_accumulator};
use crate::models::{
    CanopyContext, ConditionAccumulator, GridCell, GridCoord, GridSpec, PlotAccumulator, PlotQuery,
    PlotResult, PluginError, Result, MAX_GRID_SIZE,
};
use crate::utils::{cartesian, safe_percentage, sortable_f64_key};

/// Kotak batas piksel `[min_x, max_x) × [min_y, max_y)` bagi area partisi zonasi.
struct PixelWindow {
    min_x: usize,
    min_y: usize,
    max_x: usize,
    max_y: usize,
}

/// Konteks internal partisi grid (jendela piksel, spesifikasi grid, dan selektor AOI opsional).
struct CellTarget<'a> {
    window: PixelWindow,
    spec: &'a GridSpec,
    keep: Option<&'a [bool]>,
}

/// Menghitung rentang indeks piksel `[awal, akhir)` pada partisi grid satu dimensi berawal dari `origin`.
fn span_bounds(origin_and_len: (usize, usize), parts: (usize, usize)) -> (usize, usize) {
    let (origin, len) = origin_and_len;
    let (grid_size, index) = parts;
    (
        origin + index * len / grid_size,
        origin + (index + 1) * len / grid_size,
    )
}

/// Memperluas kotak batas piksel `(x0, y0, x1, y1)` dengan satu indeks piksel linear pada citra selebar `width`.
fn expand_pixel_bounds(
    bounds: (usize, usize, usize, usize),
    index_and_width: (usize, usize),
) -> (usize, usize, usize, usize) {
    let (x0, y0, x1, y1) = bounds;
    let (index, width) = index_and_width;
    let x = index % width;
    let y = index / width;
    (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1))
}

/// Menghitung kotak batas piksel ketat (*tight bounding box*) seluruh piksel aktif pada selektor AOI.
fn selector_pixel_window(selector: &[bool], dims: (usize, usize)) -> Option<PixelWindow> {
    let (width, height) = dims;
    let (min_x, min_y, max_x, max_y) = selector
        .iter()
        .enumerate()
        .take(width * height)
        .filter(|&(_, &inside)| inside)
        .fold((width, height, 0usize, 0usize), |acc, (i, _)| {
            expand_pixel_bounds(acc, (i, width))
        });
    (min_x < max_x && min_y < max_y).then_some(PixelWindow {
        min_x,
        min_y,
        max_x,
        max_y,
    })
}

/// Memeriksa apakah indeks piksel `idx` lolos selektor AOI opsional pada [`CellTarget`].
fn is_pixel_selected(keep: Option<&[bool]>, idx: usize) -> bool {
    keep.is_none_or(|selector| selector.get(idx).copied().unwrap_or(false))
}

/// Menambahkan satu sampel piksel kanopi/kondisi ke akumulator sel grid.
fn accumulate_cell_pixel(
    state: (usize, ConditionAccumulator),
    ctx_and_idx: (&CanopyContext<'_>, usize),
) -> (usize, ConditionAccumulator) {
    let (evaluated, cond) = state;
    let (ctx, idx) = ctx_and_idx;
    let sample = (
        ctx.canopy.data.get(idx).copied().unwrap_or(0),
        ctx.classes.get(idx).copied().unwrap_or(0),
    );
    (evaluated + 1, cond.next(sample))
}

/// Mengagregasikan satu sel zonasi grid menggunakan produk Kartesius piksel, filter AOI, dan *fold*.
fn summarize_grid_cell(ctx: &CanopyContext<'_>, loc: (&CellTarget<'_>, GridCoord)) -> GridCell {
    let (target, coord) = loc;
    let span_w = target.window.max_x.saturating_sub(target.window.min_x);
    let span_h = target.window.max_y.saturating_sub(target.window.min_y);
    let (y0, y1) = span_bounds(
        (target.window.min_y, span_h),
        (target.spec.grid_size, coord.row),
    );
    let (x0, x1) = span_bounds(
        (target.window.min_x, span_w),
        (target.spec.grid_size, coord.col),
    );

    let (evaluated_pixels, acc) = cartesian(y0..y1, x0..x1)
        .map(|(y, x)| y * target.spec.width + x)
        .filter(|&idx| is_pixel_selected(target.keep, idx))
        .fold((0usize, ConditionAccumulator::ZERO), |state, idx| {
            accumulate_cell_pixel(state, (ctx, idx))
        });

    GridCell {
        row: coord.row,
        col: coord.col,
        x0,
        y0,
        x1,
        y1,
        canopy_pixels: acc.canopy,
        total_pixels: evaluated_pixels,
        vigorous: acc.vigorous,
        moderate: acc.moderate,
        severe: acc.severe,
    }
}

/// Membagi area evaluasi (citra penuh atau kotak ketat AOI) menjadi `grid_size x grid_size` sel zonasi.
///
/// Ketika selektor AOI diberikan, partisi grid hanya mencakup kotak piksel AOI, `total_pixels`
/// mencatat jumlah piksel ter-evaluasi di dalam AOI, dan sel dengan `0` piksel AOI dihilangkan.
///
/// # Arguments
/// * `ctx` - Konteks kanopi, grid VARI, dan kelas kondisi ([`CanopyContext`]).
/// * `grid_and_keep` - Pasangan `(grid_size, aoi_selector_opt)`.
///
/// # Returns
/// Daftar [`GridCell`] aktif yang memiliki minimal satu piksel ter-evaluasi.
///
/// # Errors
/// Mengembalikan [`PluginError::Value`] jika `grid_size` di luar `1..=64` atau citra kosong.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::generate_zonation_with_aoi;
/// use vegetation_condition::models::{BinaryMask, CanopyContext};
///
/// let canopy = BinaryMask { width: 4, height: 4, data: vec![1; 16] };
/// let vari = vec![0.4; 16];
/// let classes = vec![3; 16];
/// let ctx = CanopyContext { canopy: &canopy, vari_grid: &vari, classes: &classes };
/// let keep = [
///     true, true, false, false,
///     true, true, false, false,
///     false, false, false, false,
///     false, false, false, false,
/// ];
/// let cells = generate_zonation_with_aoi(&ctx, (1, Some(&keep)))?;
/// assert_eq!(cells.len(), 1);
/// assert_eq!(cells[0].total_pixels, 4);
/// # Ok::<(), vegetation_condition::models::PluginError>(())
/// ```
pub fn generate_zonation_with_aoi(
    ctx: &CanopyContext<'_>,
    grid_and_keep: (usize, Option<&[bool]>),
) -> Result<Vec<GridCell>> {
    let (grid_size, keep) = grid_and_keep;
    if grid_size == 0 || grid_size > MAX_GRID_SIZE {
        return Err(PluginError::Value(format!(
            "grid_size must be between 1 and {MAX_GRID_SIZE}, got {grid_size}"
        )));
    }
    if ctx.canopy.width == 0 || ctx.canopy.height == 0 {
        return Err(PluginError::Value("image has no pixels".into()));
    }
    let window = match keep {
        Some(selector) => {
            let Some(tight) =
                selector_pixel_window(selector, (ctx.canopy.width, ctx.canopy.height))
            else {
                return Ok(Vec::new());
            };
            tight
        }
        None => PixelWindow {
            min_x: 0,
            min_y: 0,
            max_x: ctx.canopy.width,
            max_y: ctx.canopy.height,
        },
    };
    let spec = GridSpec {
        width: ctx.canopy.width,
        height: ctx.canopy.height,
        grid_size,
    };
    let target = CellTarget {
        window,
        spec: &spec,
        keep,
    };
    Ok(cartesian(0..grid_size, 0..grid_size)
        .map(|(row, col)| GridCoord { row, col })
        .map(|coord| summarize_grid_cell(ctx, (&target, coord)))
        .filter(|cell| cell.total_pixels > 0)
        .collect())
}

/// Membagi citra penuh menjadi `grid_size x grid_size` sel zonasi dan merangkum distribusi kelas tiap sel.
///
/// # Arguments
/// * `ctx` - Konteks kanopi, grid VARI, dan kelas kondisi ([`CanopyContext`]).
/// * `grid_size` - Jumlah partisi per sumbu pada rentang `1..=64`.
///
/// # Returns
/// Daftar [`GridCell`] berjumlah hingga `grid_size * grid_size`.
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
    generate_zonation_with_aoi(ctx, (grid_size, None))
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

/// Membentuk sampel `(mask, class_code, vari)` untuk satu piksel plot pada indeks `i`.
fn plot_pixel_sample(ctx: &CanopyContext<'_>, index_and_mask: (usize, u8)) -> (u8, u8, f64) {
    let (i, mask) = index_and_mask;
    (
        mask,
        ctx.classes.get(i).copied().unwrap_or(0),
        ctx.vari_grid.get(i).copied().unwrap_or(0.0),
    )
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
        .zip(
            ctx.canopy
                .data
                .iter()
                .copied()
                .enumerate()
                .map(|entry| plot_pixel_sample(ctx, entry)),
        )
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
/// Vektor referensi `&PlotResult` terurut menurun berdasarkan `mean_vari` (tanpa clone).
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
/// let plots = [mk("A", 0.1), mk("B", 0.4), mk("C", 0.2)];
/// let ranked = rank_plots_descending(&plots);
/// assert_eq!(ranked[0].plot_id, "B");
/// ```
pub fn rank_plots_descending(plots: &[PlotResult]) -> Vec<&PlotResult> {
    plots
        .iter()
        .enumerate()
        .map(|(idx, plot)| ((Reverse(sortable_f64_key(plot.mean_vari)), idx), plot))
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
