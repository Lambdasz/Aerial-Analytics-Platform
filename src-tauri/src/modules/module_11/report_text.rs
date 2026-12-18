//! Module 11: the fixed wording of the HTML report in each UI language.
//!
//! The frontend passes its active language (`"en"` / `"id"`) to
//! `generate_dashboard_report`; [`ReportLang::from_code`] maps it here and
//! [`ReportLang::text`] returns the matching string table. English is the
//! default, like the app.
//!
//! # Purity
//!
//! Everything here is pure: static tables and code-to-variant mapping.

/// Language of the generated report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReportLang {
    /// English.
    #[default]
    En,
    /// Indonesian.
    Id,
}

impl ReportLang {
    /// Maps a UI language code; anything unknown or missing falls back to English.
    pub fn from_code(code: Option<&str>) -> Self {
        match code.map(str::trim) {
            Some(code) if code.eq_ignore_ascii_case("id") => ReportLang::Id,
            _ => ReportLang::En,
        }
    }

    /// The string table for this language.
    pub fn text(self) -> &'static ReportText {
        match self {
            ReportLang::En => &EN,
            ReportLang::Id => &ID,
        }
    }
}

/// Every fixed phrase the report prints. Values are plain text (escaped by the renderer
/// where they are interpolated), except where noted.
#[derive(Debug)]
pub struct ReportText {
    /// `lang` attribute of the `<html>` element.
    pub html_lang: &'static str,
    /// Report text (English: "Aerial Analytics Report").
    pub title_prefix: &'static str,
    /// Report text (English: "Project").
    pub project: &'static str,
    /// Report text (English: "generated").
    pub generated: &'static str,
    /// Report text (English: "summary of stored results").
    pub stored_summary: &'static str,
    /// Summary card label (English: "Sessions").
    pub card_sessions: &'static str,
    /// Summary card label (English: "Images").
    pub card_images: &'static str,
    /// Summary card label (English: "with GPS coordinates").
    pub card_geotagged: &'static str,
    /// Summary card label (English: "Plots").
    pub card_plots: &'static str,
    /// Summary card label (English: "Plugin results").
    pub card_plugin_results: &'static str,
    /// Summary card label (English: "images").
    pub card_images_short: &'static str,
    /// Summary card label (English: "plots").
    pub card_plots_short: &'static str,
    /// Summary card label (English: "Latest comparison").
    pub card_latest_comparison: &'static str,
    /// Placeholder shown when there is no data (English: "no comparison yet").
    pub no_comparison: &'static str,
    /// Section heading (English: "Plot boundary map").
    pub section_plot_map: &'static str,
    /// Section heading (English: "Indicator aggregates").
    pub section_aggregates: &'static str,
    /// Section heading (English: "Plots and their indicators").
    pub section_plot_indicators: &'static str,
    /// Section heading (English: "Plugin usage").
    pub section_plugin_usage: &'static str,
    /// Section heading (English: "Temporal comparisons").
    pub section_comparisons: &'static str,
    /// Section heading (English: "Plugin results").
    pub section_results: &'static str,
    /// Section heading (English: "Image metadata and quality").
    pub section_image_metadata: &'static str,
    /// Table column heading (English: "Indicator").
    pub col_indicator: &'static str,
    /// Table column heading (English: "Unit").
    pub col_unit: &'static str,
    /// Table column heading (English: "Plot").
    pub col_plot: &'static str,
    /// Table column heading (English: "Min").
    pub col_min: &'static str,
    /// Table column heading (English: "Mean").
    pub col_mean: &'static str,
    /// Table column heading (English: "Max").
    pub col_max: &'static str,
    /// Table column heading (English: "Plugin").
    pub col_plugin: &'static str,
    /// Table column heading (English: "Value").
    pub col_value: &'static str,
    /// Table column heading (English: "Recorded").
    pub col_recorded: &'static str,
    /// Table column heading (English: "Images").
    pub col_images: &'static str,
    /// Table column heading (English: "Last run").
    pub col_last_run: &'static str,
    /// Table column heading (English: "Period").
    pub col_period: &'static str,
    /// Table column heading (English: "Interval").
    pub col_interval: &'static str,
    /// Table column heading (English: "Coverage").
    pub col_coverage: &'static str,
    /// Table column heading (English: "Delta").
    pub col_delta: &'static str,
    /// Table column heading (English: "Level").
    pub col_level: &'static str,
    /// Table column heading (English: "Metric").
    pub col_metric: &'static str,
    /// Table column heading (English: "Target").
    pub col_target: &'static str,
    /// Table column heading (English: "Session").
    pub col_session: &'static str,
    /// Table column heading (English: "Image").
    pub col_image: &'static str,
    /// Table column heading (English: "GPS (lat, lon)").
    pub col_gps: &'static str,
    /// Table column heading (English: "Altitude (m)").
    pub col_altitude: &'static str,
    /// Table column heading (English: "GSD (m/px)").
    pub col_gsd: &'static str,
    /// Table column heading (English: "Sharpness").
    pub col_sharpness: &'static str,
    /// Table column heading (English: "Exposure").
    pub col_exposure: &'static str,
    /// Image quality label (English: "sharp").
    pub quality_sharp: &'static str,
    /// Image quality label (English: "blurry").
    pub quality_blurry: &'static str,
    /// Placeholder shown when there is no data (English: "No imported images yet.").
    pub no_images_data: &'static str,
    /// Placeholder shown when there is no data (English: "No indicator data yet.").
    pub no_indicator_data: &'static str,
    /// Placeholder shown when there is no data (English: "No plot boundaries to map yet.").
    pub no_plot_boundaries: &'static str,
    /// Report text (English: "Plot boundary map").
    pub plot_map_label: &'static str,
    /// Suffix after the interval number, e.g. `31 days`.
    pub days: &'static str,
    /// Change level label (English: "low").
    pub level_low: &'static str,
    /// Change level label (English: "medium").
    pub level_medium: &'static str,
    /// Change level label (English: "high").
    pub level_high: &'static str,
    /// Footer line naming the application and the modules the data comes from.
    pub footer: &'static str,
}

