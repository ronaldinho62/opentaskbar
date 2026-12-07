//! Seek coalescing policy for the media timeline.
//!
//! Scrubbing generates one pointer sample per `WM_MOUSEMOVE`; every WinRT seek is an
//! asynchronous round-trip that can take tens of milliseconds. Issuing one seek per
//! sample queues the provider behind stale targets and makes the timeline visibly lag
//! or rewind. [`SeekCoalescer`] keeps at most one operation in flight and collapses the
//! intermediate samples into a latest-wins pending target, so the provider only receives
//! the newest position the user picked while the UI (dragged position) stays authoritative.
//!
//! The struct is pure: it neither spawns threads nor touches WinRT. Callers inject the
//! current time and run the returned target on a worker.

use std::time::{Duration, Instant};

/// Minimum spacing between two dispatched seeks. A drag lasting longer than this still
/// streams roughly one seek per interval so a held, playing track moves while scrubbing,
/// while a flick produces a single leading seek plus the final release target.
pub const SEEK_INTERVAL: Duration = Duration::from_millis(66);

/// Targets closer than this to the last dispatched seek are redundant.
const SEEK_DEDUP_SECS: f64 = 0.25;

#[derive(Clone, Debug, Default)]
pub struct SeekCoalescer {
    /// `true` while a worker is running the target returned by [`Self::request`].
    in_flight: bool,
    /// Latest target requested while a worker was busy (latest wins).
    pending: Option<f64>,
    /// When the current dispatch started; a stuck worker cannot wedge later seeks because
    /// the caller completes it after a bounded wait.
    dispatched_at: Option<Instant>,
    last_target: Option<f64>,
}

impl SeekCoalescer {
    /// Records `target`. Returns `Some(target)` when the caller must dispatch a seek now,
    /// otherwise the target is retained (or deduplicated) until the worker completes.
    pub fn request(&mut self, target: f64, now: Instant) -> Option<f64> {
        if !target.is_finite() || target < 0.0 {
            return None;
        }
        if self.in_flight {
            self.pending = Some(target);
            return None;
        }
        self.pending = None;
        if let Some(last) = self.last_target
            && let Some(sent_at) = self.dispatched_at
            && (target - last).abs() < SEEK_DEDUP_SECS
            && now.saturating_duration_since(sent_at) < SEEK_INTERVAL
        {
            return None;
        }
        self.start(target, now)
    }

    /// Marks the in-flight seek finished. Returns the next target to dispatch when one
    /// accumulated while the worker ran.
    pub fn complete(&mut self, now: Instant) -> Option<f64> {
        self.in_flight = false;
        let next = self.pending.take()?;
        if self
            .last_target
            .is_some_and(|last| (next - last).abs() < SEEK_DEDUP_SECS)
        {
            return None;
        }
        self.start(next, now)
    }

    pub fn in_flight(&self) -> bool {
        self.in_flight
    }

    /// Dispatched target unchanged for longer than [`SEEK_INTERVAL`] is ready to be completed;
    /// the caller runs the returned pending target (if any) instead of waiting on the worker.
    pub fn stalled(&self, now: Instant) -> bool {
        self.in_flight
            && self
                .dispatched_at
                .is_some_and(|at| now.saturating_duration_since(at) >= SEEK_INTERVAL)
    }

    /// Clears pending and in-flight coalescing state on track or player switches so a leftover
    /// scrub target from Track A can never be dispatched onto Track B.
    pub fn reset(&mut self) {
        self.in_flight = false;
        self.pending = None;
        self.dispatched_at = None;
        self.last_target = None;
    }

    fn start(&mut self, target: f64, now: Instant) -> Option<f64> {
        self.in_flight = true;
        self.dispatched_at = Some(now);
        self.last_target = Some(target);
        Some(target)
    }
}
