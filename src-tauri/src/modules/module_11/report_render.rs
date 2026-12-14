//! Module 11: pure HTML and SVG rendering for the printable report.
//!
//! # Purity
//!
//! Every function here is pure: it turns already-loaded data into a string
//! or a JSON value. No database, filesystem or clock access.

use serde_json::{json, Value};

use super::models::{
    ImageMetadataRow, IndicatorAggregate, PlotIndicatorRow, PluginUsage, ProjectDashboard,
};
use super::report_text::ReportText;
use super::transform::format_signed_delta;
use crate::modules::module_09::plots::PlotRecord;
use crate::modules::module_10::comparisons::ComparisonRecord;

/// Escapes text for HTML text nodes and attributes. Pure.
pub fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// One `<tr>` with every cell escaped. Pure.
pub fn render_table_row(cells: &[String]) -> String {
    let cells: String = cells
        .iter()
        .map(|cell| format!("<td>{}</td>", html_escape(cell)))
        .collect();
    format!("<tr>{cells}</tr>")
}

/// Horizontal SVG bars for indicator aggregates. Pure, no JS, no external CSS.
pub fn render_bar_chart(items: &[(String, f64)], text: &ReportText) -> String {
    if items.is_empty() {
        return format!(
            "<p class=\"muted\">{}</p>",
            html_escape(text.no_indicator_data)
        );
    }
    let max = items
        .iter()
        .map(|(_, value)| *value)
        .fold(0.0_f64, f64::max)
        .max(f64::EPSILON);
    let rows: String = items
        .iter()
        .map(|(label, value)| {
            let width = ((value / max) * 240.0).round().clamp(1.0, 240.0);
            let height = 18.0;
            format!(
                "<div class=\"bar-row\"><span class=\"bar-label\">{}</span>\
                 <svg width=\"250\" height=\"{height}\" role=\"img\" aria-label=\"{}: {}\">\
                 <rect x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\" fill=\"#0066cc\" rx=\"3\"/>\
                 </svg><span class=\"bar-value\">{:.2}</span></div>",
                html_escape(label),
                html_escape(label),
                value,
                value
            )
        })
        .collect();
    format!("<div class=\"bar-chart\">{rows}</div>")
}

type Ring = Vec<(f64, f64)>;

fn parse_coord(point: &Value) -> Option<(f64, f64)> {
    let coords = point.as_array()?;
    let lon = coords.first()?.as_f64()?;
    let lat = coords.get(1)?.as_f64()?;
    (lon.is_finite() && lat.is_finite()).then_some((lon, lat))
}

fn parse_ring(ring: &Value) -> Ring {
    ring.as_array()
        .into_iter()
        .flatten()
        .filter_map(parse_coord)
        .collect()
}

/// Extracts exterior polygon rings `(lon, lat)` from a GeoJSON geometry value. Pure.
fn extract_polygon_rings(geometry: &Value) -> Vec<Ring> {
    match geometry.get("type").and_then(Value::as_str) {
        Some("Polygon") => geometry
            .get("coordinates")
            .and_then(Value::as_array)
            .and_then(|rings| rings.first())
            .map(parse_ring)
            .filter(|ring| ring.len() >= 3)
            .into_iter()
            .collect(),
        Some("MultiPolygon") => geometry
            .get("coordinates")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|poly| poly.as_array()?.first().map(parse_ring))
            .filter(|ring| ring.len() >= 3)
            .collect(),
        _ => Vec::new(),
    }
}

fn render_ring_polygon(
    ring: &Ring,
    color: &str,
    project: &impl Fn((f64, f64)) -> (f64, f64),
) -> String {
    let points: String = ring
        .iter()
        .map(|&coord| project(coord))
        .map(|(x, y)| format!("{x:.1},{y:.1}"))
        .collect::<Vec<_>>()
        .join(" ");
    format!(
        "<polygon points=\"{points}\" fill=\"{color}\" fill-opacity=\"0.22\" \
         stroke=\"{color}\" stroke-width=\"2\"/>"
    )
}

fn ring_centroid(ring: &Ring, project: &impl Fn((f64, f64)) -> (f64, f64)) -> (f64, f64) {
    let count = ring.len() as f64;
    let (sx, sy) = ring
        .iter()
        .map(|&coord| project(coord))
        .fold((0.0, 0.0), |(ax, ay), (x, y)| (ax + x, ay + y));
    (sx / count, sy / count)
}

