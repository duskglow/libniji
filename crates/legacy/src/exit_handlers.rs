//! Exit handlers (spec §1.2; D-1.2): the `atexit`/`on_exit`/`__cxa_atexit` list, the
//! `at_quick_exit` list, and the per-thread C++ `thread_local` destructor list.
//!
//! **Registries.** An entry is four words: kind, function, argument, owning object (DSO). The
//! first 32 entries are inside the registry itself, so the ISO C minimum of 32 registrations
//! never needs memory. Later ones go to chunks mapped as they are needed (one page, then each
//! twice the one before: [`Chunks`]), with no limit but memory (LIMITS-RUNTIME-SMALL): a
//! registration that finds no memory fails (spec §1.2 failure clause 1). Entries run LIFO, each exactly once: an entry is taken (its kind
//! cleared) under the lock before it is called, and the lock is not held during the call, so a
//! handler may register more handlers (which then run next) or call `exit` again (which then
//! runs the remaining ones, spec §1.2 failure clause 2).
//!
//! **Thread destructors** form a list of 4-word nodes from the heap, headed in the thread
//! block; they run LIFO at thread exit and, for the calling thread, at `exit`.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering::{AcqRel, Acquire, Relaxed, Release}};

use niji_kernel::sys::Sys;
use niji_rt::chunks::Chunks;
use niji_rt::heap::Pages;

use crate::obstack::CCall;

/// `atexit(fn)`: `fn()`.
pub const ATEXIT: u64 = 1;
/// `on_exit(fn, arg)`: `fn(status, arg)`.
pub const ON_EXIT: u64 = 2;
/// `__cxa_atexit(fn, arg, dso)`: `fn(arg)`.
pub const CXA: u64 = 3;
/// `at_quick_exit(fn)` / `__cxa_at_quick_exit(fn, dso)`: `fn()`.
pub const QUICK: u64 = 4;
/// `atexit(fn)` at `NIJI_OWNER_1` (D-27.29): `fn()`; owner word as found at registration.
pub const OPTED_EXIT: u64 = 5;
/// `at_quick_exit(fn)` at `NIJI_OWNER_1`: `fn()`.
pub const OPTED_QUICK: u64 = 6;

/// Entries held in the registry itself (the ISO C minimum).
pub const FIXED: usize = 32;
/// Words in an entry.
const WORDS: usize = 4;

/// An entry: kind, function, argument, owning object.
pub type Entry = [u64; 4];

/// One registry.
/// Its lock is in group `G` (`niji_rt::sync::group`; 0: none, freed in every `fork` child).
pub struct Registry<const G: u32 = 0> {
    lock: niji_rt::sync::GroupMutex<G>,
    len: AtomicUsize,
    fixed: [AtomicU64; 4 * FIXED],
    ext: Chunks,
}

impl<const G: u32> Default for Registry<G> {
    fn default() -> Registry<G> {
        Registry::new()
    }
}

fn w(x: usize) -> u64 {
    u64::try_from(x).unwrap_or(u64::MAX)
}

impl<const G: u32> Registry<G> {
    /// Free the lock whoever held it: in a `fork` child, for a holder that does not exist there
    /// (`fork::free_gone_holders`, D-22.38).
    pub fn reset_lock(&self) {
        self.lock.reset();
    }

    /// Free the lock whoever held it, if the process took a lock of its group (`used`,
    /// `niji_rt::sync::groups_used`): in a `fork` child, for a holder that does not exist there
    /// (`fork::free_gone_holders`, D-22.38).
    pub fn reset_lock_if_used(&self, used: u32) {
        self.lock.reset_if_used(used);
    }

    /// Hold the registry's lock until [`Registry::release`] (`fork`, the AS-safety harness).
    pub fn hold<S: Sys>(&self, sys: &S) {
        self.lock.lock_raw(sys, niji_rt::futex::Scope::Private);
    }

    /// Release what [`Registry::hold`] took.
    pub fn release<S: Sys>(&self, sys: &S) {
        self.lock.unlock(sys, niji_rt::futex::Scope::Private);
    }

