//! Plot Analytics Orchestration & Sliced Metric Reducer (Module 9).
//!
//! Bertanggung jawab mengatur eksekusi analisis geospasial untuk kumpulan Plot
//! dari citra Orthomosaic (`map_storage`), mengeksekusi plugin per slice secara sekuensial,
//! serta mereduksi dan mengagregasikan metrik antar-slice ke tabel `plot_indicator`.
//!
//! Gaya penulisan mengikuti NFR-9.1.4–9.1.7 (`src/modules/module-09/REQUIREMENTS.md`):
//! percabangan dengan `match`, tanpa binding mutable, tanpa loop imperatif atas
//! koleksi. Iterasi sekuensial yang melibatkan `await` ditulis sebagai rekursi
//! (`Box::pin`) yang membawa akumulator secara *by value*.

use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::Emitter;

use crate::modules::module_03::ortho_source::clipper::clip_orthomosaic_for_plot;
use crate::modules::module_03::ortho_source::clipper::clipper_geometry_logic::{
    calculate_slices, pixel_bbox_to_wgs84_bounds, polygon_to_pixel_bbox,
};
use crate::modules::module_03::ortho_source::clipper::clipper_struct::{PixelBBox, SliceWindow};
use crate::modules::module_03::ortho_source::ortho_metadata_struct::StoredImageMetadata;
use crate::modules::module_03::ortho_source::store::get_ortho_image;
use crate::modules::module_03::MapStore;
use crate::modules::module_09::appended;
use crate::modules::module_09::indicators::{normalise_indicators, save_indicators};
use crate::modules::module_09::layer::{CLASSIFICATION_KEY, FILL_COLOR_KEY};
use crate::modules::module_09::plots::{get_plot, polygon_from_geometry, PlotRecord};
use crate::plugin_manager::error::CommandError;
use crate::plugin_manager::executor::{
    start_plugin_job, ActiveJobTracker, JobStatusDto, StartJobRequestDto,
};
use crate::plugin_manager::models::StandardJobResultDto;

/// Parameter request analisis plot berbasis orthomosaic.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysePlotsOrthoPayload {
    /// Orthomosaic to analyse.
    pub ortho_id: String,
    /// Plots to analyse.
    pub plot_ids: Vec<String>,
    /// Id of the plugin that produced the value.
    pub plugin_id: String,
    /// Run parameters by name.
    #[serde(default)]
    pub parameters: HashMap<String, Value>,
}

/// Hasil ringkasan akhir dari eksekusi analisis plot orthomosaic.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlotAnalysisOutcome {
    /// Number of plots analysed successfully.
    pub successful_plots: usize,
    /// Plots that failed, with the reason.
    pub failed_plots: Vec<String>,
    /// Number of slices processed across all plots.
    pub total_slices_processed: usize,
}

/// Event progres analisis plot yang dikirim ke UI via channel `plot-analysis-progress`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlotAnalysisProgressEvent {
    /// Current stage.
    pub stage: String,
    /// Zero-based index of the current plot.
    pub plot_index: usize,
    /// Number of plots.
    pub total_plots: usize,
    /// Name of the current plot.
    pub plot_name: String,
    /// Zero-based index of the current slice.
    pub slice_index: usize,
    /// Number of slices in the current plot.
    pub total_slices: usize,
    /// Overall progress in percent.
    pub percent: f64,
    /// Readable progress message.
    pub message: String,
}

// ============================================================================
// 1. FUNCTIONAL CORE (Pure Functions, Zero I/O)
// ============================================================================

/// Cara sebuah metrik digabung antar-slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MetricKind {
    /// Hitungan / jumlah piksel: dijumlahkan.
    Count,
    /// Rasio / persentase: dirata-rata (terbobot bila memungkinkan).
    Ratio,
}

/// Pure: klasifikasi metrik dari namanya.
fn metric_kind(key: &str) -> MetricKind {
    let lower = key.to_lowercase();
    let mentions = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    match (
        mentions(&["count", "pixel", "total", "trees"]),
        mentions(&["pct", "percent", "ratio"]),
    ) {
        (true, false) => MetricKind::Count,
        _ => MetricKind::Ratio,
    }
}

/// Pure: pembulatan 4 desimal.
fn round4(value: f64) -> f64 {
    (value * 10000.0).round() / 10000.0
}

/// Pure: seluruh key unik dari semua slice, urut sesuai kemunculan pertama.
fn unique_keys(slice_metrics: &[Value]) -> Vec<String> {
    let all: Vec<&String> = slice_metrics
        .iter()
        .filter_map(Value::as_object)
        .flat_map(|map| map.keys())
        .collect();
    all.iter()
        .enumerate()
        .filter(|(index, key)| !all[..*index].contains(key))
        .map(|(_, key)| (*key).clone())
        .collect()
}

/// Pure: bobot slice = `sampled_pixels` (atau `total_pixels`), minimal 1.
fn slice_weight(metrics: &Value) -> f64 {
    metrics
        .get("sampled_pixels")
        .or_else(|| metrics.get("total_pixels"))
        .and_then(Value::as_f64)
        .unwrap_or(1.0)
        .max(1.0)
}