/// Renders an inline SVG overview map of all plot boundaries. Pure, no JS or tiles.
pub fn render_plots_map_svg(plots: &[PlotRecord], text: &ReportText) -> String {
    let entries: Vec<(&PlotRecord, Vec<Ring>)> = plots
        .iter()
        .map(|plot| (plot, extract_polygon_rings(&plot.geometry)))
        .filter(|(_, rings)| !rings.is_empty())
        .collect();

    if entries.is_empty() {
        return format!(
            "<p class=\"muted\">{}</p>",
            html_escape(text.no_plot_boundaries)
        );
    }

    let (min_lon, max_lon, min_lat, max_lat) = entries
        .iter()
        .flat_map(|(_, rings)| rings.iter().flat_map(|ring| ring.iter().copied()))
        .fold(
            (
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
            ),
            |(min_x, max_x, min_y, max_y), (x, y)| {
                (min_x.min(x), max_x.max(x), min_y.min(y), max_y.max(y))
            },
        );

    let width = 640.0_f64;
    let height = 240.0_f64;
    let pad = 24.0_f64;
    let span_x = (max_lon - min_lon).max(1e-9);
    let span_y = (max_lat - min_lat).max(1e-9);
    let scale = ((width - 2.0 * pad) / span_x).min((height - 2.0 * pad) / span_y);
    let offset_x = (width - span_x * scale) * 0.5;
    let offset_y = (height - span_y * scale) * 0.5;

    let project = |(lon, lat): (f64, f64)| -> (f64, f64) {
        let x = offset_x + (lon - min_lon) * scale;
        let y = height - (offset_y + (lat - min_lat) * scale);
        (x, y)
    };

    const PALETTE: [&str; 6] = [
        "#2563eb", "#16a34a", "#d97706", "#9333ea", "#0891b2", "#dc2626",
    ];

    let shapes: String = entries
        .iter()
        .enumerate()
        .map(|(index, (plot, rings))| {
            let color = PALETTE[index % PALETTE.len()];
            let polygons: String = rings
                .iter()
                .map(|ring| render_ring_polygon(ring, color, &project))
                .collect();
            let (cx, cy) = rings
                .first()
                .map(|ring| ring_centroid(ring, &project))
                .unwrap_or((width * 0.5, height * 0.5));

            format!(
                "{polygons}<text x=\"{cx:.1}\" y=\"{cy:.1}\" text-anchor=\"middle\" \
                 font-size=\"11\" font-weight=\"600\" fill=\"#0f172a\">{}</text>",
                html_escape(&plot.name)
            )
        })
        .collect();

    format!(
        "<svg width=\"100%\" viewBox=\"0 0 {width} {height}\" role=\"img\" \
         aria-label=\"{map_label}\" style=\"max-width:640px;border:1px solid #e6e6e8;\
         border-radius:10px;background:#f8fafc;\">{shapes}</svg>",
        map_label = html_escape(text.plot_map_label),
    )
}

/// One indicator aggregate table row. Pure.
pub fn render_aggregate_row(aggregate: &IndicatorAggregate) -> String {
    render_table_row(&[
        aggregate.indicator.clone(),
        aggregate.unit.clone().unwrap_or_default(),
        aggregate.plots.to_string(),
        format!("{:.2}", aggregate.min),
        format!("{:.2}", aggregate.mean),
        format!("{:.2}", aggregate.max),
    ])
}

/// One plugin usage table row. Pure.
pub fn render_plugin_usage_row(plugin: &PluginUsage) -> String {
    render_table_row(&[
        plugin.plugin_id.clone(),
        plugin.images.to_string(),
        plugin.plots.to_string(),
        plugin
            .last_run_at
            .clone()
            .unwrap_or_else(|| "-".to_string()),
    ])
}

/// One plot indicator table row. Pure.
pub fn render_plot_indicator_row(row: &PlotIndicatorRow) -> String {
    render_table_row(&[
        row.plot.clone(),
        row.plugin.clone(),
        row.indicator.clone(),
        row.display(),
        row.created_at.clone(),
    ])
}

