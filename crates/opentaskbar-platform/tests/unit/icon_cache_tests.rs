// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::borrow_as_ptr)]
use super::*;
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, CreateDIBSection};
use windows_sys::Win32::UI::WindowsAndMessaging::CreateIconIndirect;

#[test]
fn missing_pipes_do_not_leak_the_worker_process() {
    // `Stdio::null()` makes both `take()` calls fail, exercising the error
    // path that used to drop a live `Child` without killing or waiting.
    let child = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Sleep -Seconds 30",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let Ok(child) = child else {
        return; // process creation is environment-dependent; nothing to assert
    };
    assert!(Worker::from_child(child).is_none());
}

#[test]
fn failed_spawn_cleanup_kills_and_reaps_the_child() {
    let Ok(mut child) = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Sleep -Seconds 30",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    else {
        return;
    };
    assert!(child.try_wait().ok().flatten().is_none());
    cleanup_failed_child(&mut child);
    assert!(
        child.try_wait().ok().flatten().is_some(),
        "cleanup must terminate and reap the process"
    );
}

#[test]
fn visibility_gate_rejects_blank_and_malformed_buffers() {
    let blank = vec![0u8; 4 * 4 * 4];
    assert!(!has_visible_pixels(&blank, 4, 4));
    assert!(!has_visible_pixels(&[255, 0, 0, 255], 0, 1));
    assert!(!has_visible_pixels(&[255, 0, 0, 255], 2, 2));

    let mut visible = blank;
    visible[3] = 1;
    assert!(has_visible_pixels(&visible, 4, 4));
}

#[test]
fn hbitmap_to_bgra_handles_top_down_and_bottom_up_dibsections() {
    for (bi_height, top_down) in [(-2i32, true), (2i32, false)] {
        // SAFETY: creates a 2x2 32bpp DIBSECTION, fills two rows with distinct colors,
        // reads them back via `hbitmap_to_bgra`, and deletes the GDI bitmap.
        unsafe {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 2,
                    biHeight: bi_height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                },
                bmiColors: [std::mem::zeroed()],
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let hbm = CreateDIBSection(
                std::ptr::null_mut(),
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            assert!(!hbm.is_null());
            assert!(!bits.is_null());

            let slice = std::slice::from_raw_parts_mut(bits.cast::<u8>(), 2 * 2 * 4);
            // Memory row 0 = blue, memory row 1 = red.
            let row0 = [255u8, 0, 0, 255, 255, 0, 0, 255];
            let row1 = [0u8, 0, 255, 255, 0, 0, 255, 255];
            slice[..8].copy_from_slice(&row0);
            slice[8..16].copy_from_slice(&row1);

            let icon = hbitmap_to_bgra(hbm, false).expect("valid DIBSECTION");
            SysDeleteObject(hbm);

            assert_eq!((icon.width, icon.height), (2, 2));
            let expected_top = if top_down {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            };
            let expected_bot = if top_down {
                [0, 0, 255, 255]
            } else {
                [255, 0, 0, 255]
            };
            assert_eq!(&icon.pixels[0..4], &expected_top);
            assert_eq!(&icon.pixels[8..12], &expected_bot);
        }
    }
}

#[test]
fn hbitmap_to_bgra_rejects_zero_alpha_dibsection() {
    // SAFETY: creates a 2x2 32bpp DIBSECTION initialized to zero alpha and verifies rejection.
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: 2,
                biHeight: -2,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            },
            bmiColors: [std::mem::zeroed()],
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let hbm = CreateDIBSection(
            std::ptr::null_mut(),
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            std::ptr::null_mut(),
            0,
        );
        assert!(!hbm.is_null());
        let slice = std::slice::from_raw_parts_mut(bits.cast::<u8>(), 16);
        slice.fill(0);
        let icon = hbitmap_to_bgra(hbm, true);
        SysDeleteObject(hbm);
        assert!(icon.is_none(), "all-transparent DIB must be rejected");
    }
}

