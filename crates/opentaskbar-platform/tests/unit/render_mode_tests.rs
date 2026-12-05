use super::*;

#[test]
fn preference_file_is_in_the_shared_folder() {
    assert_eq!(
        preference_path(),
        opentaskbar_core::paths::render_mode_path()
    );
    assert_eq!(preference_path().file_name().unwrap(), "render-mode.json");
    assert_eq!(
        preference_path().parent(),
        Some(opentaskbar_core::paths::shared_app_data_dir().as_path())
    );
}

#[test]
fn software_render_arg_is_recognized_case_insensitively() {
    let args = vec!["--settings".to_owned(), "--SOFTWARE-RENDER".to_owned()];
    assert!(software_arg_present(&args));
    assert!(!software_arg_present(&["--restore".to_owned()]));
    assert!(RenderPreference::Software.is_software());
    assert!(!RenderPreference::Auto.is_software());
}
