//! Thin executable wrapper for `OpenTaskBar`.
//!
//! Application modules, startup wiring, and unit tests live in the
//! `opentaskbar_app` library crate (`src/lib.rs`) so `rustc` compiles the app
//! body as a cacheable `rlib` and only this wrapper invokes the linker.
#![cfg_attr(windows, windows_subsystem = "windows")]
// Two `syn` majors come from third-party build/proc-macro dependencies; the
// workspace dependency versions are outside this crate's control.
#![allow(clippy::multiple_crate_versions)]

fn main() {
    opentaskbar_app::run();
}
