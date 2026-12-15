use std::time::{Duration, Instant};

use super::*;

fn named(pid: u32) -> AppIdentity {
    let name = match pid {
        1 | 2 => "Browser",
        3 => "browser",
        4 => "Torrent",
        _ => "Other",
    };
    AppIdentity {
        name: name.to_owned(),
        exe_path: Some(format!(r"C:\Apps\{name}.exe")),
    }
}

fn at(start: Instant, seconds: u64) -> Instant {
    start + Duration::from_secs(seconds)
}

fn row(name: &str, received: f64, sent: f64) -> AppTrafficRow {
    AppTrafficRow {
        name: name.to_owned(),
        exe_path: Some(format!(r"C:\Apps\{name}.exe")),
        received,
        sent,
    }
}

#[test]
fn the_first_sample_is_only_a_baseline() {
    let start = Instant::now();
    let mut tracker = AppTrafficTracker::default();
    tracker.update(start, &[(4, 1_000_000, 5_000)], named);
    assert_eq!(tracker.rows(TrafficWindow::Now, 5), []);
    assert_eq!(tracker.rows(TrafficWindow::LastHour, 5), []);
    assert_eq!(tracker.active_count(), 0);
}

#[test]
fn rates_are_the_counter_growth_per_second() {
    let start = Instant::now();
    let mut tracker = AppTrafficTracker::default();
    tracker.update(start, &[(4, 1_000, 100)], named);
    tracker.update(at(start, 2), &[(4, 5_000, 300)], named);
    assert_eq!(
        tracker.rows(TrafficWindow::Now, 5),
        [row("Torrent", 2_000.0, 100.0)]
    );
    assert_eq!(
        tracker.rows(TrafficWindow::LastHour, 5),
        [row("Torrent", 4_000.0, 200.0)]
    );
    assert_eq!(tracker.active_count(), 1);
}

#[test]
fn processes_of_one_executable_count_as_one_application() {
    let start = Instant::now();
    let mut tracker = AppTrafficTracker::default();
    tracker.update(start, &[(1, 0, 0), (2, 0, 0)], named);
    // Pid 3 starts after the baseline: all of its traffic is new.
    tracker.update(at(start, 1), &[(1, 100, 0), (2, 50, 10), (3, 25, 0)], named);
    assert_eq!(
        tracker.rows(TrafficWindow::Now, 5),
        [row("Browser", 175.0, 10.0)]
    );
}

#[test]
fn a_counter_that_went_down_counts_in_full() {
    let start = Instant::now();
    let mut tracker = AppTrafficTracker::default();
    tracker.update(start, &[(4, 10_000, 0)], named);
    tracker.update(at(start, 1), &[(4, 300, 0)], named);
    assert_eq!(
        tracker.rows(TrafficWindow::Now, 5),
        [row("Torrent", 300.0, 0.0)]
    );
}

#[test]
fn an_idle_application_drops_out_of_now_but_stays_in_the_hour() {
    let start = Instant::now();
    let mut tracker = AppTrafficTracker::default();
    tracker.update(start, &[(4, 0, 0)], named);
    tracker.update(at(start, 1), &[(4, 600, 0)], named);
    tracker.update(at(start, 2), &[(4, 600, 0)], named);
    assert_eq!(tracker.rows(TrafficWindow::Now, 5), []);
    assert_eq!(
        tracker.rows(TrafficWindow::LastHour, 5),
        [row("Torrent", 600.0, 0.0)]
    );
    // After the process exits its traffic stays until it leaves the hour.
    tracker.update(at(start, 30 * 60), &[], named);
    assert_eq!(
        tracker.rows(TrafficWindow::LastHour, 5),
        [row("Torrent", 600.0, 0.0)]
    );
    tracker.update(at(start, 61 * 60), &[], named);
    assert_eq!(tracker.rows(TrafficWindow::LastHour, 5), []);
}

#[test]
fn the_hour_keeps_only_the_latest_sixty_minutes() {
    let start = Instant::now();
    let mut tracker = AppTrafficTracker::default();
    tracker.update(start, &[(4, 0, 0)], named);
    tracker.update(at(start, 10), &[(4, 100, 0)], named);
    tracker.update(at(start, 59 * 60), &[(4, 300, 0)], named);
    assert_eq!(
        tracker.rows(TrafficWindow::LastHour, 5),
        [row("Torrent", 300.0, 0.0)]
    );
    tracker.update(at(start, 60 * 60), &[(4, 300, 0)], named);
    assert_eq!(
        tracker.rows(TrafficWindow::LastHour, 5),
        [row("Torrent", 200.0, 0.0)]
    );
}