#[test]
fn monochrome_hicon_decodes_and_xor_masks() {
    // 8x8 monochrome icon -> 8x16 1bpp mask bitmap (16-bit word-aligned rows = 2 bytes/row).
    // Upper 8 rows = AND mask: row 0 has leftmost 4 pixels opaque (0), rightmost 4 transparent (1).
    // Lower 8 rows = XOR mask: row 0 has bits 0..2 black (0), bits 2..4 white (1).
    let mut mask_bits = [0u8; 32];
    // Upper half (AND): all transparent (0xFF) except row 0 high nibble = 0x0F.
    for row in 0..8 {
        mask_bits[row * 2] = if row == 0 { 0x0F } else { 0xFF };
    }
    // Lower half (XOR): row 0 bits 2..4 = 1 -> 0b0011_0000 = 0x30.
    mask_bits[8 * 2] = 0x30;

    // SAFETY: builds a monochrome HICON with `hbmColor == null`, decodes it, and frees handles.
    unsafe {
        let hbm_mask = CreateBitmap(8, 16, 1, 1, mask_bits.as_ptr().cast());
        assert!(!hbm_mask.is_null());
        let ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: std::ptr::null_mut(),
        };
        let hicon = CreateIconIndirect(&ii);
        SysDeleteObject(hbm_mask);
        assert!(!hicon.is_null());

        let icon = hicon_to_bgra(hicon).expect("monochrome HICON must decode");
        DestroyIcon(hicon);

        assert_eq!((icon.width, icon.height), (8, 8));
        // Pixel (0,0): AND=0, XOR=0 -> opaque black.
        assert_eq!(&icon.pixels[0..4], &[0, 0, 0, 255]);
        // Pixel (2,0): AND=0, XOR=1 -> opaque white.
        assert_eq!(&icon.pixels[8..12], &[255, 255, 255, 255]);
        // Pixel (4,0): AND=1, XOR=0 -> transparent.
        assert_eq!(&icon.pixels[16..20], &[0, 0, 0, 0]);
    }
}

#[test]
fn normalize_to_square_preserves_aspect_ratio_and_centers() {
    // 8x4 solid green bar -> scaled to 16x8, centered vertically at y=4..12 on 16x16 canvas.
    let mut pixels = Vec::with_capacity(8 * 4 * 4);
    for _ in 0..(8 * 4) {
        pixels.extend_from_slice(&[0, 255, 0, 255]);
    }
    let icon = RawIcon {
        width: 8,
        height: 4,
        pixels: Arc::from(pixels),
    };
    let norm = normalize_to_square(icon, 16).expect("normalized square");
    assert_eq!((norm.width, norm.height), (16, 16));
    // Top padding row (y=0) is transparent.
    assert_eq!(norm.pixels[3], 0);
    // Center row (y=8, x=8) is opaque green.
    let center = (8 * 16 + 8) * 4;
    assert_eq!(norm.pixels[center + 1], 255);
    assert_eq!(norm.pixels[center + 3], 255);
    // Bottom padding row (y=15) is transparent.
    let bottom = (15 * 16 + 8) * 4;
    assert_eq!(norm.pixels[bottom + 3], 0);
}

#[test]
fn normalize_to_square_without_upscale_preserves_native_resolution() {
    let mut pixels = Vec::with_capacity(32 * 24 * 4);
    for _ in 0..(32 * 24) {
        pixels.extend_from_slice(&[255, 0, 0, 255]);
    }
    let icon = RawIcon {
        width: 32,
        height: 24,
        pixels: Arc::from(pixels),
    };
    let norm = normalize_to_square_with_upscale(icon, RECYCLE_BIN_ICON_PX, false)
        .expect("normalized without upscale");
    // Must stay at native 32x32 rather than inflating to a blurry 256x256 bitmap.
    assert_eq!((norm.width, norm.height), (32, 32));
}

#[test]
fn downscale_icon_for_surface_prefilters_large_icons_without_upscaling_small_ones() {
    let large = RawIcon {
        width: 256,
        height: 256,
        pixels: Arc::from(vec![0xffu8; 256 * 256 * 4]),
    };
    let downscaled = downscale_icon_for_surface(large, 64);
    assert_eq!((downscaled.width, downscaled.height), (64, 64));

    let small = RawIcon {
        width: 32,
        height: 32,
        pixels: Arc::from(vec![0xffu8; 32 * 32 * 4]),
    };
    let preserved = downscale_icon_for_surface(small, 64);
    assert_eq!((preserved.width, preserved.height), (32, 32));
}

#[test]
fn native_recycle_bin_icons_extract_for_both_empty_and_full_states() {
    let empty = extract_recycle_bin_icon(false).expect("empty native recycle bin icon");
    let full = extract_recycle_bin_icon(true).expect("full native recycle bin icon");
    assert_eq!(empty.width, empty.height);
    assert_eq!(full.width, full.height);
    assert!(empty.width >= 16 && empty.width <= RECYCLE_BIN_ICON_PX);
    assert!(full.width >= 16 && full.width <= RECYCLE_BIN_ICON_PX);
    assert!(has_visible_pixels(&empty.pixels, empty.width, empty.height));
    assert!(has_visible_pixels(&full.pixels, full.width, full.height));
}