    /// An empty registry.
    pub const fn new() -> Registry<G> {
        Registry { lock: niji_rt::sync::GroupMutex::new(), len: AtomicUsize::new(0), fixed: [const { AtomicU64::new(0) }; 4 * FIXED], ext: Chunks::new() }
    }

    fn slot<'a, P: Pages>(&'a self, pages: &'a P, i: usize) -> Option<&'a [AtomicU64]> {
        match i.checked_sub(FIXED) {
            None => self.fixed.get(i.checked_mul(4)?..i.checked_mul(4)?.checked_add(4)?),
            Some(j) => self.ext.get(pages, j, WORDS),
        }
    }

    /// Add an entry; `false` without memory (spec §1.2 failure clause 1).
    // LAYOUT-HOTKEY-INLINE-STABLE: a fixed boundary for its start-up/fork hot-text key (off the hot paths: the call is free).
    #[inline(never)]
    pub fn register<S: Sys, P: Pages>(&self, sys: &S, pages: &P, e: Entry) -> bool {
        let _g = self.lock.lock(sys);
        let i = self.len.load(Relaxed);
        if let Some(j) = i.checked_sub(FIXED)
            && !self.ext.reserve(pages, j, WORDS) {
                return false;
            }
        let Some(s) = self.slot(pages, i) else { return false };
        for (k, v) in e.iter().enumerate().skip(1) {
            if let Some(word) = s.get(k) {
                word.store(*v, Relaxed);
            }
        }
        if let Some(kind) = s.first() {
            kind.store(e[0], Release);
        }
        self.len.store(i.saturating_add(1), Release);
        true
    }

    /// Take the most recently registered live entry.
    pub fn pop<S: Sys, P: Pages>(&self, sys: &S, pages: &P) -> Option<Entry> {
        let _g = self.lock.lock(sys);
        loop {
            let i = self.len.load(Relaxed).checked_sub(1)?;
            self.len.store(i, Release);
            if let Some(e) = self.slot(pages, i).and_then(Self::take_slot) {
                return Some(e);
            }
        }
    }

    /// Take the most recently registered live entry for which `pred` holds (others stay).
    pub fn take<S: Sys, P: Pages>(&self, sys: &S, pages: &P, pred: impl Fn(&Entry) -> bool) -> Option<Entry> {
        let _g = self.lock.lock(sys);
        for i in (0..self.len.load(Relaxed)).rev() {
            let Some(s) = self.slot(pages, i) else { continue };
            let e = Self::read(s);
            if e[0] != 0 && pred(&e) {
                return Self::take_slot(s);
            }
        }
        None
    }

    fn read(s: &[AtomicU64]) -> Entry {
        core::array::from_fn(|k| s.get(k).map_or(0, |v| v.load(Acquire)))
    }

    fn take_slot(s: &[AtomicU64]) -> Option<Entry> {
        let mut e = Self::read(s);
        e[0] = s.first()?.swap(0, AcqRel);
        (e[0] != 0).then_some(e)
    }

    /// Bytes of memory mapped for entries past the fixed ones (for tests and statistics).
    pub fn mapped(&self) -> usize {
        self.ext.mapped()
    }

    /// Unmap the entries past the fixed ones of a registry that goes away (a registry in a
    /// test); it must not be used afterwards.
    pub fn unmap<P: Pages>(&self, pages: &P) {
        self.ext.unmap_all(pages);
    }

    /// Live entries (for tests and statistics).
    pub fn live<S: Sys, P: Pages>(&self, sys: &S, pages: &P) -> usize {
        let _g = self.lock.lock(sys);
        (0..self.len.load(Relaxed)).filter(|&i| self.slot(pages, i).and_then(|s| s.first()).is_some_and(|k| k.load(Acquire) != 0)).count()
    }
}

