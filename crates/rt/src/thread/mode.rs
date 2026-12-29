//! The thread mode as a type (D-22.38).
//!
//! While the process certainly has one thread, a lock that only serialises threads needs no
//! LOCK-prefixed instruction, and neither does a counter only that thread changes. The mode is
//! one private byte, owned here: set when the runtime takes the initial thread of a process it
//! started (so it creates every thread), cleared for good before the first thread or task that
//! shares the memory is created (`pthread_create`, `clone` with `CLONE_VM`). A fork child keeps
//! its parent's value: the child of a threaded parent stays shared, though it has one thread
//! (D-22.38: its inherited lock words may be held for threads that do not exist there, and the
//! plain forms' proof is that no other thread ever existed). Nothing outside this module reads
//! the byte (the `mode-reads` static check); `__libc_single_threaded` is the programs' variable,
//! kept for them and never read for a lock choice.
//!
//! Code that depends on the mode takes it as a type parameter `M: Mode`, read once at its entry
//! ([`now`], [`crate::with_mode`]) and carried down: [`Alone`] or [`Shared`], both zero-sized, so
//! each path compiles to its own form and nothing is tested in between. Holding an [`Alone`] is
//! the proof: in library code only [`now`] makes one (the `mode-reads` static check rejects
//! [`Alone::assume`] in every library file but this one, with no baseline); a test may assume
//! one for an object only its own thread touches. A [`Lock`], and the plain forms of
//! [`RawMutex`] under it, are taken only through a `Mode`, never a `bool` (the same check
//! rejects a `bool` named for the mode the same way), so a lock site cannot forget to choose
//! and cannot choose the plain form without an `Alone`. [`Shared`] is always correct (the atomic forms),
//! [`Alone`] only where no thread can be created between the read and the last use; the holder
//! of an `Alone` must not call anything that can create a thread (a program's callback, a
//! cookie function).

use core::sync::atomic::Ordering::{self, Relaxed, Release};
use core::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, AtomicUsize};

use niji_kernel::sys::Sys;

use crate::futex::Scope;
use crate::sync::RawMutex;

niji_kernel::phase! { startup(thread), zeroed;
    /// The mode byte (see the module text): [`UNSTARTED`], [`ONE`] while the process certainly has
    /// one thread, [`LEFT`] for good once a thread or a memory-sharing task was created. One byte, so
    /// start-up touches one object.
    static ALONE: AtomicU8 = AtomicU8::new(UNSTARTED);
}
/// The runtime has not taken the initial thread (or never will: another C library started the process).
const UNSTARTED: u8 = 0;
/// The process certainly has one thread.
const ONE: u8 = 1;
/// A thread or a memory-sharing task was created: [`start`] must not turn the mode alone (a
/// constructor may create one before the runtime takes the thread).
const LEFT: u8 = 2;

/// The runtime took the initial thread of a process it started (so it creates every thread):
/// alone unless [`leave`] already ran. Called once, by that thread.
pub fn start() {
    if ALONE.load(Relaxed) == UNSTARTED {
        ALONE.store(ONE, Release);
    }
}

/// A thread or a task sharing the memory is about to exist: every later read is [`Shared`],
/// for good. Called before the system call that creates it (a failed creation leaves the
/// mode shared, which only costs speed).
pub fn leave() {
    ALONE.store(LEFT, Release);
}

/// The mode now: read once at an entry, then carried as a type.
#[inline(always)]
pub fn now() -> Now {
    if ALONE.load(Relaxed) == ONE { Now::Alone(Alone { _proof: () }) } else { Now::Shared(Shared) }
}

/// [`now`]'s answer.
#[derive(Clone, Copy, Debug)]
pub enum Now {
    /// The process certainly has one thread.
    Alone(Alone),
    /// Other threads may exist.
    Shared(Shared),
}

/// `$body` with `$m` bound to the mode now ([`Alone`] or [`Shared`]): the body is compiled once
/// per mode, and the mode is read once.
#[macro_export]
macro_rules! with_mode {
    ($m:ident => $body:expr) => {
        match $crate::thread::mode::now() {
            $crate::thread::mode::Now::Alone($m) => $body,
            $crate::thread::mode::Now::Shared($m) => $body,
        }
    };
}

mod sealed {
    pub trait Sealed {}
}

/// The process's only thread: plain loads and stores. Made only by [`now`] in the library
/// sources (the `mode-reads` static check); a test may assume it for an object only its own
/// thread touches ([`Alone::assume`]).
#[derive(Clone, Copy, Debug)]
pub struct Alone {
    _proof: (),
}

impl Alone {
    /// The plain forms, asserted by a test for objects only the calling thread touches. Library
    /// sources never call this (the `mode-reads` static check): they take the mode from [`now`].
    #[doc(hidden)]
    #[inline(always)]
    pub const fn assume() -> Alone {
        Alone { _proof: () }
    }
}

