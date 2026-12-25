use super::*;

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
