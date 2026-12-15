use crate::modules::module_11::report_text::{ReportLang, EN, ID};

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
