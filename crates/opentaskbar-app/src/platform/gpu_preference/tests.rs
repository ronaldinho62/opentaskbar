// Legacy lint debt in this module; new code must satisfy the workspace lints.
#![allow(clippy::ref_as_ptr)]
// Legacy Win32/DirectComposition/GPUI FFI glue; new unsafe blocks must carry SAFETY comments.
#![allow(clippy::borrow_as_ptr)]
use super::*;

#[test]
fn exports_are_data_words_requesting_the_integrated_gpu() {
    let nvidia: u32 = NvOptimusEnablement;
    let amd: i32 = AmdPowerXpressRequestHighPerformance;
    assert_eq!(nvidia, 0);
    assert_eq!(amd, 0);
    // Their addresses must be readable data, not executable function stubs.
    assert_ne!(&NvOptimusEnablement as *const u32, std::ptr::null());
    assert_ne!(
        &AmdPowerXpressRequestHighPerformance as *const i32,
        std::ptr::null()
    );
}
