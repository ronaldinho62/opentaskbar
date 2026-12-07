use super::fold_search_text;

#[test]
fn folds_turkish_dotted_and_dotless_i_together() {
    assert_eq!(fold_search_text("İstanbul"), "istanbul");
    assert_eq!(fold_search_text("Istanbul"), "istanbul");
    assert_eq!(fold_search_text("ISTANBUL"), "istanbul");
    assert_eq!(fold_search_text("istanbul"), "istanbul");
    assert_eq!(fold_search_text("İzmir"), "izmir");
    assert_eq!(fold_search_text("izmir"), "izmir");
    assert_eq!(fold_search_text("Isparta"), "isparta");
    assert_eq!(fold_search_text("ısparta"), "isparta");
}

#[test]
fn folds_country_accents_and_case() {
    assert_eq!(fold_search_text("Türkiye"), "turkiye");
    assert_eq!(fold_search_text("turkiye"), "turkiye");
    assert_eq!(fold_search_text("TÜRKİYE"), "turkiye");
    assert_eq!(fold_search_text("Åland Islands"), "aland islands");
}

#[test]
fn folds_international_latin_and_combining_marks() {
    assert_eq!(fold_search_text("São Paulo"), "sao paulo");
    assert_eq!(fold_search_text("Zürich"), "zurich");
    assert_eq!(fold_search_text("Malmö"), "malmo");
    assert_eq!(fold_search_text("Reykjavík"), "reykjavik");
    assert_eq!(fold_search_text("Łódź"), "lodz");
    assert_eq!(fold_search_text("Đà Nẵng"), "da nang");
    assert_eq!(fold_search_text("A Coruña"), "a coruna");
    assert_eq!(fold_search_text("Straße"), "strasse");
    assert_eq!(fold_search_text("Ærø"), "aero");
    assert_eq!(
        fold_search_text("Zürich"),
        fold_search_text("zu\u{308}rich")
    );
}

#[test]
fn leaves_non_latin_scripts_searchable() {
    assert_eq!(fold_search_text("東京"), "東京");
    assert_eq!(fold_search_text("Москва"), "москва");
    assert_eq!(fold_search_text("Αθήνα"), "αθηνα");
}

#[test]
fn uses_unicode_decomposition_for_compatibility_forms_and_marks() {
    assert_eq!(fold_search_text("café"), fold_search_text("cafe\u{301}"));
    assert_eq!(fold_search_text("ＡＢＣ"), "abc");
    assert_eq!(fold_search_text("ﬃ"), "ffi");
    assert_eq!(fold_search_text("ἌΘΗΝΑ"), fold_search_text("αθηνα"));
    assert_eq!(fold_search_text("ẞtraße"), "sstrasse");
}
