use super::*;

#[test]
fn frame_inside_a_module_is_module_relative() {
    assert_eq!(
        format_frame(Some(("OpenTaskbar.exe", 0x1_4000_0000)), 0x1_4000_1a2b),
        "OpenTaskbar.exe+0x1a2b"
    );
}

#[test]
fn frame_outside_any_module_keeps_the_raw_address() {
    assert_eq!(format_frame(None, 0xdead), "0xdead");
}

#[test]
fn trigger_text_quotes_the_event_and_its_age() {
    assert_eq!(
        trigger_text("dock lbutton_up 12,34", 250),
        "\"dock lbutton_up 12,34\" 250ms ago"
    );
}

#[test]
fn record_writes_without_panicking_on_a_live_session() {
    note_trigger("test trigger");
    record("test", "ms-settings:");
}