#[test]
fn mrt_asset_selection_prefers_unplated_targetsize_then_scale() {
    let candidates = vec![
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.png"),
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.scale-100.png"),
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.scale-150.png"),
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.scale-200.png"),
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.targetsize-48_altform-unplated.png"),
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.targetsize-64_altform-unplated.png"),
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.targetsize-256_altform-unplated.png"),
        PathBuf::from(
            r"C:\Pkg\Assets\Square44x44Logo.targetsize-64_altform-unplated_contrast-white.png",
        ),
        PathBuf::from(r"C:\Pkg\Assets\OtherLogo.targetsize-64_altform-unplated.png"),
    ];

    let ranked_64 = rank_mrt_asset_candidates("Square44x44Logo", &candidates, 64);
    assert_eq!(
        ranked_64[0],
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.targetsize-64_altform-unplated.png")
    );
    assert_eq!(
        ranked_64[1],
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.targetsize-256_altform-unplated.png")
    );
    assert_eq!(
        ranked_64[2],
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.targetsize-48_altform-unplated.png")
    );
    assert!(!ranked_64.iter().any(|p| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("OtherLogo"))
    }));

    let scale_only = vec![
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.scale-100.png"),
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.scale-150.png"),
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.scale-200.png"),
    ];
    let ranked_scale = rank_mrt_asset_candidates("Square44x44Logo", &scale_only, 64);
    assert_eq!(
        ranked_scale[0],
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.scale-200.png")
    );
    assert_eq!(
        ranked_scale[1],
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.scale-150.png")
    );
    assert_eq!(
        ranked_scale[2],
        PathBuf::from(r"C:\Pkg\Assets\Square44x44Logo.scale-100.png")
    );
}

#[test]
fn oticon09_invalidates_legacy_magics_and_rejects_zero_alpha_payloads() {
    let valid = RawIcon {
        width: 2,
        height: 2,
        pixels: Arc::from(vec![
            10, 20, 30, 255, 10, 20, 30, 255, 10, 20, 30, 255, 10, 20, 30, 255,
        ]),
    };
    let encoded = encode_cache_bytes(&valid, 42).expect("encode valid");
    assert_eq!(&encoded[..8], b"OTICON09");
    let decoded = decode_cache_bytes(encoded.clone(), 42, Some(2)).expect("decode valid");
    assert_eq!((decoded.width, decoded.height), (2, 2));

    // Reject legacy entries so icons are extracted using the new alpha bounds.
    for old_magic in [b"OTICON08", b"OTICON07", b"OTICON06"] {
        let mut legacy = encoded.clone();
        legacy[..8].copy_from_slice(old_magic);
        assert!(decode_cache_bytes(legacy, 42, Some(2)).is_none());
    }

    // Zero-alpha payload must be rejected on both encode and decode.
    let blank = RawIcon {
        width: 2,
        height: 2,
        pixels: Arc::from(vec![0u8; 16]),
    };
    assert!(encode_cache_bytes(&blank, 42).is_none());
    let mut corrupt_blank = encoded;
    corrupt_blank[CACHE_HEADER_LEN..].fill(0);
    assert!(decode_cache_bytes(corrupt_blank, 42, Some(2)).is_none());
}

#[test]
fn instant_generic_icon_for_path_returns_visible_icons_without_touching_disk() {
    let fake_dir = Path::new(r"Z:\NonExistent\OneDriveCloudOnly\Folder");
    let (dw, dh, dpixels) =
        instant_generic_icon_for_path(fake_dir, true).expect("generic folder icon");
    assert_eq!((dw, dh), (ICON_PX, ICON_PX));
    assert!(has_visible_pixels(&dpixels, dw, dh));

    let fake_file = Path::new(r"Z:\NonExistent\OneDriveCloudOnly\document.txt");
    let (fw, fh, fpixels) =
        instant_generic_icon_for_path(fake_file, false).expect("generic txt icon");
    assert_eq!((fw, fh), (ICON_PX, ICON_PX));
    assert!(has_visible_pixels(&fpixels, fw, fh));
}

