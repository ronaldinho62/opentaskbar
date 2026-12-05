use super::*;

#[test]
fn volume_is_clamped_to_unit_range() {
    assert_eq!(clamp_unit(-0.25), 0.0);
    assert_eq!(clamp_unit(0.37), 0.37);
    assert_eq!(clamp_unit(2.5), 1.0);
    assert_eq!(clamp_unit(f32::NAN), 0.0);
    assert_eq!(clamp_unit(f32::INFINITY), 0.0);
}

#[test]
fn session_id_round_trips() {
    let id = session_id(4242, "chrome");
    assert_eq!(id, "4242:chrome");
    assert_eq!(parse_session_id(&id), Some((4242, "chrome")));
    assert_eq!(parse_session_id("4242:"), None);
    assert_eq!(parse_session_id("not-a-pid:chrome"), None);
    assert_eq!(parse_session_id("no-separator"), None);
}

#[test]
fn exe_stem_strips_path_and_extension() {
    assert_eq!(exe_stem(r"C:\Program Files\App\chrome.EXE"), "chrome");
    assert_eq!(exe_stem("app"), "app");
}