/// Pure: rata-rata terbobot bila setiap slice punya nilai, selain itu rata-rata biasa.
fn ratio_mean(numbers: &[f64], weights: &[f64], total_weight: f64) -> f64 {
    match total_weight > 0.0 && numbers.len() == weights.len() {
        true => {
            numbers
                .iter()
                .zip(weights)
                .map(|(value, weight)| value * weight)
                .sum::<f64>()
                / total_weight
        }
        false => numbers.iter().sum::<f64>() / numbers.len() as f64,
    }
}

/// Pure: nilai gabungan satu key, atau `None` bila tidak ada nilai yang bisa digabung.
fn aggregate_key(
    key: &str,
    slice_metrics: &[Value],
    weights: &[f64],
    total_weight: f64,
) -> Option<Value> {
    let values = || slice_metrics.iter().filter_map(|metrics| metrics.get(key));
    let numbers: Vec<f64> = values().filter_map(Value::as_f64).collect();
    let text = values()
        .filter_map(Value::as_str)
        .find(|text| !text.is_empty());
    match (numbers.is_empty(), metric_kind(key)) {
        (true, _) => text.map(|text| json!(text)),
        (false, MetricKind::Count) => Some(json!(numbers.iter().sum::<f64>().round() as i64)),
        (false, MetricKind::Ratio) => {
            Some(json!(round4(ratio_mean(&numbers, weights, total_weight))))
        }
    }
}

/// Metrik yang hanya berlaku untuk satu slice: warna dan kelas tutupan yang
/// diberikan plugin per slice. Teks digabung dengan mengambil slice pertama,
/// sehingga plot multi-slice akan mewarisi warna/kelas slice pertama saja,
/// padahal persentasenya dihitung ulang dari semua slice. Maka keduanya
/// dibuang; plot tampil dengan gaya bawaan layer (`layer::plot_color`).
const SLICE_ONLY_KEYS: [&str; 2] = [FILL_COLOR_KEY, CLASSIFICATION_KEY];

/// Pure: gabungan beberapa slice (minimal dua).
fn aggregate_many(slice_metrics: &[Value]) -> Value {
    let weights: Vec<f64> = slice_metrics.iter().map(slice_weight).collect();
    let total_weight: f64 = weights.iter().sum();

    let aggregated: serde_json::Map<String, Value> = unique_keys(slice_metrics)
        .into_iter()
        .filter(|key| !SLICE_ONLY_KEYS.contains(&key.as_str()))
        .filter_map(|key| {
            aggregate_key(&key, slice_metrics, &weights, total_weight).map(|value| (key, value))
        })
        .collect();

    // Rekalibrasi persentase bila piksel vegetasi & piksel sampel tersedia.
    let vegetation = aggregated.get("vegetation_pixels").and_then(Value::as_f64);
    let sampled = aggregated
        .get("sampled_pixels")
        .or_else(|| aggregated.get("total_pixels"))
        .and_then(Value::as_f64);
    let recomputed = vegetation
        .zip(sampled)
        .filter(|(_, sample)| *sample > 0.0)
        .map(|(veg, sample)| round4((veg / sample) * 100.0));

    Value::Object(
        aggregated
            .into_iter()
            .map(|(key, value)| match (key.as_str(), recomputed) {
                ("coverage_percentage" | "vegetation_coverage_pct", Some(pct)) => (key, json!(pct)),
                _ => (key, value),
            })
            .collect(),
    )
}

/// Pure: Menggabungkan (*aggregate/reduce*) hasil metrik dari beberapa slice menjadi satu metrik plot utuh.
///
/// **Aturan Agregasi**:
/// 1. Jika slice tunggal (`slice_metrics.len() == 1`), metrik dikembalikan langsung tanpa modifikasi.
/// 2. Metrik bertipe count/piksel (misal `sampled_pixels`, `vegetation_pixels`, `tree_count`) dijumlahkan (`sum`).
/// 3. Metrik bertipe rasio/persentase (misal `coverage_percentage`, `vegetation_coverage_pct`)
///    dihitung sebagai rata-rata terbobot (*weighted average*) menggunakan `sampled_pixels` atau `total_pixels` jika tersedia.
/// 4. Jika jumlah piksel vegetasi dan sampel diketahui, persentase coverage dihitung ulang secara deterministik.
/// 5. Untuk lebih dari satu slice, `fill_color` dan `classification` dibuang (`SLICE_ONLY_KEYS`).
pub fn aggregate_slice_metrics(slice_metrics: &[Value]) -> Value {
    match slice_metrics {
        [] => json!({}),
        [single] => single.clone(),
        many => aggregate_many(many),
    }
}

/// Bantalan, ukuran potongan, dan tumpang tindih (piksel) yang dipakai
/// `clip_orthomosaic_for_plot` (Modul 3) saat memotong plot menjadi slice.
/// Bila Modul 3 mengubahnya, ukuran slice tidak lagi cocok dan
/// [`slice_bounds`] jatuh ke titik berat plot, bukan ke posisi yang salah.
const CLIP_PADDING_PX: u32 = 10;
const SLICE_CHUNK_PX: u32 = 1024;
const SLICE_OVERLAP_PX: u32 = 32;

/// Pure: ukuran piksel raster orthomosaic yang bisa dipotong Modul 3, sesuai
/// urutan sumbernya (`original.tif`, lalu `display.png` / `display.jpg`).
fn raster_sizes(meta: &StoredImageMetadata) -> Vec<[u32; 2]> {
    [meta.dimensions, meta.display_dimensions]
        .into_iter()
        .flatten()
        .collect()
}

