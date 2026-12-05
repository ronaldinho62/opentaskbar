use super::*;

#[test]
fn snaps_sizes_to_reference_ladder() {
    assert_eq!(snap_icon_size(0), 12);
    assert_eq!(snap_icon_size(13), 12);
    assert_eq!(snap_icon_size(30), 32);
    assert_eq!(snap_icon_size(200), 256);
    assert_eq!(snap_icon_size(9999), 256);
}

#[test]
fn premultiplied_roundtrip() {
    let mut pixels = vec![200u8, 100, 50, 128, 255, 255, 255, 255];
    let original = pixels.clone();
    straight_to_premultiplied(&mut pixels);
    assert_eq!(pixels[3], 128);
    assert!(pixels[0] <= original[0]);
    premultiplied_to_straight(&mut pixels);
    // 8-bit premultiply roundtrip loses at most one level per channel.
    for (got, want) in pixels.iter().zip(original.iter()) {
        assert!(got.abs_diff(*want) <= 1, "{got} vs {want}");
    }
}

#[test]
fn cache_dir_uses_the_shared_rust_cache_folder() {
    assert_eq!(cache_dir(), opentaskbar_core::paths::rust_cache_dir());
    assert!(cache_dir().ends_with(Path::new("rust-cache").join("icon-cache")));
    assert_eq!(cache_path("app.exe").parent(), Some(cache_dir().as_path()));
}

#[test]
fn folder_fingerprint_ignores_children_but_tracks_desktop_ini() {
    let dir = std::env::temp_dir().join(format!(
        "opentaskbar-icon-fp-{}-{:x}",
        std::process::id(),
        hash_key(&format!("{:?}", std::time::SystemTime::now()))
    ));
    fs::create_dir_all(&dir).unwrap();
    let spec = dir.to_string_lossy().into_owned();
    let empty = fingerprint(&spec);
    assert!(empty.is_some());

    fs::write(dir.join("download.bin"), b"payload").unwrap();
    assert_eq!(
        fingerprint(&spec),
        empty,
        "a new child must not bust the folder icon cache"
    );

    fs::write(dir.join("desktop.ini"), b"[.ShellClassInfo]\r\n").unwrap();
    assert_ne!(
        fingerprint(&spec),
        empty,
        "desktop.ini decides the folder icon"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn hover_variants_have_distinct_keys() {
    assert_ne!(
        hover_variant_key("app.exe", false),
        hover_variant_key("app.exe", true)
    );
}
