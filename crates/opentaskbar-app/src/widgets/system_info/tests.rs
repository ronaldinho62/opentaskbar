use super::*;

#[test]
fn hardware_names_lose_trademarks_and_extra_spaces() {
    assert_eq!(
        tidy("  AMD Ryzen 9 7950X 16-Core Processor   "),
        "AMD Ryzen 9 7950X 16-Core Processor"
    );
    assert_eq!(tidy("Intel(R) Core(TM) i7-12700K"), "Intel Core i7-12700K");
}

#[test]
fn board_names_skip_placeholders_and_repeated_makers() {
    let some = |text: &str| Some(text.to_owned());
    assert_eq!(
        board_name(
            some("ASUSTeK COMPUTER INC."),
            some("ROG STRIX X670E-E GAMING WIFI")
        ),
        "ASUS ROG STRIX X670E-E GAMING WIFI"
    );
    assert_eq!(
        board_name(
            some("Micro-Star International Co., Ltd."),
            some("MAG B650 TOMAHAWK")
        ),
        "MSI MAG B650 TOMAHAWK"
    );
    assert_eq!(
        board_name(some("Gigabyte"), some("Gigabyte B650 AORUS")),
        "Gigabyte B650 AORUS"
    );
    assert_eq!(
        board_name(some("To Be Filled By O.E.M."), some("X570 Taichi")),
        "X570 Taichi"
    );
    assert_eq!(board_name(some("Default string"), None), "");
    assert_eq!(board_name(None, None), "");
}

#[test]
fn windows_11_is_named_from_its_build() {
    assert_eq!(
        windows_name("Windows 10 Pro", Some("25H2"), Some(26_300), Some(1)),
        "Windows 11 Pro 25H2 (26300.1)"
    );
    assert_eq!(
        windows_name("Windows 10 Home", Some("22H2"), Some(19_045), None),
        "Windows 10 Home 22H2 (19045)"
    );
    assert_eq!(
        windows_name("Windows 10 Pro", None, None, None),
        "Windows 10 Pro"
    );
}

#[test]
fn rows_leave_out_what_could_not_be_read() {
    let info = SystemInfo {
        cpu: "CPU X".to_owned(),
        gpus: vec![
            GpuInfo {
                name: "GPU A".to_owned(),
                memory_bytes: 16 * 1_073_741_824,
            },
            GpuInfo {
                name: "GPU B".to_owned(),
                memory_bytes: 509_378_560,
            },
            GpuInfo {
                name: "GPU C".to_owned(),
                memory_bytes: 0,
            },
        ],
        installed_memory_bytes: 64 * 1_073_741_824,
        board: String::new(),
        windows: "Windows 11 Pro".to_owned(),
    };
    let values: Vec<String> = info
        .blocks()
        .into_iter()
        .map(|block| match block {
            FlyoutBlock::InfoRow { value, .. } => value,
            other => panic!("unexpected block {other:?}"),
        })
        .collect();
    assert_eq!(
        values,
        [
            "CPU X",
            "GPU A · 16 GB",
            "GPU B · 486 MB",
            "GPU C",
            "64 GB",
            "Windows 11 Pro"
        ]
    );
    assert_eq!(SystemInfo::default().blocks(), []);
}