/// Pure: kotak piksel satu jendela slice.
fn window_bbox(window: &SliceWindow) -> PixelBBox {
    PixelBBox {
        min_col: window.col_offset,
        min_row: window.row_offset,
        max_col: window.col_offset + window.width,
        max_row: window.row_offset + window.height,
    }
}

/// Pure: batas WGS84 `[min_lon, min_lat, max_lon, max_lat]` setiap slice bila
/// plot dipotong dari raster berukuran `[width, height]`; `None` bila jendela
/// yang dihitung tidak cocok jumlah atau ukurannya dengan slice yang ada.
fn slice_bounds_in_raster(
    ring: &[[f64; 2]],
    ortho_bounds: [[f64; 2]; 2],
    [width, height]: [u32; 2],
    slice_sizes: &[Option<(u32, u32)>],
) -> Option<Vec<[f64; 4]>> {
    let bbox = polygon_to_pixel_bbox(ring, ortho_bounds, width, height, CLIP_PADDING_PX).ok()?;
    let windows = calculate_slices(&bbox, SLICE_CHUNK_PX, SLICE_OVERLAP_PX);
    let sizes_match = windows.len() == slice_sizes.len()
        && windows
            .iter()
            .zip(slice_sizes)
            .all(|(window, size)| *size == Some((window.width, window.height)));
    sizes_match.then(|| {
        windows
            .iter()
            .map(|window| {
                pixel_bbox_to_wgs84_bounds(&window_bbox(window), ortho_bounds, width, height)
            })
            .collect()
    })
}

/// Pure: batas WGS84 setiap slice plot, dihitung ulang dari jendela potong
/// Modul 3 pada raster pertama yang cocok dengan ukuran slice sebenarnya
/// (`slice_sizes`, urutan sama dengan berkas slice). Tanpa raster yang cocok,
/// semua `None`.
pub fn slice_bounds(
    ring: &[[f64; 2]],
    ortho_bounds: [[f64; 2]; 2],
    raster_sizes: &[[u32; 2]],
    slice_sizes: &[Option<(u32, u32)>],
) -> Vec<Option<[f64; 4]>> {
    raster_sizes
        .iter()
        .find_map(|size| slice_bounds_in_raster(ring, ortho_bounds, *size, slice_sizes))
        .map_or_else(
            || vec![None; slice_sizes.len()],
            |bounds| bounds.into_iter().map(Some).collect(),
        )
}

/// Pure: titik berat `(lon, lat)` cincin luar plot (rumus shoelace, dihitung
/// relatif ke titik pertama agar presisi terjaga); rata-rata titik sudut bila
/// luasnya nol, `None` bila cincin kosong.
pub fn ring_centroid(ring: &[[f64; 2]]) -> Option<(f64, f64)> {
    let [origin_lon, origin_lat] = *ring.first()?;
    let local: Vec<(f64, f64)> = ring
        .iter()
        .map(|[lon, lat]| (lon - origin_lon, lat - origin_lat))
        .collect();
    let (twice_area, sum_x, sum_y) = local.iter().zip(local.iter().cycle().skip(1)).fold(
        (0.0, 0.0, 0.0),
        |(area, x, y), (&(x0, y0), &(x1, y1))| {
            let cross = x0 * y1 - x1 * y0;
            (area + cross, x + (x0 + x1) * cross, y + (y0 + y1) * cross)
        },
    );
    let count = local.len() as f64;
    let (x, y) = match twice_area.abs() > f64::EPSILON {
        true => (sum_x / (3.0 * twice_area), sum_y / (3.0 * twice_area)),
        false => local.iter().fold((0.0, 0.0), |(x, y), (dx, dy)| {
            (x + dx / count, y + dy / count)
        }),
    };
    Some((origin_lon + x, origin_lat + y))
}

/// Pure: metadata citra satu slice untuk plugin (`StartJobRequestDto.metadata`).
/// `gps` adalah pusat batas WGS84 slice, atau titik berat plot bila batas itu
/// tidak diketahui; `resolution` adalah `[width, height]` berkas slice bila
/// terbaca. Kunci yang tidak diketahui ditinggalkan.
pub fn slice_metadata(
    bounds: Option<[f64; 4]>,
    ring: &[[f64; 2]],
    size: Option<(u32, u32)>,
) -> Value {
    let gps = bounds
        .map(aap_geo::bounds_center)
        .or_else(|| ring_centroid(ring))
        .map(|(lon, lat)| ("gps".to_string(), json!({ "lat": lat, "lon": lon })));
    let resolution = size.map(|(width, height)| ("resolution".to_string(), json!([width, height])));
    Value::Object([gps, resolution].into_iter().flatten().collect())
}

/// Pure: status job → hasil akhir, atau `None` bila job masih berjalan.
fn job_verdict(
    job_id: &str,
    tracker: &ActiveJobTracker,
) -> Option<Result<StandardJobResultDto, CommandError>> {
    match tracker.jobs.get(job_id) {
        None => Some(Err(CommandError {
            code: "JOB_NOT_FOUND".to_string(),
            message: format!("ID pekerjaan '{}' tidak terdaftar", job_id),
        })),
        Some(record) => match &record.status {
            JobStatusDto::Completed { .. } => {
                Some(record.result.clone().ok_or_else(|| CommandError {
                    code: "RESULT_MISSING".to_string(),
                    message: format!("Hasil pekerjaan '{}' tidak ditemukan", job_id),
                }))
            }
            JobStatusDto::Failed { error } => Some(Err(CommandError {
                code: "JOB_FAILED".to_string(),
                message: error.clone(),
            })),
            JobStatusDto::Aborted => Some(Err(CommandError {
                code: "JOB_ABORTED".to_string(),
                message: "Pekerjaan plugin dibatalkan oleh pengguna".to_string(),
            })),
            JobStatusDto::Running { .. } | JobStatusDto::Queued => None,
        },
    }
}

