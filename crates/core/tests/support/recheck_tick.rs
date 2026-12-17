//! "No recheck was due" for the one-second file rechecks (D-7.12, D-23.6, D-7.27), proved with the
//! clock the checks read: `niji_legacy::recheck::now`, whole seconds of `time`. A check made in
//! second N is due in second N + 1 however little time has passed, so a short elapsed time proves
//! nothing; an attempt counts only when the clock reads the same value before the call that makes
//! the check and after the asserted lookup. An attempt that spans a second is run again.
//!
//! The first attempt always has a second forced inside its window (the `selftest` hook
//! `recheck::SKEW_NS`), so every run takes the retry path, and a guard that misses a passed second
//! hands the caller a fresh answer where it asserts a stale one.
//!
//! No `Instant` here: some callers turn the TSC off (`PR_TSC_SIGSEGV`), and the precise vDSO clocks
//! would fault. Elapsed time is only reported, from the coarse clock.
#![allow(clippy::expect_used, clippy::panic, dead_code)]

use core::cell::Cell;
use core::sync::atomic::Ordering::Relaxed;

use niji_boundary::sys::CSys;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::CLOCK_MONOTONIC_COARSE;
use niji_legacy::recheck;

/// Attempts before giving up: each one spans a second only when the host stalls at a boundary.
const ATTEMPTS: usize = 5;

/// The coarse monotonic clock in nanoseconds (no TSC read).
fn coarse_ns() -> i64 {
    let t = CSys.clock_gettime(CLOCK_MONOTONIC_COARSE).expect("CLOCK_MONOTONIC_COARSE");
    t.sec.saturating_mul(1_000_000_000).saturating_add(t.nsec)
}

/// One attempt's window on the recheck clock.
pub(crate) struct Window {
    start: Cell<Option<u64>>,
    opened: Cell<i64>,
    force: bool,
    marked: Cell<bool>,
}

impl Window {
    /// Starts the window: call it just before the call that makes the check.
    pub(crate) fn open(&self) {
        self.start.set(Some(recheck::now(&CSys)));
        self.opened.set(coarse_ns());
    }

    /// Between the check and the asserted lookups: on the first attempt the recheck clock moves on
    /// one interval here, so that attempt must be refused.
    pub(crate) fn inside(&self) {
        self.marked.set(true);
        if self.force {
            recheck::SKEW_NS.fetch_add(recheck::INTERVAL_NS, Relaxed);
        }
    }

    /// Whether the recheck clock reads the same second as at [`open`](Self::open).
    fn held(&self) -> bool {
        self.start.get() == Some(recheck::now(&CSys))
    }
}

/// Runs `round` until one attempt's window (from [`Window::open`] to the end of `round`) stays in
/// one second of the recheck clock, and returns that attempt's result for the caller to assert.
/// `round` gets the attempt number and sets its files up again each time.
pub(crate) fn in_one_second<T>(what: &str, mut round: impl FnMut(usize, &Window) -> T) -> T {
    let mut took = Vec::new();
    for attempt in 0..ATTEMPTS {
        let w = Window { start: Cell::new(None), opened: Cell::new(0), force: attempt == 0, marked: Cell::new(false) };
        let out = round(attempt, &w);
        assert!(w.start.get().is_some() && w.marked.get(), "{what}: the round must call open and inside");
        if w.held() {
            return out;
        }
        took.push(coarse_ns().saturating_sub(w.opened.get()) / 1_000_000);
    }
    panic!("{what}: no attempt stayed within one second of the recheck clock; windows took {took:?} ms");
}