/// Other threads may exist: the atomic forms. Always correct.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shared;

/// A thread mode carried as a type: [`Alone`] or [`Shared`].
pub trait Mode: Copy + sealed::Sealed {
    /// Whether this is [`Alone`] (a constant: each path folds its branches away).
    const ALONE: bool;

    /// `a += v`, returning the old value: `fetch_add` with `o`, or a plain load and store alone.
    #[inline(always)]
    fn add<A: Atom>(self, a: &A, v: A::V, o: Ordering) -> A::V {
        if Self::ALONE { a.plain(|x| A::wadd(x, v)) } else { a.fetch_add(v, o) }
    }
    /// `a -= v`, returning the old value.
    #[inline(always)]
    fn sub<A: Atom>(self, a: &A, v: A::V, o: Ordering) -> A::V {
        if Self::ALONE { a.plain(|x| A::wsub(x, v)) } else { a.fetch_sub(v, o) }
    }
    /// `a |= v`, returning the old value.
    #[inline(always)]
    fn or<A: Atom>(self, a: &A, v: A::V, o: Ordering) -> A::V {
        if Self::ALONE { a.plain(|x| A::bor(x, v)) } else { a.fetch_or(v, o) }
    }
    /// `a &= v`, returning the old value.
    #[inline(always)]
    fn and<A: Atom>(self, a: &A, v: A::V, o: Ordering) -> A::V {
        if Self::ALONE { a.plain(|x| A::band(x, v)) } else { a.fetch_and(v, o) }
    }
    /// `a = max(a, v)`, returning the old value.
    #[inline(always)]
    fn max<A: Atom>(self, a: &A, v: A::V, o: Ordering) -> A::V {
        if Self::ALONE { a.plain(|x| A::vmax(x, v)) } else { a.fetch_max(v, o) }
    }
}

impl sealed::Sealed for Alone {}
impl sealed::Sealed for Shared {}
impl Mode for Alone {
    const ALONE: bool = true;
}
impl Mode for Shared {
    const ALONE: bool = false;
}

/// Where a path gets its mode: [`Live`] reads the byte at the point of use (a hot path whose
/// earlier tests may leave first, so reading at its entry would cost every call), [`Alone`] and
/// [`Shared`] are the mode itself.
pub trait Source: Copy + sealed::Sealed {
    /// The mode, as [`now`] gives it.
    fn get(self) -> Now;
}

/// The mode read where it is used ([`Source`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct Live;

impl sealed::Sealed for Live {}

impl Source for Live {
    #[inline(always)]
    fn get(self) -> Now {
        now()
    }
}

impl Source for Alone {
    #[inline(always)]
    fn get(self) -> Now {
        Now::Alone(self)
    }
}

impl Source for Shared {
    #[inline(always)]
    fn get(self) -> Now {
        Now::Shared(self)
    }
}

// Shared is always the atomic form: a plain form there would race once a thread exists.
const _: () = assert!(Alone::ALONE && !Shared::ALONE);

/// The atomic integers [`Mode`]'s read-modify-write helpers work on.
pub trait Atom {
    /// The value type.
    type V: Copy;
    /// Replace the value by `f(old)` with a plain (relaxed) load and store; the old value.
    fn plain(&self, f: impl FnOnce(Self::V) -> Self::V) -> Self::V;
    /// Atomically or plainly increment by `v` according to thread mode.
    fn fetch_add(&self, v: Self::V, o: Ordering) -> Self::V;
    /// Atomically or plainly decrement by `v` according to thread mode.
    fn fetch_sub(&self, v: Self::V, o: Ordering) -> Self::V;
    /// `fetch_or`.
    fn fetch_or(&self, v: Self::V, o: Ordering) -> Self::V;
    /// `fetch_and`.
    fn fetch_and(&self, v: Self::V, o: Ordering) -> Self::V;
    /// Atomically or plainly raise to at least `v` according to thread mode.
    fn fetch_max(&self, v: Self::V, o: Ordering) -> Self::V;
    /// Wrapping sum (the atomic forms wrap too).
    fn wadd(a: Self::V, b: Self::V) -> Self::V;
    /// Wrapping difference.
    fn wsub(a: Self::V, b: Self::V) -> Self::V;
    /// Bitwise or.
    fn bor(a: Self::V, b: Self::V) -> Self::V;
    /// Bitwise and.
    fn band(a: Self::V, b: Self::V) -> Self::V;
    /// The larger.
    fn vmax(a: Self::V, b: Self::V) -> Self::V;
}