/// Pure: event progres untuk satu slice.
fn slice_progress(
    plot_idx: usize,
    total_plots: usize,
    plot_name: &str,
    slice_idx: usize,
    total_slices: usize,
) -> PlotAnalysisProgressEvent {
    let overall_percent =
        ((plot_idx as f64 + (slice_idx as f64 / total_slices as f64)) / total_plots as f64) * 100.0;
    PlotAnalysisProgressEvent {
        stage: "running_plugin".to_string(),
        plot_index: plot_idx + 1,
        total_plots,
        plot_name: plot_name.to_string(),
        slice_index: slice_idx + 1,
        total_slices,
        percent: (overall_percent * 10.0).round() / 10.0,
        message: format!(
            "Menganalisis Plot '{}': Memproses slice {} dari {}",
            plot_name,
            slice_idx + 1,
            total_slices
        ),
    }
}

/// Status akhir satu plot.
#[derive(Debug, Clone, PartialEq)]
enum PlotStatus {
    /// Indikator tersimpan.
    Stored,
    /// Tidak ada slice yang menghasilkan metrik; tidak dihitung berhasil maupun gagal.
    Skipped,
    /// Gagal, beserta alasannya (sudah memuat nama plot).
    Failed(String),
}

/// Hasil analisis satu plot: jumlah slice yang selesai dan statusnya.
#[derive(Debug, Clone, PartialEq)]
struct PlotRun {
    slices_processed: usize,
    status: PlotStatus,
}

/// Akumulator hasil seluruh plot.
#[derive(Debug, Clone, Default, PartialEq)]
struct Tally {
    successful_plots: usize,
    failed_plots: Vec<String>,
    total_slices_processed: usize,
}

impl Tally {
    /// Pure: akumulator baru setelah satu plot selesai.
    fn record(self, run: PlotRun) -> Self {
        let total_slices_processed = self.total_slices_processed + run.slices_processed;
        match run.status {
            PlotStatus::Stored => Tally {
                successful_plots: self.successful_plots + 1,
                total_slices_processed,
                ..self
            },
            PlotStatus::Skipped => Tally {
                total_slices_processed,
                ..self
            },
            PlotStatus::Failed(reason) => Tally {
                failed_plots: appended(self.failed_plots, reason),
                total_slices_processed,
                ..self
            },
        }
    }

    fn into_outcome(self) -> PlotAnalysisOutcome {
        PlotAnalysisOutcome {
            successful_plots: self.successful_plots,
            failed_plots: self.failed_plots,
            total_slices_processed: self.total_slices_processed,
        }
    }
}

// ============================================================================
// 2. IMPERATIVE SHELL (Orchestration, Plugin Execution, DB Persistence)
// ============================================================================

type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

fn lock_poisoned() -> CommandError {
    CommandError {
        code: "STATE_ERROR".to_string(),
        message: "Database lock poisoned".to_string(),
    }
}

/// Menunggu penyelesaian satu pekerjaan plugin dengan polling read-lock pada ActiveJobTracker.
pub async fn wait_for_job_completion(
    job_id: &str,
    jobs: &tokio::sync::RwLock<ActiveJobTracker>,
    poll_interval: Duration,
    timeout: Duration,
) -> Result<StandardJobResultDto, CommandError> {
    let start_time = tokio::time::Instant::now();

    loop {
        let verdict = match start_time.elapsed() > timeout {
            true => Some(Err(CommandError {
                code: "TIMEOUT".to_string(),
                message: format!(
                    "Pekerjaan plugin '{}' melebihi batas waktu eksekusi",
                    job_id
                ),
            })),
            false => job_verdict(job_id, &*jobs.read().await),
        };
        match verdict {
            Some(outcome) => return outcome,
            None => tokio::time::sleep(poll_interval).await,
        }
    }
}

/// Konteks bersama satu run analisis (hanya dibaca).
struct ShellContext<'a> {
    app: &'a tauri::AppHandle,
    state: &'a tauri::State<'a, crate::AppState>,
    map_store: &'a MapStore,
    payload: &'a AnalysePlotsOrthoPayload,
    staging: &'a Path,
    total_plots: usize,
    /// Batas georeferensi orthomosaic `[[south, west], [north, east]]`.
    ortho_bounds: [[f64; 2]; 2],
    /// Ukuran raster yang mungkin dipotong ([`raster_sizes`]).
    raster_sizes: &'a [[u32; 2]],
}

/// Satu berkas slice plot beserta metadata citranya untuk plugin.
struct PlotSlice {
    path: PathBuf,
    metadata: Value,
}

