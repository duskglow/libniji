//! A minimal spin lock for the contract-visible global states of this crate (`rand`, `random`,
//! `drand48`). Critical sections are a few dozen instructions with no system calls, so
//! spinning is adequate; phase 3's `rt::sync` primitives will replace it.

use core::sync::atomic::{AtomicBool, Ordering};

/// A spin lock that protects atomics-only state (S9: no data outside atomics), in lock group `G`
/// (`niji_rt::sync::group`; 0: none): a `fork` child frees a grouped one only once the process
/// took it (D-22.38). The group is part of the type: a lock of no group carries no mark code.
pub struct SpinLock<const G: u32 = 0> {
    held: AtomicBool,
}

/// Holds the lock until dropped.
pub struct Guard<'a, const G: u32 = 0>(&'a SpinLock<G>);

impl<const G: u32> SpinLock<G> {
    /// Unlocked.
    pub const fn new() -> SpinLock<G> {
        SpinLock { held: AtomicBool::new(false) }
    }

    /// The lock group bit (0: none).
    pub const fn group(&self) -> u32 {
        G
    }

    /// Acquire.
    pub fn lock(&self) -> Guard<'_, G> {
        niji_rt::sync::mark_group(G);
        while self.held.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            core::hint::spin_loop();
        }
        Guard(self)
    }

    /// Make the lock free whoever held it: in a `fork` child, for a holder that does not exist
    /// there. A free lock is left unwritten (its page stays shared with the parent, D-18.8).
    pub fn reset(&self) {
        if self.held.load(Ordering::Relaxed) {
            self.held.store(false, Ordering::Release);
        }
    }

    /// [`SpinLock::reset`] if `used` (`niji_rt::sync::groups_used`) has `G`'s bit, or `G` is 0;
    /// otherwise the lock is not read.
    pub fn reset_if_used(&self, used: u32) {
        if G == 0 || used & G != 0 {
            self.reset();
        }
    }

    /// The lock is held (by any thread).
    pub fn is_locked(&self) -> bool {
        self.held.load(Ordering::Relaxed)
    }
}

impl<const G: u32> Default for SpinLock<G> {
    fn default() -> Self {
        SpinLock::new()
    }
}

impl<const G: u32> Drop for Guard<'_, G> {
    fn drop(&mut self) {
        self.0.held.store(false, Ordering::Release);
    }
}
