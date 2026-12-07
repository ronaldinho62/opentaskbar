use super::*;

#[test]
fn all_assets_embedded() {
    assert_eq!(bundled_fonts().len(), 4);
    assert!(bundled_fonts().iter().all(|bytes| bytes.len() > 100_000));
    assert_eq!(FLAG_LOCALES.len(), 15);
    assert!(
        FLAG_LOCALES
            .iter()
            .all(|locale| flag_bytes(locale).is_some())
    );
    // 5 fonts + 17 locale flags + 249 country flags + 26 theme files/licenses.
    assert_eq!(all_paths().len(), 5 + 17 + 249 + 26);
}

#[test]
fn asset_source_lists_and_loads_every_path() {
    let assets = EmbeddedAssets;
    let paths = all_paths();
    for path in paths {
        assert!(assets.load(path).unwrap().is_some(), "missing {path}");
    }
    assert_eq!(assets.list("themes").unwrap().len(), 26);
    assert_eq!(assets.list("flags").unwrap().len(), 17 + 249);
    for (code, _) in crate::platform::country_city::COUNTRIES {
        assert!(
            assets.load(&format!("flags/{code}.png")).unwrap().is_some(),
            "missing bundled flag for {code}"
        );
    }
    assert!(assets.load("flags/xx-XX.png").unwrap().is_none());
}