/// Menjalankan plugin untuk satu slice dan mengembalikan metriknya.
async fn run_slice(
    ctx: &ShellContext<'_>,
    plot: &PlotRecord,
    plot_idx: usize,
    slice_idx: usize,
    total_slices: usize,
    slice: &PlotSlice,
) -> Result<Value, String> {
    let _ = ctx.app.emit(
        "plot-analysis-progress",
        &slice_progress(
            plot_idx,
            ctx.total_plots,
            &plot.name,
            slice_idx,
            total_slices,
        ),
    );

    let request = StartJobRequestDto {
        plugin_id: ctx.payload.plugin_id.clone(),
        session_id: None,
        target_image_path: slice.path.to_string_lossy().to_string(),
        mime_type: "image/png".to_string(),
        aoi: None, // Citra sudah dipotong pas dengan batas plot
        parameters: ctx.payload.parameters.clone(),
        // Slice orthomosaic tidak punya baris citra Modul 1, jadi GPS dan
        // resolusinya diberikan di sini (plugin seperti Modul 7 mewajibkannya).
        metadata: Some(slice.metadata.clone()),
    };

    let handle = start_plugin_job(request, ctx.app.clone(), ctx.state.clone())
        .await
        .map_err(|e| format!("{}: Gagal memulai job plugin: {}", plot.name, e.message))?;

    let job_result = wait_for_job_completion(
        &handle.job_id,
        &ctx.state.jobs,
        Duration::from_millis(250),
        Duration::from_secs(120),
    )
    .await
    .map_err(|e| format!("{}: Plugin error: {}", plot.name, e.message))?;

    // Hapus berkas slice yang selesai untuk membersihkan disk seketika
    let _ = std::fs::remove_file(&slice.path);
    Ok(json!(job_result.metrics))
}

/// Metrik slice yang selesai dan alasan berhenti (bila ada slice yang gagal).
struct SliceRun {
    metrics: Vec<Value>,
    failure: Option<String>,
}

/// Eksekusi plugin per slice secara sekuensial (menjaga RAM O(1)); berhenti di slice gagal pertama.
fn run_slices<'a>(
    ctx: &'a ShellContext<'a>,
    plot: &'a PlotRecord,
    plot_idx: usize,
    total_slices: usize,
    remaining: &'a [PlotSlice],
    done: Vec<Value>,
) -> BoxFuture<'a, SliceRun> {
    Box::pin(async move {
        match remaining.split_first() {
            None => SliceRun {
                metrics: done,
                failure: None,
            },
            Some((slice, rest)) => {
                match run_slice(ctx, plot, plot_idx, done.len(), total_slices, slice).await {
                    Ok(metrics) => {
                        run_slices(
                            ctx,
                            plot,
                            plot_idx,
                            total_slices,
                            rest,
                            appended(done, metrics),
                        )
                        .await
                    }
                    Err(reason) => SliceRun {
                        metrics: done,
                        failure: Some(reason),
                    },
                }
            }
        }
    })
}

/// Slice plot beserta metadatanya: ukuran tiap berkas dibaca dari headernya,
/// lalu dipakai untuk mencari batas WGS84 slice. Impure (membaca berkas).
fn plot_slices(ctx: &ShellContext<'_>, ring: &[[f64; 2]], paths: Vec<PathBuf>) -> Vec<PlotSlice> {
    let sizes: Vec<Option<(u32, u32)>> = paths
        .iter()
        .map(|path| image::image_dimensions(path).ok())
        .collect();
    let bounds = slice_bounds(ring, ctx.ortho_bounds, ctx.raster_sizes, &sizes);
    paths
        .into_iter()
        .zip(sizes)
        .zip(bounds)
        .map(|((path, size), bounds)| PlotSlice {
            metadata: slice_metadata(bounds, ring, size),
            path,
        })
        .collect()
}

/// Potong orthomosaic mengikuti batas plot.
fn clip_plot(ctx: &ShellContext<'_>, plot: &PlotRecord) -> Result<Vec<PlotSlice>, String> {
    let polygon =
        polygon_from_geometry(&plot.geometry).map_err(|e| format!("{}: {}", plot.name, e))?;
    let exterior_coords = polygon
        .first()
        .ok_or_else(|| format!("{}: Poligon kosong", plot.name))?;
    clip_orthomosaic_for_plot(
        ctx.map_store,
        &ctx.payload.ortho_id,
        exterior_coords,
        ctx.staging,
        &plot.id,
    )
    .map(|paths| plot_slices(ctx, exterior_coords, paths))
    .map_err(|e| format!("{}: {}", plot.name, e))
}

/// Simpan metrik gabungan satu plot ke tabel `plot_indicator`.
fn store_plot_metrics(
    ctx: &ShellContext<'_>,
    plot: &PlotRecord,
    slice_metrics: &[Value],
) -> Result<PlotStatus, CommandError> {
    let indicator_inputs = normalise_indicators(&aggregate_slice_metrics(slice_metrics));
    let conn = ctx.state.db.lock().map_err(|_| lock_poisoned())?;
    Ok(
        match save_indicators(
            &conn,
            &plot.id,
            &ctx.payload.plugin_id,
            None,
            &indicator_inputs,
        ) {
            Ok(_) => PlotStatus::Stored,
            Err(e) => {
                PlotStatus::Failed(format!("{}: Gagal menyimpan indikator: {}", plot.name, e))
            }
        },
    )
}