/// Call one entry: `fn()`, `fn(status, arg)` or `fn(arg)`.
pub fn invoke(e: &Entry, status: i32, call: &mut impl CCall) {
    let f = usize::try_from(e[1]).unwrap_or(0);
    let arg = usize::try_from(e[2]).unwrap_or(0);
    // `on_exit` passes the status as an `int`: its bit pattern, sign-extended into the register.
    let st = usize::from_ne_bytes(i64::from(status).to_ne_bytes());
    match e[0] {
        ON_EXIT => call.call3(f, st, arg, 0),
        CXA => call.call3(f, arg, 0, 0),
        _ => call.call3(f, 0, 0, 0),
    };
}

/// Run every entry, most recent first, including entries registered meanwhile.
// LAYOUT-HOTKEY-INLINE-STABLE: a fixed boundary for its start-up/fork hot-text key (off the hot paths: the call is free).
#[inline(never)]
pub fn run_all<const G: u32, S: Sys, P: Pages>(r: &Registry<G>, sys: &S, pages: &P, status: i32, call: &mut impl CCall) {
    while let Some(e) = r.pop(sys, pages) {
        invoke(&e, status, call);
    }
}

/// `__cxa_finalize(dso)`: run the exit entries of `dso` (all of them for 0), most recent first,
/// each once; and forget the quick-exit entries of `dso` (they must not run after it is gone).
pub fn finalize<const Q: u32, S: Sys, P: Pages>(exit: &Registry, quick: &Registry<Q>, sys: &S, pages: &P, dso: usize, call: &mut impl CCall) {
    let dso = w(dso);
    while let Some(e) = exit.take(sys, pages, |e| dso == 0 || (e[0] == CXA && e[3] == dso)) {
        invoke(&e, 0, call);
    }
    if dso != 0 {
        while quick.take(sys, pages, |e| e[3] == dso).is_some() {}
    }
}

/// A module mapped at `[lo, hi)` is being unloaded (D-27.29): run the opted-in exit entries
/// ([`OPTED_EXIT`]) whose owner word or handler lies in it, most recent first, each once; and
/// forget such opted-in quick-exit entries. Other kinds keep the owner-only rule of [`finalize`]
/// (ruling #4862).
#[allow(clippy::too_many_arguments)]
pub fn finalize_range<const Q: u32, S: Sys, P: Pages>(exit: &Registry, quick: &Registry<Q>, sys: &S, pages: &P, lo: usize, hi: usize, call: &mut impl CCall) {
    let (lo, hi) = (w(lo), w(hi));
    let inside = |v: u64| lo <= v && v < hi;
    let mine = |e: &Entry| inside(e[3]) || inside(e[1]);
    while let Some(e) = exit.take(sys, pages, |e| e[0] == OPTED_EXIT && mine(e)) {
        invoke(&e, 0, call);
    }
    while quick.take(sys, pages, |e| e[0] == OPTED_QUICK && mine(e)).is_some() {}
}

/// `__cxa_thread_atexit_impl`: push `(f, obj, pin)` on the list headed at `head`, in the 4-word
/// node at `node` (fresh memory the caller allocated); `pin` is the caller's word for the hold the
/// registration took on the destructor's object (0: none), handed back after the call.
pub fn thread_atexit<P: Pages>(head: &AtomicUsize, pages: &P, node: usize, f: usize, obj: usize, pin: usize) {
    let n = pages.words(node, 4);
    for (slot, v) in n.iter().zip([w(f), w(obj), w(pin), w(head.load(Acquire))]) {
        slot.store(v, Relaxed);
    }
    head.store(node, Release);
}

/// Run the destructors on the list headed at `head`, most recent first (including ones they
/// register), handing each node and its pin back through `done` after its destructor returned.
pub fn run_thread_dtors<P: Pages>(head: &AtomicUsize, pages: &P, call: &mut impl CCall, mut done: impl FnMut(usize, usize)) {
    loop {
        let node = head.load(Acquire);
        if node == 0 {
            return;
        }
        let n = pages.words(node, 4);
        let word = |k: usize| n.get(k).map_or(0, |v| usize::try_from(v.load(Acquire)).unwrap_or(0));
        let (f, obj, pin, next) = (word(0), word(1), word(2), word(3));
        head.store(next, Release);
        call.call3(f, obj, 0, 0);
        done(node, pin);
    }
}