#[test]
fn memory_cache_stores_and_retrieves_entries() {
    let spec = r"C:\Test\MemoryCacheHit.exe";
    let icon = RawIcon {
        width: 4,
        height: 4,
        pixels: Arc::from(vec![255u8; 4 * 4 * 4]),
    };
    insert_memory_cache(spec, 4, &icon);
    let (w, h, px) = lookup_memory_cached(r"c:\test\memorycachehit.exe", 4)
        .expect("case-insensitive memory cache hit");
    assert_eq!((w, h), (4, 4));
    assert_eq!(px.len(), 64);
}

fn test_icon(bytes: usize) -> RawIcon {
    RawIcon {
        width: 1,
        height: 1,
        pixels: Arc::from(vec![255u8; bytes]),
    }
}

fn test_key(name: &str) -> MemoryCacheKey {
    memory_cache_key(name, 4, 0)
}

#[test]
fn memory_cache_evicts_oldest_by_byte_budget() {
    let mut cache = MemoryIconCache {
        entries: HashMap::new(),
        bytes: 0,
    };
    for (tick, name) in ["a", "b", "c"].into_iter().enumerate() {
        cache.insert(test_key(name), &test_icon(40), tick as u64 + 1, 16, 100);
    }
    assert_eq!((cache.entries.len(), cache.bytes), (2, 80));
    assert!(!cache.entries.contains_key(&test_key("a")));
    // Touching `b` makes `c` the oldest.
    cache.entries[&test_key("b")]
        .last_used
        .store(10, Ordering::Relaxed);
    cache.insert(test_key("d"), &test_icon(50), 11, 16, 100);
    assert!(cache.entries.contains_key(&test_key("b")));
    assert!(!cache.entries.contains_key(&test_key("c")));
    assert_eq!(cache.bytes, 90);
    // Oversized payloads are rejected without disturbing the cache.
    cache.insert(test_key("huge"), &test_icon(101), 12, 16, 100);
    assert_eq!((cache.entries.len(), cache.bytes), (2, 90));
}

#[test]
fn memory_cache_replace_and_entry_cap_keep_bytes_exact() {
    let mut cache = MemoryIconCache {
        entries: HashMap::new(),
        bytes: 0,
    };
    cache.insert(test_key("a"), &test_icon(30), 1, 2, 1000);
    cache.insert(test_key("a"), &test_icon(10), 2, 2, 1000);
    assert_eq!((cache.entries.len(), cache.bytes), (1, 10));
    cache.insert(test_key("b"), &test_icon(20), 3, 2, 1000);
    cache.insert(test_key("c"), &test_icon(5), 4, 2, 1000);
    assert_eq!((cache.entries.len(), cache.bytes), (2, 25));
    cache.bytes = 0;
    cache.recompute_bytes();
    assert_eq!(cache.bytes, 25);
}

#[test]
fn concurrent_disk_cache_writes_publish_one_intact_entry() {
    let dir = std::env::temp_dir().join(format!(
        "opentaskbar-icon-write-race-{}-{:x}",
        std::process::id(),
        hash_key(&format!("{:?}", std::time::SystemTime::now()))
    ));
    fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("app.exe");
    fs::write(&exe, b"payload").unwrap();
    let spec = exe.to_string_lossy().into_owned();
    let icon = RawIcon {
        width: 16,
        height: 16,
        pixels: Arc::from(vec![255u8; 16 * 16 * 4]),
    };
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let spec = spec.clone();
            let icon = icon.clone();
            std::thread::spawn(move || {
                for _ in 0..25 {
                    write_cached_sized(&spec, 16, &icon);
                }
            })
        })
        .collect();
    for handle in threads {
        handle.join().unwrap();
    }
    let cached = read_cached_sized(&spec, 16).expect("concurrent writes must not tear the entry");
    assert_eq!((cached.width, cached.height), (16, 16));
    assert_eq!(cached.pixels.len(), 16 * 16 * 4);
    let _ = fs::remove_file(cache_path_for_size(&spec, 16));
    let _ = fs::remove_file(cache_path_for_size(&spec, 16).with_extension("tmp"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn normalize_square_removes_asymmetric_transparent_padding() {
    let mut pixels = vec![0; 16 * 16 * 4];
    for y in 3..11 {
        for x in 1..9 {
            let offset = (y * 16 + x) * 4;
            pixels[offset..offset + 4].copy_from_slice(&[0, 255, 0, 255]);
        }
    }
    let icon = RawIcon {
        width: 16,
        height: 16,
        pixels: Arc::from(pixels),
    };
    let normalized = normalize_to_square(icon, 16).expect("visible icon");
    assert_eq!((normalized.width, normalized.height), (16, 16));
    assert!(
        normalized
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[3] == 255)
    );
}