/// Analisis satu plot: clip → slice → plugin → agregasi → simpan.
async fn analyse_plot(
    ctx: &ShellContext<'_>,
    plot_idx: usize,
    plot: &PlotRecord,
) -> Result<PlotRun, CommandError> {
    match clip_plot(ctx, plot) {
        Err(reason) => Ok(PlotRun {
            slices_processed: 0,
            status: PlotStatus::Failed(reason),
        }),
        Ok(slices) => {
            let run = run_slices(ctx, plot, plot_idx, slices.len(), &slices, Vec::new()).await;
            let status = match (run.failure, run.metrics.is_empty()) {
                (Some(reason), _) => PlotStatus::Failed(reason),
                (None, true) => PlotStatus::Skipped,
                (None, false) => store_plot_metrics(ctx, plot, &run.metrics)?,
            };
            Ok(PlotRun {
                slices_processed: run.metrics.len(),
                status,
            })
        }
    }
}

/// Analisis plot secara berurutan; akumulator dibawa *by value* ke langkah berikutnya.
fn analyse_remaining<'a>(
    ctx: &'a ShellContext<'a>,
    remaining: &'a [PlotRecord],
    plot_idx: usize,
    tally: Tally,
) -> BoxFuture<'a, Result<Tally, CommandError>> {
    Box::pin(async move {
        match remaining.split_first() {
            None => Ok(tally),
            Some((plot, rest)) => {
                let run = analyse_plot(ctx, plot_idx, plot).await?;
                analyse_remaining(ctx, rest, plot_idx + 1, tally.record(run)).await
            }
        }
    })
}

/// Muat plot yang diminta; ID yang tidak ditemukan dilewati.
fn load_plots(
    state: &tauri::State<'_, crate::AppState>,
    plot_ids: &[String],
) -> Result<Vec<PlotRecord>, CommandError> {
    let conn = state.db.lock().map_err(|_| lock_poisoned())?;
    plot_ids
        .iter()
        .map(|plot_id| get_plot(&conn, plot_id))
        .collect::<Result<Vec<_>, _>>()
        .map(|found| found.into_iter().flatten().collect())
        .map_err(|e| CommandError {
            code: "PLOT_ERROR".to_string(),
            message: e.to_string(),
        })
}

/// Orkestrator analisis plot langsung dari citra orthomosaic.
pub async fn analyse_plots_from_ortho_impl(
    app: &tauri::AppHandle,
    state: &tauri::State<'_, crate::AppState>,
    map_store: &MapStore,
    payload: AnalysePlotsOrthoPayload,
) -> Result<PlotAnalysisOutcome, CommandError> {
    // 1. Verifikasi keberadaan citra orthomosaic di Modul 03
    let ortho_meta = get_ortho_image(map_store, &payload.ortho_id).map_err(|e| CommandError {
        code: "ORTHO_NOT_FOUND".to_string(),
        message: format!(
            "Citra orthomosaic '{}' tidak ditemukan: {}",
            payload.ortho_id, e
        ),
    })?;

    let ortho_bounds = ortho_meta.bounds.ok_or_else(|| CommandError {
        code: "MISSING_BOUNDS".to_string(),
        message: format!(
            "Citra orthomosaic '{}' tidak memiliki georeferensi bounds",
            payload.ortho_id
        ),
    })?;

    // 2. Muat data plot dari SQLite
    let plots = Some(load_plots(state, &payload.plot_ids)?)
        .filter(|plots| !plots.is_empty())
        .ok_or_else(|| CommandError {
            code: "NO_PLOTS".to_string(),
            message: "Tidak ada plot yang valid untuk dianalisis".to_string(),
        })?;

    // 3. Buat folder staging sementara RAII untuk menampung potongan slice
    let staging_temp = tempfile::Builder::new()
        .prefix("ortho_plots_")
        .tempdir()
        .map_err(|e| CommandError {
            code: "IO_ERROR".to_string(),
            message: format!("Gagal membuat direktori staging plot: {}", e),
        })?;

    let ctx = ShellContext {
        app,
        state,
        map_store,
        payload: &payload,
        staging: staging_temp.path(),
        total_plots: plots.len(),
        ortho_bounds,
        raster_sizes: &raster_sizes(&ortho_meta),
    };

    // 4. Analisis setiap plot secara berurutan
    let tally = analyse_remaining(&ctx, &plots, 0, Tally::default()).await?;

    // Emit event selesai
    let _ = app.emit(
        "plot-analysis-progress",
        &PlotAnalysisProgressEvent {
            stage: "completed".to_string(),
            plot_index: plots.len(),
            total_plots: plots.len(),
            plot_name: "".to_string(),
            slice_index: 0,
            total_slices: 0,
            percent: 100.0,
            message: "Analisis plot orthomosaic selesai".to_string(),
        },
    );

    Ok(tally.into_outcome())
}

