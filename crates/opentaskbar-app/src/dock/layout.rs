//! Pure dock geometry, ordering and interaction policy (`DockMetrics`,
//! `DockFisheyeLayout`, `DockItemOrdering`, `MainWindow.Orientation` parity).
//!
//! Everything in this module is side-effect free so it can be unit tested without a
//! desktop session. The Win32/DirectComposition code in `dock/mod.rs` consumes these
//! helpers; no Windows API calls happen here.
//!
//! Pure policies shared by the dock message loop, the Dynamic Island and the
//! preview/picker helpers. Some helpers remain available for renderers that
//! live in other modules even when only a subset is used by the current host.
use std::time::{Duration, Instant};

use opentaskbar_core::settings::{
    AutoHideMode, DockContentAlignment, DockEdge, DockPosition, DockSettings, DockSize,
    SecondaryAppScope, StartButtonPlacement,
};

use crate::platform::win32::MonitorInfo;

mod geometry;
mod helpers;
mod policy;
mod sizing;

pub use self::geometry::*;
pub use self::helpers::*;
pub use self::policy::*;
pub use self::sizing::*;
#[cfg(test)]
mod tests;
