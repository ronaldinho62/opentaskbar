use super::*;

#[test]
fn fallback_clamps_scale_and_reports_leaf_petal_corners() {
    let fallback = IconPackFallback {
        icon_scale: 4.0,
        corner_radius: -1.0,
        shape: IconPackShape::Petal,
        sharp_corner: IconPackCorner::TopLeft,
        ..IconPackFallback::default()
    }
    .clamped();
    assert_eq!(fallback.icon_scale, 1.0);
    assert_eq!(fallback.corner_radius, 0.0);
    assert_eq!(
        fallback.square_corners(),
        vec![IconPackCorner::TopLeft, IconPackCorner::BottomRight]
    );
    assert_eq!(IconPackFallback::default().clamped().icon_scale, 0.64);
}

#[test]
fn candidate_key_order_matches_reference() {
    let keys = IconPack::candidate_keys(
        Some(r"C:\Apps\firefox.exe"),
        Some("FirefoxFirefox_1.0!app"),
        None,
    );
    assert_eq!(
        keys,
        vec![
            "FirefoxFirefox_1.0!app",
            "FirefoxFirefox",
            "FirefoxFirefox_1.0",
            r"C:\Apps\firefox.exe",
            "firefox.exe",
            "firefox"
        ]
    );
    assert_eq!(
        IconPack::candidate_keys(None, None, Some("@recyclebin")),
        vec!["@recyclebin"]
    );
}

#[test]
fn rejects_paths_escaping_the_pack() {
    let root = Path::new("C:\\packs\\nord");
    assert!(resolve_inside_pack(root, Path::new("..\\evil.png")).is_none());
    assert!(resolve_inside_pack(root, Path::new("C:\\evil.png")).is_none());
    assert!(resolve_inside_pack(root, Path::new("icons\\x.txt")).is_none());
}

#[test]
fn loads_bundled_icon_manifests_if_any() {
    let root = Path::new(crate::resource!("themes"));
    for id in [
        "catppuccin",
        "gruvbox",
        "nord",
        "prism",
        "solarized",
        "tokyo-night",
    ] {
        let dir = root.join(id).join("icons");
        if dir.join(MANIFEST_FILE_NAME).exists() {
            let pack = IconPack::load(&dir).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert_ne!(pack.id, "");
        }
    }
}
