use serde_json::json;

use crate::modules::module_09::plots::PlotRecord;
use crate::modules::module_10::comparisons::ComparisonRecord;
use crate::modules::module_11::report_render::{
    html_escape, latest_comparison_summary, render_bar_chart, render_comparison_row,
    render_plots_map_svg, render_table_row,
};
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
