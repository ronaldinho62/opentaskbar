use super::*;

fn load(engine: &str, kind: &str, percent: f64) -> EngineLoad {
    EngineLoad {
        engine: engine.to_owned(),
        kind: kind.to_owned(),
        percent,
    }
}

#[test]
fn gpu_power_follows_shader_load() {
    let nvidia = "0x00000000_0x00014594";
    let counters = UsageCounters {
        gpu_percent: HashMap::new(),
        engines: HashMap::from([
            (
                1,
                vec![
                    load("0x00000000_0x00014594_phys_0_eng_0", "3D", 30.0),
                    load("0x00000000_0x00014594_phys_0_eng_6", "VideoEncode", 10.0),
                ],
            ),
            (
                2,
                vec![load("0x00000000_0x00014594_phys_0_eng_0", "3D", 20.0)],
            ),
            // Same engine index, but on the integrated GPU the NVIDIA meter does not cover.
            (
                3,
                vec![load("0x00000000_0x00017979_phys_0_eng_0", "3D", 90.0)],
            ),
        ]),
        gpu_memory: HashMap::from([(1, 100.0), (2, 50.0)]),
        cpu_watts: None,
        gpu_power: Some((200.0, vec![nvidia.to_owned()])),
    };
    assert!((counters.gpu_bytes(&[1, 2, 9]) - 150.0).abs() < 0.001);
    // Half loaded: half the board power belongs to the applications.
    assert!((counters.gpu_watts(&[1]) - 60.0).abs() < 0.001);
    assert!(counters.gpu_watts(&[3]).abs() < 0.001);
    assert!(UsageCounters::default().gpu_watts(&[1]).abs() < 0.001);
}

#[test]
fn gpu_instances_split_into_pid_and_adapter() {
    assert_eq!(
        split_gpu_instance("pid_1234_luid_0x0_0x1_phys_0"),
        Some((1234, "0x0_0x1_phys_0"))
    );
    assert_eq!(split_gpu_instance("luid_0x0_0x1_phys_0"), None);
    assert_eq!(split_gpu_instance("pid_x_luid_0x0"), None);
}

#[test]
fn cpu_power_prefers_core_meters_over_the_package() {
    let reading = |name: &str, milliwatts: f64| (name.to_owned(), milliwatts);
    let package = reading("RAPL_Package0_PKG", 107_000.0);
    assert_eq!(
        cpu_core_watts(&[
            package.clone(),
            reading("RAPL_Package0_Core0_CORE", 4_000.0),
            reading("RAPL_Package0_Core1_CORE", 3_000.0),
        ]),
        Some(7.0)
    );
    assert_eq!(
        cpu_core_watts(&[package.clone(), reading("RAPL_Package0_PP0", 60_000.0)]),
        Some(60.0)
    );
    assert_eq!(cpu_core_watts(&[package]), Some(107.0));
    assert_eq!(cpu_core_watts(&[]), None);
}

#[test]
fn process_list_parsing_rejects_truncated_entries() {
    assert_eq!(parse_process_list(&[], 0), []);
    assert_eq!(parse_process_list(&[0u8; 100], 0), []);
}

#[test]
fn process_list_contains_this_process() {
    let pid = std::process::id();
    let this = list_processes()
        .into_iter()
        .find(|process| process.pid == pid)
        .expect("the test process is running");
    let path = process_image_path(pid).expect("own image path");
    assert_eq!(this.name, process_name_from_path(&path));
    assert!(this.bytes > 0);
}