#[test]
fn rows_are_busiest_first_and_limited() {
    let start = Instant::now();
    let mut tracker = AppTrafficTracker::default();
    tracker.update(start, &[(1, 0, 0), (4, 0, 0), (9, 0, 0)], named);
    tracker.update(at(start, 1), &[(1, 10, 0), (4, 500, 0), (9, 10, 0)], named);
    let rows = tracker.rows(TrafficWindow::Now, 2);
    assert_eq!(
        rows,
        [row("Torrent", 500.0, 0.0), row("Browser", 10.0, 0.0)]
    );
}

#[test]
fn process_names_drop_folders_and_the_exe_extension() {
    assert_eq!(
        process_name_from_path(r"C:\Program Files\App\Brave.exe"),
        "Brave"
    );
    assert_eq!(process_name_from_path("C:/tools/CURL.EXE"), "CURL");
    assert_eq!(process_name_from_path("svchost"), "svchost");
}

fn process(pid: u32, name: &str, cpu_time: u64) -> ProcessSample {
    ProcessSample {
        pid,
        created: 1,
        name: name.to_owned(),
        bytes: u64::from(pid) * 10,
        cpu_time,
    }
}

#[test]
fn apps_merge_their_processes_and_rank_by_value() {
    let processes = [
        process(1, "Brave", 0),
        process(2, "Code", 0),
        process(3, "Brave", 0),
        process(5, "Idle", 0),
    ];
    let bytes = |members: &[&ProcessSample]| -> f64 {
        members
            .iter()
            .filter(|p| p.name != "Idle")
            .map(|p| p.bytes as f64)
            .sum()
    };
    let ranked = rank_apps(&processes, 5, 1.0, bytes);
    assert_eq!(ranked.len(), 2);
    assert_eq!((ranked[0].name.as_str(), ranked[0].value), ("Brave", 40.0));
    assert_eq!(ranked[0].pids, [1, 3]);
    assert_eq!(ranked[1].name, "Code");
    assert_eq!(rank_apps(&processes, 1, 1.0, bytes).len(), 1);
}

#[test]
fn cpu_time_survives_exits_new_processes_and_pid_reuse() {
    // Pid 2 exited since; pid 3 was reused by a process created later.
    let previous = HashMap::from([((1, 1), 1_000), ((2, 1), 900), ((3, 0), 700)]);
    let current = [
        process(1, "Brave", 1_400),
        process(3, "Brave", 100),
        process(4, "New", 50),
    ];
    let time = cpu_time_since(&previous, &current);
    assert_eq!(time, HashMap::from([(1, 400), (3, 100), (4, 50)]));

    let cpu = CpuUsage {
        time,
        capacity: 2_000.0,
    };
    assert!((cpu.percent(&[1, 3]) - 25.0).abs() < 0.001);
    assert!((cpu.watts(&[1, 3], 55.0) - 50.0).abs() < 0.001);
}

fn load(engine: &str, kind: &str, percent: f64) -> EngineLoad {
    EngineLoad {
        engine: engine.to_owned(),
        kind: kind.to_owned(),
        percent,
    }
}

#[test]
fn gpu_load_is_the_busiest_engine_and_power_follows_shader_load() {
    let nvidia = "0x00000000_0x00014594";
    let counters = UsageCounters {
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
    assert!((counters.gpu_percent(&[1, 2]) - 50.0).abs() < 0.001);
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
    let this = sample_processes()
        .into_iter()
        .find(|process| process.pid == pid)
        .expect("the test process is running");
    let path = process_image_path(pid).expect("own image path");
    assert_eq!(this.name, process_name_from_path(&path));
    assert!(this.bytes > 0);
}

/// Prints live readings to compare with Task Manager and nvidia-smi.
#[test]
#[ignore = "manual check against live hardware"]
fn print_live_usage() {
    let mut sampler = UsageSampler::default();
    sampler.open_counters();
    sampler.sweep();
    std::thread::sleep(Duration::from_secs(2));
    let started = Instant::now();
    let sweep = sampler.sweep();
    println!("sweep {:?}", started.elapsed());
    let counters = sampler.read_counters();
    println!("sweep + counters {:?}", started.elapsed());
    let cpu = sweep.cpu.expect("second sweep");
    let pids = |members: &[&ProcessSample]| members.iter().map(|p| p.pid).collect::<Vec<_>>();
    let print = |title: &str, value: &dyn Fn(&[u32]) -> f64| {
        println!("{title}");
        for app in rank_apps(&sweep.processes, 6, 0.01, |m| value(&pids(m))) {
            println!("  {:28} {:.2}", app.name, app.value);
        }
    };
    println!("{:?} {:?}", counters.cpu_watts, counters.gpu_power);
    print("CPU %", &|pids| cpu.percent(pids));
    print("CPU W", &|pids| {
        cpu.watts(pids, counters.cpu_watts.unwrap_or(0.0))
    });
    print("GPU %", &|pids| counters.gpu_percent(pids));
    print("GPU W", &|pids| counters.gpu_watts(pids));
    print("VRAM MB", &|pids| counters.gpu_bytes(pids) / 1_048_576.0);
}