// ============================================================================
// 3. UNIT TESTS
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_aggregate_slice_metrics_empty() {
        let res = aggregate_slice_metrics(&[]);
        assert_eq!(res, json!({}));
    }

    #[test]
    fn test_aggregate_slice_metrics_single_slice() {
        let slice = json!({
            "coverage_percentage": 42.5,
            "sampled_pixels": 1000,
            "vegetation_pixels": 425
        });
        let res = aggregate_slice_metrics(std::slice::from_ref(&slice));
        assert_eq!(res, slice);
    }

    #[test]
    fn multi_slice_plot_drops_slice_colour_and_class() {
        let s1 = json!({
            "coverage_percentage": 10.0,
            "sampled_pixels": 1000,
            "vegetation_pixels": 100,
            "classification": "low",
            "fill_color": "#ef4444",
            "method_used": "ExG"
        });
        let s2 = json!({
            "coverage_percentage": 90.0,
            "sampled_pixels": 1000,
            "vegetation_pixels": 900,
            "classification": "high",
            "fill_color": "#10b981",
            "method_used": "ExG"
        });
        let res = aggregate_slice_metrics(&[s1.clone(), s2]);
        assert_eq!(res["coverage_percentage"], 50.0);
        assert!(res.get("classification").is_none());
        assert!(res.get("fill_color").is_none());
        // Other text metrics are still merged.
        assert_eq!(res["method_used"], "ExG");
        // A single slice is the whole plot: its colour and class stay.
        let single = aggregate_slice_metrics(&[s1]);
        assert_eq!(single["classification"], "low");
        assert_eq!(single["fill_color"], "#ef4444");
    }

    #[test]
    fn test_aggregate_slice_metrics_weighted_average() {
        // Slice 1: 1000 piksel sampel, 400 piksel vegetasi (40%)
        let s1 = json!({
            "coverage_percentage": 40.0,
            "sampled_pixels": 1000,
            "vegetation_pixels": 400
        });
        // Slice 2: 3000 piksel sampel, 1800 piksel vegetasi (60%)
        let s2 = json!({
            "coverage_percentage": 60.0,
            "sampled_pixels": 3000,
            "vegetation_pixels": 1800
        });

        let res = aggregate_slice_metrics(&[s1, s2]);

        // Total piksel sampel: 4000
        // Total piksel vegetasi: 2200
        // Expected weighted coverage: (2200 / 4000) * 100.0 = 55.0%
        assert_eq!(res["sampled_pixels"], 4000);
        assert_eq!(res["vegetation_pixels"], 2200);
        assert_eq!(res["coverage_percentage"], 55.0);
    }

    #[test]
    fn test_aggregate_slice_metrics_tree_counts() {
        let s1 = json!({ "tree_count": 12, "model_name": "deepforest", "classification": "dense" });
        let s2 = json!({ "tree_count": 8, "model_name": "deepforest", "classification": "dense" });

        let res = aggregate_slice_metrics(&[s1, s2]);
        assert_eq!(res["tree_count"], 20);
        assert_eq!(res["model_name"], "deepforest");
        // A per-slice class is not the plot's class (`SLICE_ONLY_KEYS`).
        assert!(res.get("classification").is_none());
    }

    // ---- Metadata slice orthomosaic ----------------------------------------

    /// Orthomosaic 0.01° × 0.01° di Balikpapan, `[[south, west], [north, east]]`.
    const ORTHO: [[f64; 2]; 2] = [[-1.25, 116.85], [-1.24, 116.86]];

    /// Plot persegi 0.002° di tengah orthomosaic (cincin tertutup, lon/lat).
    fn centre_plot() -> Vec<[f64; 2]> {
        vec![
            [116.854, -1.246],
            [116.856, -1.246],
            [116.856, -1.244],
            [116.854, -1.244],
            [116.854, -1.246],
        ]
    }

    /// Ukuran slice yang dihasilkan pemotong Modul 3 untuk `ring` pada raster `size`.
    fn clipper_sizes(ring: &[[f64; 2]], [width, height]: [u32; 2]) -> Vec<Option<(u32, u32)>> {
        let bbox = polygon_to_pixel_bbox(ring, ORTHO, width, height, CLIP_PADDING_PX).unwrap();
        calculate_slices(&bbox, SLICE_CHUNK_PX, SLICE_OVERLAP_PX)
            .iter()
            .map(|window| Some((window.width, window.height)))
            .collect()
    }

    fn close(a: f64, b: f64, tolerance: f64) -> bool {
        (a - b).abs() <= tolerance
    }

    #[test]
    fn ring_centroid_of_a_square_is_its_centre() {
        let (lon, lat) = ring_centroid(&centre_plot()).unwrap();
        assert!(close(lon, 116.855, 1e-9), "lon {lon}");
        assert!(close(lat, -1.245, 1e-9), "lat {lat}");
    }

    #[test]
    fn ring_centroid_weights_by_area_not_by_vertex() {
        // Persegi panjang dengan satu titik tambahan di sisi bawah: rata-rata
        // titik sudut bergeser ke titik itu, titik berat luasnya tidak.
        let ring = [
            [0.0, 0.0],
            [3.0, 0.0],
            [4.0, 0.0],
            [4.0, 2.0],
            [0.0, 2.0],
            [0.0, 0.0],
        ];
        let (lon, lat) = ring_centroid(&ring).unwrap();
        assert!(
            close(lon, 2.0, 1e-12) && close(lat, 1.0, 1e-12),
            "{lon}, {lat}"
        );
    }

    #[test]
    fn ring_centroid_of_a_flat_or_empty_ring() {
        let flat = [[116.0, -1.0], [116.002, -1.0], [116.0, -1.0]];
        let (lon, lat) = ring_centroid(&flat).unwrap();
        assert!(close(lon, 116.0 + 0.002 / 3.0, 1e-12) && close(lat, -1.0, 1e-12));
        assert_eq!(ring_centroid(&[]), None);
    }

    #[test]
    fn single_slice_bounds_surround_the_plot() {
        let raster = [1000, 1000];
        let sizes = clipper_sizes(&centre_plot(), raster);
        assert_eq!(sizes.len(), 1);

        let bounds = slice_bounds(&centre_plot(), ORTHO, &[raster], &sizes);
        let [min_lon, min_lat, max_lon, max_lat] = bounds[0].unwrap();
        // Plot berada di dalam slice, dengan bantalan ±10 px (0.0001°) di tiap sisi.
        assert!(min_lon <= 116.854 && max_lon >= 116.856);
        assert!(min_lat <= -1.246 && max_lat >= -1.244);
        assert!(close(min_lon, 116.854, 0.00011) && close(max_lat, -1.244, 0.00011));
    }

    #[test]
    fn many_slices_get_their_own_bounds_inside_the_ortho() {
        // Plot 0.006° pada raster 10 000 px: 6 000 px, jadi dipotong jadi beberapa slice.
        let ring = [
            [116.852, -1.248],
            [116.858, -1.248],
            [116.858, -1.242],
            [116.852, -1.242],
            [116.852, -1.248],
        ];
        let raster = [10_000, 10_000];
        let sizes = clipper_sizes(&ring, raster);
        assert!(sizes.len() > 1);

        let bounds: Vec<[f64; 4]> = slice_bounds(&ring, ORTHO, &[raster], &sizes)
            .into_iter()
            .map(Option::unwrap)
            .collect();
        assert_eq!(bounds.len(), sizes.len());
        assert!(bounds.iter().all(|[w, s, e, n]| {
            *w >= 116.85 && *e <= 116.86 && *s >= -1.25 && *n <= -1.24 && w < e && s < n
        }));
        // Slice pertama di pojok barat laut, terakhir di pojok tenggara.
        let first = bounds[0];
        let last = bounds[bounds.len() - 1];
        assert!(first[0] < last[0] && first[3] > last[3]);
    }

    #[test]
    fn slice_bounds_use_the_raster_whose_slices_match() {
        // original.tif tidak cocok dengan berkas slice; display.png cocok.
        let display = [500, 500];
        let sizes = clipper_sizes(&centre_plot(), display);
        let bounds = slice_bounds(&centre_plot(), ORTHO, &[[1000, 1000], display], &sizes);
        assert!(bounds[0].is_some());
    }

    #[test]
    fn slice_bounds_are_unknown_when_no_raster_matches() {
        let plot = centre_plot();
        let unreadable = slice_bounds(&plot, ORTHO, &[[1000, 1000]], &[None]);
        let wrong_size = slice_bounds(&plot, ORTHO, &[[1000, 1000]], &[Some((7, 7))]);
        let wrong_count =
            slice_bounds(&plot, ORTHO, &[[1000, 1000]], &[Some((1, 1)), Some((1, 1))]);
        let no_raster = slice_bounds(&plot, ORTHO, &[], &[Some((7, 7))]);
        assert_eq!(unreadable, vec![None]);
        assert_eq!(wrong_size, vec![None]);
        assert_eq!(wrong_count, vec![None, None]);
        assert_eq!(no_raster, vec![None]);
    }

    #[test]
    fn slice_metadata_takes_gps_from_the_slice_bounds() {
        let metadata = slice_metadata(
            Some([116.85, -1.25, 116.86, -1.24]),
            &centre_plot(),
            Some((640, 480)),
        );
        assert!(close(
            metadata["gps"]["lon"].as_f64().unwrap(),
            116.855,
            1e-12
        ));
        assert!(close(
            metadata["gps"]["lat"].as_f64().unwrap(),
            -1.245,
            1e-12
        ));
        assert_eq!(metadata["resolution"], json!([640, 480]));
    }

    #[test]
    fn slice_metadata_falls_back_to_the_plot_centroid() {
        let plot = [
            [116.850, -1.250],
            [116.852, -1.250],
            [116.852, -1.248],
            [116.850, -1.248],
            [116.850, -1.250],
        ];
        let metadata = slice_metadata(None, &plot, Some((220, 220)));
        assert!(close(
            metadata["gps"]["lon"].as_f64().unwrap(),
            116.851,
            1e-9
        ));
        assert!(close(
            metadata["gps"]["lat"].as_f64().unwrap(),
            -1.249,
            1e-9
        ));
        assert_eq!(metadata["resolution"], json!([220, 220]));
    }

    #[test]
    fn slice_metadata_leaves_out_what_is_unknown() {
        let no_size = slice_metadata(None, &centre_plot(), None);
        assert!(no_size.get("gps").is_some());
        assert!(no_size.get("resolution").is_none());
        assert_eq!(slice_metadata(None, &[], None), json!({}));
    }

    #[test]
    fn raster_sizes_follow_the_clipper_source_order() {
        let meta: StoredImageMetadata = serde_json::from_value(json!({
            "filename": "ortho.tif",
            "category": "ortho",
            "extension": "tif",
            "file_path": "ortho.tif",
            "size_bytes": 1,
            "dimensions": [8000, 6000],
            "display_dimensions": [2000, 1500]
        }))
        .unwrap();
        assert_eq!(raster_sizes(&meta), vec![[8000, 6000], [2000, 1500]]);
        let without_display = StoredImageMetadata {
            display_dimensions: None,
            ..meta
        };
        assert_eq!(raster_sizes(&without_display), vec![[8000, 6000]]);
    }
}