/// One temporal comparison table row. Pure.
pub fn render_comparison_row(comparison: &ComparisonRecord, text: &ReportText) -> String {
    render_table_row(&[
        format!("{} → {}", comparison.before_date, comparison.after_date),
        format!("{} {}", comparison.interval_days, text.days),
        format!(
            "{:.2} → {:.2}",
            comparison.before_value, comparison.after_value
        ),
        format_signed_delta(comparison.delta),
        text.level(&comparison.magnitude_level).to_string(),
        comparison.metric.clone(),
    ])
}

/// One plugin result explorer row: `(image, plugin, metric, value)`. Pure.
pub fn render_explorer_row(row: &(String, String, String, String)) -> String {
    let (image, plugin, metric, value) = row;
    render_table_row(&[image.clone(), plugin.clone(), metric.clone(), value.clone()])
}

fn format_gps(lat: Option<f64>, lon: Option<f64>) -> String {
    match (lat, lon) {
        (Some(lat), Some(lon)) => format!("{lat:.6}, {lon:.6}"),
        _ => "-".to_string(),
    }
}

fn format_altitude(gps_alt: Option<f64>, rel_alt: Option<f64>) -> String {
    match (gps_alt, rel_alt) {
        (Some(gps), Some(rel)) => format!("{gps:.1} / {rel:.1}"),
        (Some(gps), None) => format!("{gps:.1}"),
        (None, Some(rel)) => format!("{rel:.1} rel"),
        (None, None) => "-".to_string(),
    }
}

fn format_sharpness(score: Option<f64>, is_blurry: Option<bool>, text: &ReportText) -> String {
    let label = match is_blurry {
        Some(true) => Some(text.quality_blurry),
        Some(false) => Some(text.quality_sharp),
        None => None,
    };
    match (score, label) {
        (Some(score), Some(tag)) => format!("{score:.1} ({tag})"),
        (Some(score), None) => format!("{score:.1}"),
        (None, Some(tag)) => tag.to_string(),
        (None, None) => "-".to_string(),
    }
}

/// One per-image metadata and Module 1 quality-check table row. Pure.
pub fn render_image_metadata_row(row: &ImageMetadataRow, text: &ReportText) -> String {
    let gsd = row
        .gsd_m
        .map(|value| format!("{value:.4}"))
        .unwrap_or_else(|| "-".to_string());
    let exposure = row
        .exposure_status
        .clone()
        .unwrap_or_else(|| "-".to_string());
    render_table_row(&[
        row.session_name.clone(),
        row.filename.clone(),
        format_gps(row.latitude, row.longitude),
        format_altitude(row.gps_altitude_m, row.relative_altitude_m),
        gsd,
        format_sharpness(row.blur_score, row.is_blurry, text),
        exposure,
    ])
}

fn render_image_metadata_section(images: &[ImageMetadataRow], text: &ReportText) -> String {
    if images.is_empty() {
        return format!(
            "<p class=\"muted\">{}</p>",
            html_escape(text.no_images_data)
        );
    }
    let rows = render_rows(images, |row| render_image_metadata_row(row, text));
    format!(
        "<table><thead><tr>\
         <th>{c_session}</th><th>{c_image}</th><th>{c_gps}</th>\
         <th>{c_altitude}</th><th>{c_gsd}</th><th>{c_sharpness}</th><th>{c_exposure}</th>\
         </tr></thead><tbody>{rows}</tbody></table>",
        c_session = html_escape(text.col_session),
        c_image = html_escape(text.col_image),
        c_gps = html_escape(text.col_gps),
        c_altitude = html_escape(text.col_altitude),
        c_gsd = html_escape(text.col_gsd),
        c_sharpness = html_escape(text.col_sharpness),
        c_exposure = html_escape(text.col_exposure),
    )
}

/// Escaped one-line summary of the latest comparison for the header card.
/// Pure.
pub fn latest_comparison_summary(
    comparison: Option<&ComparisonRecord>,
    text: &ReportText,
) -> String {
    comparison
        .map(|comparison| {
            format!(
                "{} → {} ({} pp, {})",
                html_escape(&comparison.before_date),
                html_escape(&comparison.after_date),
                format_signed_delta(comparison.delta),
                html_escape(text.level(&comparison.magnitude_level))
            )
        })
        .unwrap_or_else(|| html_escape(text.no_comparison))
}

/// Renders every item with `render` and joins the results. Pure.
fn render_rows<T>(items: &[T], render: impl Fn(&T) -> String) -> String {
    items.iter().map(render).collect()
}