macro_rules! atom {
    ($a:ty, $v:ty) => {
        impl Atom for $a {
            type V = $v;
            #[inline(always)]
            fn plain(&self, f: impl FnOnce($v) -> $v) -> $v {
                let old = self.load(Relaxed);
                self.store(f(old), Relaxed);
                old
            }
            #[inline(always)]
            fn fetch_add(&self, v: $v, o: Ordering) -> $v {
                <$a>::fetch_add(self, v, o)
            }
            #[inline(always)]
            fn fetch_sub(&self, v: $v, o: Ordering) -> $v {
                <$a>::fetch_sub(self, v, o)
            }
            #[inline(always)]
            fn fetch_or(&self, v: $v, o: Ordering) -> $v {
                <$a>::fetch_or(self, v, o)
            }
            #[inline(always)]
            fn fetch_and(&self, v: $v, o: Ordering) -> $v {
                <$a>::fetch_and(self, v, o)
            }
            #[inline(always)]
            fn fetch_max(&self, v: $v, o: Ordering) -> $v {
                <$a>::fetch_max(self, v, o)
            }
            #[inline(always)]
            fn wadd(a: $v, b: $v) -> $v {
                a.wrapping_add(b)
            }
            #[inline(always)]
            fn wsub(a: $v, b: $v) -> $v {
                a.wrapping_sub(b)
            }
            #[inline(always)]
            fn bor(a: $v, b: $v) -> $v {
                a | b
            }
            #[inline(always)]
            fn band(a: $v, b: $v) -> $v {
                a & b
            }
            #[inline(always)]
            fn vmax(a: $v, b: $v) -> $v {
                a.max(b)
            }
        }
    };
}
atom!(AtomicUsize, usize);
atom!(AtomicU64, u64);
atom!(AtomicU32, u32);

/// A private futex mutex taken only through a [`Mode`]: alone, a plain load and store each way
/// ([`RawMutex::lock_raw_mode`]); shared, the atomic forms. Either form may release a lock the
/// other took (the word is the same), so a lock taken before the mode turned shared is released
/// correctly after.
#[derive(Debug, Default)]
pub struct Lock {
    m: RawMutex,
}

/// Holds a [`Lock`] until dropped, released in the mode it was taken in.
pub struct Guard<'a, M: Mode, S: Sys> {
    l: &'a Lock,
    sys: &'a S,
    m: M,
}

impl Lock {
    /// Unlocked.
    pub const fn new() -> Lock {
        Lock { m: RawMutex::new() }
    }

    /// Take the lock in mode `m` until the guard drops.
    #[inline(always)]
    pub fn lock<'a, M: Mode, S: Sys>(&'a self, m: M, sys: &'a S) -> Guard<'a, M, S> {
        self.m.lock_raw_mode(m, sys, Scope::Private);
        Guard { l: self, sys, m }
    }

    /// Take the lock with no guard (`fork`'s every-lock sweep); [`Lock::unlock`] releases it.
    #[inline]
    pub fn lock_raw<M: Mode, S: Sys>(&self, m: M, sys: &S) {
        self.m.lock_raw_mode(m, sys, Scope::Private);
    }

    /// Release a lock taken with [`Lock::lock_raw`].
    #[inline]
    pub fn unlock<M: Mode, S: Sys>(&self, m: M, sys: &S) {
        self.m.unlock_mode(m, sys, Scope::Private);
    }

    /// Free again whoever held it (a `fork` child).
    pub fn reset(&self) {
        self.m.reset();
    }
}

impl<M: Mode, S: Sys> Drop for Guard<'_, M, S> {
    #[inline(always)]
    fn drop(&mut self) {
        self.l.m.unlock_mode(self.m, self.sys, Scope::Private);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_the_runtime_did_not_start_is_shared() {
        // no spec clause (D-22.38); the test harness started this process, so the mode never
        // turned alone: every read is Shared.
        assert!(matches!(now(), Now::Shared(_)));
    }

    #[test]
    fn start_after_a_thread_was_created_stays_shared() {
        // no spec clause (D-22.38): a thread created before the runtime takes the initial
        // thread (a constructor's) keeps the mode shared; `start` cannot turn it alone again.
        leave();
        start();
        assert!(matches!(now(), Now::Shared(_)));
    }

    #[test]
    fn helpers_agree_in_both_modes() {
        // no spec clause: the plain and atomic forms of each helper give the same results.
        fn run<M: Mode>(m: M) -> [u64; 6] {
            let a = AtomicU64::new(5);
            let r = [m.add(&a, 3, Relaxed), m.sub(&a, 1, Relaxed), m.or(&a, 0x10, Relaxed), m.and(&a, !1, Relaxed), m.max(&a, 100, Relaxed), m.max(&a, 7, Relaxed)];
            [r[0], r[1], r[2], r[3], r[4], r[5].wrapping_add(a.load(Relaxed) << 8)]
        }
        assert_eq!(run(Alone { _proof: () }), run(Shared));
        assert_eq!(run(Shared), [5, 8, 7, 0x17, 0x16, 100 + (100 << 8)]);
    }
}
