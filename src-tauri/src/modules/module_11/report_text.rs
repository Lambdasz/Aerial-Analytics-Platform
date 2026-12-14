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
    #[default]
    En,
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
    pub title_prefix: &'static str,
    pub project: &'static str,
    pub generated: &'static str,
    pub stored_summary: &'static str,
    pub card_sessions: &'static str,
    pub card_images: &'static str,
    pub card_geotagged: &'static str,
    pub card_plots: &'static str,
    pub card_plugin_results: &'static str,
    pub card_images_short: &'static str,
    pub card_plots_short: &'static str,
    pub card_latest_comparison: &'static str,
    pub no_comparison: &'static str,
    pub section_plot_map: &'static str,
    pub section_aggregates: &'static str,
    pub section_plot_indicators: &'static str,
    pub section_plugin_usage: &'static str,
    pub section_comparisons: &'static str,
    pub section_results: &'static str,
    pub section_image_metadata: &'static str,
    pub col_indicator: &'static str,
    pub col_unit: &'static str,
    pub col_plot: &'static str,
    pub col_min: &'static str,
    pub col_mean: &'static str,
    pub col_max: &'static str,
    pub col_plugin: &'static str,
    pub col_value: &'static str,
    pub col_recorded: &'static str,
    pub col_images: &'static str,
    pub col_last_run: &'static str,
    pub col_period: &'static str,
    pub col_interval: &'static str,
    pub col_coverage: &'static str,
    pub col_delta: &'static str,
    pub col_level: &'static str,
    pub col_metric: &'static str,
    pub col_target: &'static str,
    pub col_session: &'static str,
    pub col_image: &'static str,
    pub col_gps: &'static str,
    pub col_altitude: &'static str,
    pub col_gsd: &'static str,
    pub col_sharpness: &'static str,
    pub col_exposure: &'static str,
    pub quality_sharp: &'static str,
    pub quality_blurry: &'static str,
    pub no_images_data: &'static str,
    pub no_indicator_data: &'static str,
    pub no_plot_boundaries: &'static str,
    pub plot_map_label: &'static str,
    /// Suffix after the interval number, e.g. `31 days`.
    pub days: &'static str,
    pub level_low: &'static str,
    pub level_medium: &'static str,
    pub level_high: &'static str,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_map_to_languages_with_english_fallback() {
        assert_eq!(ReportLang::from_code(Some("id")), ReportLang::Id);
        assert_eq!(ReportLang::from_code(Some(" ID ")), ReportLang::Id);
        assert_eq!(ReportLang::from_code(Some("en")), ReportLang::En);
        assert_eq!(ReportLang::from_code(Some("fr")), ReportLang::En);
        assert_eq!(ReportLang::from_code(None), ReportLang::En);
    }

    #[test]
    fn stored_levels_are_translated() {
        assert_eq!(EN.level("tinggi"), "high");
        assert_eq!(ID.level("tinggi"), "tinggi");
        assert_eq!(EN.level("custom"), "custom");
    }
}