/// When the report was made and in which language. Groups the last
/// arguments of [`render_report_html`].
#[derive(Debug, Clone, Copy)]
pub struct ReportMeta<'a> {
    pub generated_at: &'a str,
    pub text: &'a ReportText,
}

/// Table slices rendered inside [`render_report_html`].
#[derive(Debug, Clone, Copy)]
pub struct ReportTables<'a> {
    pub plots: &'a [PlotRecord],
    pub comparisons: &'a [ComparisonRecord],
    pub plot_indicators: &'a [PlotIndicatorRow],
    pub result_rows: &'a [(String, String, String, String)],
    pub images: &'a [ImageMetadataRow],
}

/// Renders the complete report document. Pure.
pub fn render_report_html(
    project_name: &str,
    dashboard: &ProjectDashboard,
    tables: ReportTables<'_>,
    meta: ReportMeta<'_>,
) -> String {
    let ReportMeta { generated_at, text } = meta;
    let ReportTables {
        plots,
        comparisons,
        plot_indicators,
        result_rows,
        images,
    } = tables;
    let aggregates: Vec<(String, f64)> = dashboard
        .indicator_aggregates
        .iter()
        .map(|aggregate| (aggregate.indicator.clone(), aggregate.mean))
        .collect();

    format!(
        "<!doctype html>\n<html lang=\"{html_lang}\"><head><meta charset=\"utf-8\">\
         <title>{t_title}: {title}</title>\
         <style>\
         body{{font-family:system-ui,-apple-system,'Segoe UI',sans-serif;color:#1d1d1f;margin:32px;}}\
         h1{{font-size:26px;margin:0 0 4px;}} h2{{font-size:17px;margin:28px 0 8px;}}\
         .muted{{color:#707070;font-size:12px;}} table{{border-collapse:collapse;width:100%;font-size:12px;}}\
         th,td{{border-bottom:1px solid #e6e6e8;padding:6px 8px;text-align:left;}}\
         th{{color:#707070;font-weight:600;text-transform:uppercase;letter-spacing:.04em;}}\
         .cards{{display:flex;gap:12px;flex-wrap:wrap;margin:16px 0;}}\
         .card{{border:1px solid #d6d6d6;border-radius:12px;padding:12px 16px;min-width:140px;}}\
         .card b{{display:block;font-size:22px;margin-top:4px;}}\
         .bar-row{{display:flex;align-items:center;gap:8px;margin:4px 0;font-size:12px;}}\
         .bar-label{{width:200px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;}}\
         .bar-value{{color:#707070;}}\
         footer{{margin-top:32px;border-top:1px solid #e6e6e8;padding-top:8px;}}\
         @media print{{body{{margin:12mm;}}}}\
         </style></head><body>\
         <h1>{t_title}: {title}</h1>\
         <p class=\"muted\">{t_project} {project_id} · {t_generated} {generated_at} · {t_summary}</p>\
         <div class=\"cards\">\
         <div class=\"card\">{t_sessions}<b>{sessions}</b></div>\
         <div class=\"card\">{t_images}<b>{images}</b><span class=\"muted\">{geotagged} {t_geotagged}</span></div>\
         <div class=\"card\">{t_plots}<b>{plots}</b><span class=\"muted\">{area:.2} ha</span></div>\
         <div class=\"card\">{t_results}<b>{plugin_results}</b><span class=\"muted\">{image_plugin_results} {t_images_short} · {plot_plugin_runs} {t_plots_short}</span></div>\
         <div class=\"card\">{t_latest}<b>{latest}</b></div>\
         </div>\
         <h2>{s_map}</h2>{plot_map}\
         <h2>{s_aggregates}</h2>{chart}\
         <table><thead><tr><th>{c_indicator}</th><th>{c_unit}</th><th>{c_plot}</th><th>{c_min}</th><th>{c_mean}</th><th>{c_max}</th></tr></thead>\
         <tbody>{aggregate_rows}</tbody></table>\
         <h2>{s_plot_indicators}</h2>\
         <table><thead><tr><th>{c_plot}</th><th>{c_plugin}</th><th>{c_indicator}</th><th>{c_value}</th><th>{c_recorded}</th></tr></thead>\
         <tbody>{indicator_rows}</tbody></table>\
         <h2>{s_usage}</h2>\
         <table><thead><tr><th>{c_plugin}</th><th>{c_images}</th><th>{c_plot}</th><th>{c_last_run}</th></tr></thead>\
         <tbody>{plugin_rows}</tbody></table>\
         <h2>{s_comparisons}</h2>\
         <table><thead><tr><th>{c_period}</th><th>{c_interval}</th><th>{c_coverage}</th><th>{c_delta}</th><th>{c_level}</th><th>{c_metric}</th></tr></thead>\
         <tbody>{comparison_rows}</tbody></table>\
         <h2>{s_results}</h2>\
         <table><thead><tr><th>{c_target}</th><th>{c_plugin}</th><th>{c_metric}</th><th>{c_value}</th></tr></thead>\
         <tbody>{explorer_rows}</tbody></table>\
         <h2>{s_image_metadata}</h2>{image_metadata_section}\
         <footer><p class=\"muted\">{footer}</p></footer>\
         </body></html>\n",
        html_lang = text.html_lang,
        t_title = html_escape(text.title_prefix),
        t_project = html_escape(text.project),
        t_generated = html_escape(text.generated),
        t_summary = html_escape(text.stored_summary),
        t_sessions = html_escape(text.card_sessions),
        t_images = html_escape(text.card_images),
        t_geotagged = html_escape(text.card_geotagged),
        t_plots = html_escape(text.card_plots),
        t_results = html_escape(text.card_plugin_results),
        t_images_short = html_escape(text.card_images_short),
        t_plots_short = html_escape(text.card_plots_short),
        t_latest = html_escape(text.card_latest_comparison),
        s_map = html_escape(text.section_plot_map),
        s_aggregates = html_escape(text.section_aggregates),
        s_plot_indicators = html_escape(text.section_plot_indicators),
        s_usage = html_escape(text.section_plugin_usage),
        s_comparisons = html_escape(text.section_comparisons),
        s_results = html_escape(text.section_results),
        s_image_metadata = html_escape(text.section_image_metadata),
        c_indicator = html_escape(text.col_indicator),
        c_unit = html_escape(text.col_unit),
        c_plot = html_escape(text.col_plot),
        c_min = html_escape(text.col_min),
        c_mean = html_escape(text.col_mean),
        c_max = html_escape(text.col_max),
        c_plugin = html_escape(text.col_plugin),
        c_value = html_escape(text.col_value),
        c_recorded = html_escape(text.col_recorded),
        c_images = html_escape(text.col_images),
        c_last_run = html_escape(text.col_last_run),
        c_period = html_escape(text.col_period),
        c_interval = html_escape(text.col_interval),
        c_coverage = html_escape(text.col_coverage),
        c_delta = html_escape(text.col_delta),
        c_level = html_escape(text.col_level),
        c_metric = html_escape(text.col_metric),
        c_target = html_escape(text.col_target),
        footer = html_escape(text.footer),
        title = html_escape(project_name),
        project_id = html_escape(&dashboard.project_id),
        generated_at = html_escape(generated_at),
        sessions = dashboard.sessions,
        images = dashboard.images,
        geotagged = dashboard.geotagged_images,
        plots = dashboard.plots,
        area = dashboard.plot_area_ha,
        plugin_results = dashboard.plugin_results,
        image_plugin_results = dashboard.image_plugin_results,
        plot_plugin_runs = dashboard.plot_plugin_runs,
        latest = latest_comparison_summary(dashboard.latest_comparison.as_ref(), text),
        plot_map = render_plots_map_svg(plots, text),
        chart = render_bar_chart(&aggregates, text),
        aggregate_rows = render_rows(&dashboard.indicator_aggregates, render_aggregate_row),
        indicator_rows = render_rows(plot_indicators, render_plot_indicator_row),
        plugin_rows = render_rows(&dashboard.plugins, render_plugin_usage_row),
        comparison_rows = render_rows(comparisons, |comparison| {
            render_comparison_row(comparison, text)
        }),
        explorer_rows = render_rows(result_rows, render_explorer_row),
        image_metadata_section = render_image_metadata_section(images, text),
    )
}

