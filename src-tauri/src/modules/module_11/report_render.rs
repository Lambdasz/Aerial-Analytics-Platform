//! Module 11: pure HTML and SVG rendering for the printable report.
//!
//! # Purity
//!
//! Every function here is pure: it turns already-loaded data into a string
//! or a JSON value. No database, filesystem or clock access.

use serde_json::{json, Value};

use super::models::{IndicatorAggregate, PlotIndicatorRow, PluginUsage, ProjectDashboard};
use super::transform::format_signed_delta;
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
pub fn render_bar_chart(items: &[(String, f64)]) -> String {
    if items.is_empty() {
        return "<p class=\"muted\">Belum ada data indikator.</p>".to_string();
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
pub fn render_comparison_row(comparison: &ComparisonRecord) -> String {
    render_table_row(&[
        format!("{} → {}", comparison.before_date, comparison.after_date),
        format!("{} hari", comparison.interval_days),
        format!(
            "{:.2} → {:.2}",
            comparison.before_value, comparison.after_value
        ),
        format_signed_delta(comparison.delta),
        comparison.magnitude_level.clone(),
        comparison.metric.clone(),
    ])
}

/// One plugin result explorer row: `(image, plugin, metric, value)`. Pure.
pub fn render_explorer_row(row: &(String, String, String, String)) -> String {
    let (image, plugin, metric, value) = row;
    render_table_row(&[image.clone(), plugin.clone(), metric.clone(), value.clone()])
}

/// Escaped one-line summary of the latest comparison for the header card.
/// Pure.
pub fn latest_comparison_summary(comparison: Option<&ComparisonRecord>) -> String {
    comparison
        .map(|comparison| {
            format!(
                "{} → {} ({} pp, {})",
                html_escape(&comparison.before_date),
                html_escape(&comparison.after_date),
                format_signed_delta(comparison.delta),
                html_escape(&comparison.magnitude_level)
            )
        })
        .unwrap_or_else(|| "belum ada perbandingan".to_string())
}

/// Renders every item with `render` and joins the results. Pure.
fn render_rows<T>(items: &[T], render: impl Fn(&T) -> String) -> String {
    items.iter().map(render).collect()
}

/// Renders the complete report document. Pure.
pub fn render_report_html(
    project_name: &str,
    dashboard: &ProjectDashboard,
    comparisons: &[ComparisonRecord],
    plot_indicators: &[PlotIndicatorRow],
    result_rows: &[(String, String, String, String)],
    generated_at: &str,
) -> String {
    let aggregates: Vec<(String, f64)> = dashboard
        .indicator_aggregates
        .iter()
        .map(|aggregate| (aggregate.indicator.clone(), aggregate.mean))
        .collect();

    format!(
        "<!doctype html>\n<html lang=\"id\"><head><meta charset=\"utf-8\">\
         <title>Laporan Aerial Analytics: {title}</title>\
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
         <h1>Laporan Aerial Analytics: {title}</h1>\
         <p class=\"muted\">Proyek {project_id} · dibuat {generated_at} · ringkasan hasil tersimpan</p>\
         <div class=\"cards\">\
         <div class=\"card\">Sesi<b>{sessions}</b></div>\
         <div class=\"card\">Citra<b>{images}</b><span class=\"muted\">{geotagged} tergeotag</span></div>\
         <div class=\"card\">Plot<b>{plots}</b><span class=\"muted\">{area:.2} ha</span></div>\
         <div class=\"card\">Hasil plugin<b>{plugin_results}</b></div>\
         <div class=\"card\">Perbandingan terakhir<b>{latest}</b></div>\
         </div>\
         <h2>Agregat indikator</h2>{chart}\
         <table><thead><tr><th>Indikator</th><th>Satuan</th><th>Plot</th><th>Min</th><th>Rata-rata</th><th>Maks</th></tr></thead>\
         <tbody>{aggregate_rows}</tbody></table>\
         <h2>Plot dan indikatornya</h2>\
         <table><thead><tr><th>Plot</th><th>Plugin</th><th>Indikator</th><th>Nilai</th><th>Tercatat</th></tr></thead>\
         <tbody>{indicator_rows}</tbody></table>\
         <h2>Penggunaan plugin</h2>\
         <table><thead><tr><th>Plugin</th><th>Eksekusi</th><th>Terakhir dijalankan</th></tr></thead>\
         <tbody>{plugin_rows}</tbody></table>\
         <h2>Perbandingan temporal</h2>\
         <table><thead><tr><th>Periode</th><th>Interval</th><th>Tutupan</th><th>Delta</th><th>Tingkat</th><th>Metrik</th></tr></thead>\
         <tbody>{comparison_rows}</tbody></table>\
         <h2>Hasil plugin</h2>\
         <table><thead><tr><th>Target</th><th>Plugin</th><th>Metrik</th><th>Nilai</th></tr></thead>\
         <tbody>{explorer_rows}</tbody></table>\
         <footer><p class=\"muted\">Dibuat oleh Aerial Analytics Platform (Modul 11). \
         Data berasal dari sesi Modul 1, hasil plugin Modul 4-8, plot Modul 9, dan perbandingan Modul 10.</p></footer>\
         </body></html>\n",
        title = html_escape(project_name),
        project_id = html_escape(&dashboard.project_id),
        generated_at = html_escape(generated_at),
        sessions = dashboard.sessions,
        images = dashboard.images,
        geotagged = dashboard.geotagged_images,
        plots = dashboard.plots,
        area = dashboard.plot_area_ha,
        plugin_results = dashboard.plugin_results,
        latest = latest_comparison_summary(dashboard.latest_comparison.as_ref()),
        chart = render_bar_chart(&aggregates),
        aggregate_rows = render_rows(&dashboard.indicator_aggregates, render_aggregate_row),
        indicator_rows = render_rows(plot_indicators, render_plot_indicator_row),
        plugin_rows = render_rows(&dashboard.plugins, render_plugin_usage_row),
        comparison_rows = render_rows(comparisons, render_comparison_row),
        explorer_rows = render_rows(result_rows, render_explorer_row),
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
        let svg = render_bar_chart(&[
            ("coverage_percentage".to_string(), 40.0),
            ("mean_vari".to_string(), 0.2),
        ]);
        assert!(svg.contains("coverage_percentage"));
        assert!(svg.contains("40.00"));
        assert!(svg.contains("<svg"));
        assert!(render_bar_chart(&[]).contains("Belum ada data indikator"));
    }

    #[test]
    fn comparison_rows_carry_signed_deltas() {
        let row = render_comparison_row(&comparison(2.5));
        assert!(row.contains("2026-01-01 → 2026-02-01"));
        assert!(row.contains("<td>31 hari</td>"));
        assert!(row.contains("<td>+2.50</td>"));
        assert!(render_comparison_row(&comparison(-1.0)).contains("<td>-1.00</td>"));
    }

    #[test]
    fn latest_summary_handles_missing_comparison() {
        assert_eq!(latest_comparison_summary(None), "belum ada perbandingan");
        assert_eq!(
            latest_comparison_summary(Some(&comparison(2.5))),
            "2026-01-01 → 2026-02-01 (+2.50 pp, rendah)"
        );
    }
}
