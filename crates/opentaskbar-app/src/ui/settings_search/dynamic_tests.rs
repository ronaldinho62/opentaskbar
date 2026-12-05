use super::{SearchCatalog, widget_has_settings, widgets};

#[test]
fn catalog_is_built_from_the_live_widget_catalog() {
    let catalog = SearchCatalog::new();
    let ids: Vec<_> = catalog
        .entries()
        .iter()
        .filter_map(|e| e.widget_id)
        .collect();
    assert!(ids.contains(&"weather"));
    // The AI-usage panel group stays in sync with the live widget list.
    assert!(ids.iter().any(|id| id.starts_with("aiusage_")));
    assert!(ids.contains(&"stacks"));
    assert!(ids.len() >= widgets_len());
}

fn widgets_len() -> usize {
    crate::widgets::catalog_widgets().count()
}

#[test]
fn search_matches_ws_a_field_names_and_visible_labels() {
    let catalog = SearchCatalog::new();
    let by_field = catalog.search("docktopgappixels");
    assert!(by_field.iter().any(|e| e.field == "DockTopGapPixels"));
    let by_alias = catalog.search("LauncherHotkey");
    assert!(by_alias.iter().any(|e| e.field == "LauncherHotkey"));
    let by_label = catalog.search("weather");
    assert!(by_label.iter().any(|e| e.label == "Weather"));
    let multi = catalog.search("theme editor");
    assert!(
        multi
            .iter()
            .any(|e| e.label == opentaskbar_core::i18n::t("SearchLabelThemeEditor"))
    );
    assert_eq!(
        catalog.search("zzzz-not-present"),
        [] as [&crate::ui::settings_search::SearchEntry; 0]
    );
    // The predicate must match the registry, not a second hand-written list.
    for widget in crate::widgets::catalog_widgets() {
        assert_eq!(
            widget_has_settings(widget.id),
            widgets::WidgetOption::for_id(widget.id).is_some_and(|option| option.has_settings),
            "settings flag diverged for {}",
            widget.id
        );
    }
    assert!(widget_has_settings("weather"));
    assert!(!widget_has_settings("dayprogress"));
}