/// JSON mirror of the report data, for automated pipelines. Pure formatting of
/// already-aggregated values.
pub fn report_payload(
    project_name: &str,
    dashboard: &ProjectDashboard,
    comparisons: &[ComparisonRecord],
    plot_indicators: &[PlotIndicatorRow],
) -> Value {
    json!({
        "project": project_name,
        "dashboard": dashboard,
        "comparisons": comparisons,
        "plot_indicators": plot_indicators
            .iter()
            .map(|row| json!({
                "plot": row.plot,
                "plugin": row.plugin,
                "indicator": row.indicator,
                "unit": row.unit,
                "value": row.value,
                "text_value": row.text_value,
                "display": row.display(),
                "created_at": row.created_at,
            }))
            .collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::module_11::report_text::{EN, ID};

    fn comparison(delta: f64) -> ComparisonRecord {
        ComparisonRecord {
            id: "c1".into(),
            project_id: Some("p1".into()),
            before_session_id: "s1".into(),
            after_session_id: "s2".into(),
            before_image_id: "i1".into(),
            after_image_id: "i2".into(),
            before_date: "2026-01-01".into(),
            after_date: "2026-02-01".into(),
            interval_days: 31,
            metric: "vegetation_coverage_percent".into(),
            before_value: 40.0,
            after_value: 40.0 + delta,
            delta,
            magnitude: delta.abs(),
            magnitude_level: "rendah".into(),
            created_at: "2026-02-01T00:00:00Z".into(),
        }
    }

    #[test]
    fn escapes_html_metacharacters() {
        assert_eq!(
            html_escape("<b> & \"x\"</b>"),
            "&lt;b&gt; &amp; &quot;x&quot;&lt;/b&gt;"
        );
    }

    #[test]
    fn table_rows_escape_every_cell() {
        assert_eq!(
            render_table_row(&["a".into(), "<b>".into()]),
            "<tr><td>a</td><td>&lt;b&gt;</td></tr>"
        );
        assert_eq!(render_table_row(&[]), "<tr></tr>");
    }

    #[test]
    fn chart_renders_labels_and_values() {
        let svg = render_bar_chart(
            &[
                ("coverage_percentage".to_string(), 40.0),
                ("mean_vari".to_string(), 0.2),
            ],
            &ID,
        );
        assert!(svg.contains("coverage_percentage"));
        assert!(svg.contains("40.00"));
        assert!(svg.contains("<svg"));
        assert!(render_bar_chart(&[], &ID).contains("Belum ada data indikator"));
        assert!(render_bar_chart(&[], &EN).contains("No indicator data yet"));
    }

    #[test]
    fn comparison_rows_carry_signed_deltas() {
        let row = render_comparison_row(&comparison(2.5), &ID);
        assert!(row.contains("2026-01-01 → 2026-02-01"));
        assert!(row.contains("<td>31 hari</td>"));
        assert!(row.contains("<td>+2.50</td>"));
        assert!(render_comparison_row(&comparison(-1.0), &ID).contains("<td>-1.00</td>"));
        let english = render_comparison_row(&comparison(2.5), &EN);
        assert!(english.contains("<td>31 days</td>"));
        assert!(english.contains("<td>low</td>"));
    }

    #[test]
    fn latest_summary_handles_missing_comparison() {
        assert_eq!(
            latest_comparison_summary(None, &ID),
            "belum ada perbandingan"
        );
        assert_eq!(latest_comparison_summary(None, &EN), "no comparison yet");
        assert_eq!(
            latest_comparison_summary(Some(&comparison(2.5)), &ID),
            "2026-01-01 → 2026-02-01 (+2.50 pp, rendah)"
        );
    }

    #[test]
    fn plots_map_svg_renders_polygons_and_empty_state() {
        assert!(render_plots_map_svg(&[], &ID).contains("Belum ada batas plot"));
        assert!(render_plots_map_svg(&[], &EN).contains("No plot boundaries"));
        let plot = PlotRecord {
            id: "plot-1".into(),
            project_id: Some("p1".into()),
            session_id: None,
            name: "Blok <A>".into(),
            geometry: json!({
                "type": "Polygon",
                "coordinates": [[[110.0, -7.0], [110.01, -7.0], [110.01, -6.99], [110.0, -7.0]]]
            }),
            source_aoi_id: None,
            area_m2: 1000.0,
            area_ha: 0.1,
            perimeter_m: 120.0,
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
        };
        let svg = render_plots_map_svg(&[plot], &EN);
        assert!(svg.contains("<svg"));
        assert!(svg.contains("<polygon"));
        assert!(svg.contains("Blok &lt;A&gt;"));
    }
}