impl ReportText {
    /// Display name of a stored magnitude level (`rendah` / `sedang` / `tinggi`);
    /// unknown values are shown as stored.
    pub fn level<'a>(&self, stored: &'a str) -> &'a str {
        match stored {
            "rendah" => self.level_low,
            "sedang" => self.level_medium,
            "tinggi" => self.level_high,
            other => other,
        }
    }
}

/// English report wording.
pub static EN: ReportText = ReportText {
    html_lang: "en",
    title_prefix: "Aerial Analytics Report",
    project: "Project",
    generated: "generated",
    stored_summary: "summary of stored results",
    card_sessions: "Sessions",
    card_images: "Images",
    card_geotagged: "with GPS coordinates",
    card_plots: "Plots",
    card_plugin_results: "Plugin results",
    card_images_short: "images",
    card_plots_short: "plots",
    card_latest_comparison: "Latest comparison",
    no_comparison: "no comparison yet",
    section_plot_map: "Plot boundary map",
    section_aggregates: "Indicator aggregates",
    section_plot_indicators: "Plots and their indicators",
    section_plugin_usage: "Plugin usage",
    section_comparisons: "Temporal comparisons",
    section_results: "Plugin results",
    section_image_metadata: "Image metadata and quality",
    col_indicator: "Indicator",
    col_unit: "Unit",
    col_plot: "Plot",
    col_min: "Min",
    col_mean: "Mean",
    col_max: "Max",
    col_plugin: "Plugin",
    col_value: "Value",
    col_recorded: "Recorded",
    col_images: "Images",
    col_last_run: "Last run",
    col_period: "Period",
    col_interval: "Interval",
    col_coverage: "Coverage",
    col_delta: "Delta",
    col_level: "Level",
    col_metric: "Metric",
    col_target: "Target",
    col_session: "Session",
    col_image: "Image",
    col_gps: "GPS (lat, lon)",
    col_altitude: "Altitude (m)",
    col_gsd: "GSD (m/px)",
    col_sharpness: "Sharpness",
    col_exposure: "Exposure",
    quality_sharp: "sharp",
    quality_blurry: "blurry",
    no_images_data: "No imported images yet.",
    no_indicator_data: "No indicator data yet.",
    no_plot_boundaries: "No plot boundaries to map yet.",
    plot_map_label: "Plot boundary map",
    days: "days",
    level_low: "low",
    level_medium: "medium",
    level_high: "high",
    footer: "Generated by Aerial Analytics Platform (Module 11). Data comes from Module 1 \
             sessions, Module 4-8 plugin results, Module 9 plots, and Module 10 comparisons.",
};

/// Indonesian report wording.
pub static ID: ReportText = ReportText {
    html_lang: "id",
    title_prefix: "Laporan Aerial Analytics",
    project: "Proyek",
    generated: "dibuat",
    stored_summary: "ringkasan hasil tersimpan",
    card_sessions: "Sesi",
    card_images: "Citra",
    card_geotagged: "berkoordinat GPS",
    card_plots: "Plot",
    card_plugin_results: "Hasil plugin",
    card_images_short: "citra",
    card_plots_short: "plot",
    card_latest_comparison: "Perbandingan terakhir",
    no_comparison: "belum ada perbandingan",
    section_plot_map: "Peta batas plot",
    section_aggregates: "Agregat indikator",
    section_plot_indicators: "Plot dan indikatornya",
    section_plugin_usage: "Penggunaan plugin",
    section_comparisons: "Perbandingan temporal",
    section_results: "Hasil plugin",
    section_image_metadata: "Metadata dan kualitas citra",
    col_indicator: "Indikator",
    col_unit: "Satuan",
    col_plot: "Plot",
    col_min: "Min",
    col_mean: "Rata-rata",
    col_max: "Maks",
    col_plugin: "Plugin",
    col_value: "Nilai",
    col_recorded: "Tercatat",
    col_images: "Citra",
    col_last_run: "Terakhir dijalankan",
    col_period: "Periode",
    col_interval: "Interval",
    col_coverage: "Tutupan",
    col_delta: "Delta",
    col_level: "Tingkat",
    col_metric: "Metrik",
    col_target: "Target",
    col_session: "Sesi",
    col_image: "Citra",
    col_gps: "GPS (lat, lon)",
    col_altitude: "Ketinggian (m)",
    col_gsd: "GSD (m/px)",
    col_sharpness: "Ketajaman",
    col_exposure: "Eksposur",
    quality_sharp: "tajam",
    quality_blurry: "buram",
    no_images_data: "Belum ada citra yang diimpor.",
    no_indicator_data: "Belum ada data indikator.",
    no_plot_boundaries: "Belum ada batas plot untuk dipetakan.",
    plot_map_label: "Peta batas plot",
    days: "hari",
    level_low: "rendah",
    level_medium: "sedang",
    level_high: "tinggi",
    footer: "Dibuat oleh Aerial Analytics Platform (Modul 11). Data berasal dari sesi Modul 1, \
             hasil plugin Modul 4-8, plot Modul 9, dan perbandingan Modul 10.",
};
