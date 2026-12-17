//! How often a kept file is checked against the file system (owner ruling 2026-10-05; D-7.12,
//! D-23.6, D-7.27): at most once per clock second per file, timed with `time` (the vDSO's: one
//! load from the kernel's time page, no TSC, no system call), so a replaced file is seen up to one
//! second late. No watch of any kind. The first use in a process always checks (the file is read
//! then), and the callers check at once, whatever the time, after the explicit resets and setting
//! changes the ruling lists (`tzset`, `setlocale`, a changed `textdomain`, `bindtextdomain` or
//! `bind_textdomain_codeset` value (not the same value again: owner ruling 2026-10-23, #1056), a
//! changed `TZ` (not `LANGUAGE`: owner ruling 2026-10-07, D-7.12), the invalidate calls). The time
//! of the last check is one atomic word kept with the file's record; reading and writing it takes
//! no lock.

use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

use niji_kernel::sys::Sys;

/// The shortest time between two checks of one file (nanoseconds).
pub const INTERVAL_NS: u64 = 1_000_000_000;

/// The clock in nanoseconds, never 0 (0 marks "never checked"): `time`'s seconds, the gates'
/// resolution. A clock set back makes every check due ([`due`]); one set forward checks early.
pub fn now<S: Sys>(sys: &S) -> u64 {
    let ns = u64::try_from(sys.time().unwrap_or_default()).unwrap_or(0).saturating_mul(INTERVAL_NS);
    #[cfg(feature = "selftest")]
    let ns = ns.saturating_add(SKEW_NS.load(Relaxed));
    ns.max(1)
}

/// Test hook (`selftest` builds only, never a product): nanoseconds added to [`now`], so a test
/// passes the interval without sleeping.
#[cfg(feature = "selftest")]
pub static SKEW_NS: AtomicU64 = AtomicU64::new(0);

/// Whether a file last checked at `last` (0: never) is due for a check at `now`.
pub fn due(last: u64, now: u64) -> bool {
    last == 0 || now.saturating_sub(last) >= INTERVAL_NS || now < last
}


/// The last check of one file.
#[derive(Debug, Default)]
pub struct LastCheck(AtomicU64);

impl LastCheck {
    /// Never checked.
    pub const fn new() -> Self {
        LastCheck(AtomicU64::new(0))
    }

    /// Whether a check is due at `now`.
    pub fn due(&self, now: u64) -> bool {
        due(self.0.load(Relaxed), now)
    }

    /// A check was made at `now`.
    pub fn checked(&self, now: u64) {
        self.0.store(now, Relaxed);
    }

    /// Forget the last check: the next use checks (an explicit reset).
    pub fn forget(&self) {
        self.0.store(0, Relaxed);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]
mod tests {
    use super::*;

    #[test]
    fn once_per_interval() {
        assert!(due(0, 5));
        assert!(!due(10, 10));
        assert!(!due(10, 10 + INTERVAL_NS - 1));
        assert!(due(10, 10 + INTERVAL_NS));
        // A clock that went backwards (a value from another process image) checks.
        assert!(due(10 + INTERVAL_NS, 10));
        let c = LastCheck::new();
        assert!(c.due(1));
        c.checked(1);
        assert!(!c.due(2));
        c.forget();
        assert!(c.due(2));
    }
}
