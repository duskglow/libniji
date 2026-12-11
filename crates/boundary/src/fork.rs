//! Process creation (spec §18.2; D-18.1, D-18.6): `fork` with `atfork` handlers and the
//! library's locks, `_Fork`, `clone` (`vfork` is csys/src/machine/vfork.S), and the handler registry.
//!
//! **`fork`** (D-18.6): the *prepare* handlers run newest first; the library's locks are taken
//! in one order (the loader's state lock in a program `ld.so` started, DL-16c; the handler registry, `popen`'s list and `system`'s count, the stdio list,
//! the thread list, the stack cache's, the setxid broadcast's, the time zone's, the heap's,
//! the environment's; none while the caller is the process's only thread, P5); then `clone`.
//! The parent releases them and runs
//! the *parent* handlers in registration order. The child releases them (it is their only
//! thread), resets the thread runtime to itself, drops the `SIGEV_THREAD` timers (timers are
//! not inherited, §23.4; D-23.3), parks the other threads' heap caches (their slabs stay
//! usable, M4), registers its robust list again, and runs the *child* handlers.

use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};

use niji_kernel::errno::{Errno, KResult};
use niji_kernel::uapi::{CLONE_CHILD_CLEARTID, CLONE_CHILD_SETTID, CLONE_VFORK, CLONE_VM, SIGCHLD};
use niji_rt::futex::Scope;
use niji_rt::sync::RawMutex;

use crate::sys::CSys;
use crate::{ffi, heap, raw, tb, thread};

/// The registry's lock.
static ATFORK_LOCK: RawMutex = RawMutex::new();
/// The registered handlers, oldest first: heap nodes of five words (prepare, parent, child,
/// next, the registering object's DSO handle; 0 for `pthread_atfork`). A dropped registration
/// ([`forget_dso`]) keeps its node with the three handler words 0: a `fork` in another thread may be
/// walking the list without the lock.
static FIRST: AtomicUsize = AtomicUsize::new(0);
static LAST: AtomicUsize = AtomicUsize::new(0);

fn node(addr: usize) -> &'static [AtomicUsize] {
    tb::words64(addr, 5)
}

/// `__register_atfork(prepare, parent, child, dso)` / `pthread_atfork`: `ENOMEM` without
/// memory.
pub fn register(prepare: usize, parent: usize, child: usize) -> KResult<()> {
    register_dso(prepare, parent, child, 0)
}

/// `__cxa_finalize(dso)` for a non-zero `dso` (DL-17, DL-ATFORK-FINALIZE; spec/behaviour/dynlink.md:
/// the reference drops a module's atfork handlers at its `__cxa_finalize` and its `dlclose`): every
/// handler `dso` registered is never called again.
pub fn forget_dso(dso: usize) {
    if dso == 0 {
        return;
    }
    let _g = ATFORK_LOCK.lock(&CSys);
    let mut a = FIRST.load(Acquire);
    while a != 0 {
        let w = node(a);
        if w.get(4).is_some_and(|d| d.load(Relaxed) == dso) {
            w.iter().take(3).for_each(|h| h.store(0, Relaxed));
        }
        a = w.get(3).map_or(0, |x| x.load(Acquire));
    }
}

/// A module mapped at `[lo, hi)` is being unloaded (D-27.29): every opted-in registration
/// (`pthread_atfork@NIJI_OWNER_1`: owner word with bit 0 set) whose owner or any of whose three
/// handlers lies in it is never called again. Other registrations are untouched (ruling #4862).
pub fn forget_opted(lo: usize, hi: usize) {
    let inside = |v: usize| lo <= v && v < hi;
    let _g = ATFORK_LOCK.lock(&CSys);
    let mut a = FIRST.load(Acquire);
    while a != 0 {
        let w = node(a);
        let owner = w.get(4).map_or(0, |d| d.load(Relaxed));
        if owner & 1 == 1 && (inside(owner & !1) || w.iter().take(3).any(|h| inside(h.load(Relaxed)))) {
            w.iter().take(3).for_each(|h| h.store(0, Relaxed));
        }
        a = w.get(3).map_or(0, |x| x.load(Acquire));
    }
}

fn register_with(prepare: usize, parent: usize, child: usize, dso: usize) -> KResult<()> {
    let n = niji_legacy::malloc_compat::malloc(&heap::CTX, 40).map_err(|_| Errno::ENOMEM)?;
    let w = node(n);
    for (slot, v) in w.iter().zip([prepare, parent, child, 0, dso]) {
        slot.store(v, Relaxed);
    }
    let _g = ATFORK_LOCK.lock(&CSys);
    match LAST.load(Relaxed) {
        0 => FIRST.store(n, Release),
        last => {
            if let Some(next) = node(last).get(3) {
                next.store(n, Release);
            }
        }
    }
    LAST.store(n, Release);
    Ok(())
}

fn call(f: usize) {
    if f != 0 {
        let _ = ffi::niji_machine_call0(f);
    }
}

/// The handlers of one kind (`which`: 0 prepare, 1 parent, 2 child), oldest first.
fn handlers(which: usize, mut each: impl FnMut(usize)) {
    let mut a = FIRST.load(Acquire);
    while a != 0 {
        let w = node(a);
        each(w.get(which).map_or(0, |x| x.load(Relaxed)));
        a = w.get(3).map_or(0, |x| x.load(Acquire));
    }
}

fn prepare_handlers() {
    // Newest first: collect into a bounded stack of addresses, then call backwards.
    let mut n = 0usize;
    handlers(0, |_| n = n.saturating_add(1));
    for i in (0..n).rev() {
        let mut k = 0usize;
        let mut f = 0usize;
        handlers(0, |h| {
            if k == i {
                f = h;
            }
            k = k.saturating_add(1);
        });
        call(f);
    }
}

/// The loader first (DL-16c, plan/ph14/dl-16-dlopen.md §4's lock order: loader, thread list,
/// loader arena, the library's own locks): its step waits for a `dlopen` that is changing the
/// loader's state, never for one that is running constructors.
fn lock_all() {
    crate::posix::s27_dynlink::loader_fork(0);
    ATFORK_LOCK.lock_raw(&CSys, Scope::Private);
    crate::spawn::fork_locks(true);
    niji_legacy::stdio_compat::hold_list(&CSys, true);
    thread::list_lock().lock_raw(&CSys, Scope::Private);
    thread::recycle_lock().lock_raw(&CSys, Scope::Private);
    crate::setxid::lock().lock_raw(&CSys, Scope::Private);
    niji_legacy::time_compat::lock().lock_raw(&CSys, Scope::Private);
    heap::DEBUG.lock().lock_raw(&CSys, Scope::Private);
    heap::HEAP.lock_all(&CSys);
    crate::process::hold_env_lock(true);
}

/// The locks of [`lock_all`] in reverse; `child`: in the new process (the loader's step then also
/// frees its writer lock when a thread that does not exist there held it).
fn unlock_all(child: bool) {
    crate::process::hold_env_lock(false);
    heap::HEAP.unlock_all(&CSys);
    heap::DEBUG.lock().unlock(&CSys, Scope::Private);
    niji_legacy::time_compat::lock().unlock(&CSys, Scope::Private);
    crate::setxid::lock().unlock(&CSys, Scope::Private);
    thread::recycle_lock().unlock(&CSys, Scope::Private);
    thread::list_lock().unlock(&CSys, Scope::Private);
    niji_legacy::stdio_compat::hold_list(&CSys, false);
    crate::spawn::fork_locks(false);
    ATFORK_LOCK.unlock(&CSys, Scope::Private);
    crate::posix::s27_dynlink::loader_fork(if child { 2 } else { 1 });
}

/// `clone(SIGCHLD | CLONE_CHILD_SETTID | CLONE_CHILD_CLEARTID)` naming the thread block's TID
/// word, so the child's block holds its own TID (D-18.6).
fn raw_fork() -> KResult<i32> {
    let b = tb::current();
    let flags = u64::try_from(SIGCHLD).unwrap_or(17) | CLONE_CHILD_SETTID | CLONE_CHILD_CLEARTID;
    let tid = core::ptr::from_ref(&b.tid).expose_provenance();
    let tid = i64::from_ne_bytes(tid.to_ne_bytes());
    let r = raw::syscall(crate::nr::CLONE, [i64::from_ne_bytes(flags.to_ne_bytes()), 0, 0, tid, 0, 0])?;
    Ok(i32::try_from(r).unwrap_or(0))
}

/// The subsystems a `fork` child resets only once the process has used them (D-18.8,
/// D-X.235): a child of a process that never used one reads none of its state, so that state
/// needs no start-up page. Each sets its bit on its first-use path, never at start-up; a
/// subsystem's lock is a [`ResetLock`], which sets it.
static USED: AtomicU32 = AtomicU32::new(0);
/// `aio_*` took its lock.
pub(crate) const USED_AIO: u32 = 1;
/// `getaddrinfo_a` took its lock.
pub(crate) const USED_GAI: u32 = 2;
/// makecontext recorded a shadow stack (D-21.7 (5)).
pub(crate) const USED_CONTEXT: u32 = 4;
/// A thread was created (its descriptor and stack caches).
pub(crate) const USED_THREAD: u32 = 8;
/// The thread-stack registry took its lock.
pub(crate) const USED_STACKS: u32 = 16;
/// The timers' helper took its lock (`SIGEV_THREAD` timers, retries).
pub(crate) const USED_TIMER: u32 = 32;
/// `mq_notify` took its lock.
pub(crate) const USED_MQUEUE: u32 = 64;
/// `openlog`, `syslog` or `closelog` ran.
pub(crate) const USED_SYSLOG: u32 = 128;
/// `system` or `popen` took its lock.
pub(crate) const USED_SPAWN: u32 = 256;

/// A lock guarding state that [`child_reset`] resets only under its subsystem's `USED` bit:
/// taking it sets the bit first, so no path writes that state unmarked.
pub(crate) struct ResetLock {
    m: RawMutex,
    bit: u32,
}

impl ResetLock {
    pub(crate) const fn new(bit: u32) -> ResetLock {
        ResetLock { m: RawMutex::new(), bit }
    }

    #[inline]
    pub(crate) fn lock<'a>(&'a self, sys: &'a CSys) -> niji_rt::sync::MutexGuard<'a, CSys> {
        mark_used(self.bit);
        self.m.lock(sys)
    }

    #[inline]
    pub(crate) fn lock_raw(&self, sys: &CSys, scope: Scope) {
        mark_used(self.bit);
        self.m.lock_raw(sys, scope);
    }

    #[inline]
    pub(crate) fn unlock(&self, sys: &CSys, scope: Scope) {
        self.m.unlock(sys, scope);
    }

    /// The lock itself, for a condition variable's wait, whose caller holds it (so the bit is set).
    pub(crate) fn held(&self) -> &RawMutex {
        &self.m
    }

    pub(crate) fn is_contended(&self) -> bool {
        self.m.is_contended()
    }

    /// In a `fork` child: free again whoever held it.
    pub(crate) fn reset(&self) {
        self.m.reset();
    }
}

/// Record that the subsystem `bit` names holds state a `fork` child must reset. Written once:
/// the word stays shared with later children.
#[inline]
pub(crate) fn mark_used(bit: u32) {
    if USED.load(Relaxed) & bit == 0 {
        mark_used_first(bit);
    }
}

#[cold]
fn mark_used_first(bit: u32) {
    USED.fetch_or(bit, Release);
}

/// Store `$v` in the atomic `$a` only when it holds another value, so the child writes (and
/// copies) no page whose words already hold their reset values (D-18.8).
macro_rules! set_if_differs {
    ($a:expr, $v:expr) => {{
        let a = &$a;
        let v = $v;
        if a.load(core::sync::atomic::Ordering::Relaxed) != v {
            a.store(v, core::sync::atomic::Ordering::Release);
        }
    }};
}
pub(crate) use set_if_differs;

/// Read [`USED`] in the parent before the clone: the child inherits the page's mapping and
/// reads the word again without a fault (the word is not on a start-up page).
#[inline]
fn touch_used() {
    core::hint::black_box(USED.load(Relaxed));
}

/// The child's resets, `used` being [`USED`] read in the child: a bit another thread set
/// before the clone is seen. Each step but the always-run ones (state every start sets up:
/// the thread's own descriptor, the streams, the name-service cache) sits behind its subsystem's
/// bit; `tests::every_reset_is_gated` holds that.
#[inline(never)]
fn child_reset(used: u32) {
    thread::after_fork_child();
    if used & USED_THREAD != 0 {
        thread::after_fork_caches();
    }
    if used & USED_STACKS != 0 {
        crate::stacks::after_fork_child();
    }
    if used & USED_CONTEXT != 0 {
        crate::context::after_fork_child();
    }
    if used & USED_TIMER != 0 {
        crate::timer::after_fork_child();
    }
    if used & USED_MQUEUE != 0 {
        crate::mqueue::after_fork_child();
    }
    if used & USED_SYSLOG != 0 {
        crate::syslog::after_fork_child();
    }
    if used & USED_GAI != 0 {
        crate::gai_async::after_fork_child();
    }
    if used & USED_AIO != 0 {
        crate::aio::after_fork_child();
    }
    crate::stdio::after_fork_in_child();
    if used & USED_SPAWN != 0 {
        crate::spawn::after_fork_child();
    }
    niji_legacy::nscache::NSCACHE.after_fork_child();
    set_if_differs!(crate::data::__libc_single_threaded, 1);
}

/// `fork`. While the caller is the process's only thread (`thread::alone`, decided after the
/// *prepare* handlers, which may create one), no other thread can hold a library lock, so the
/// locks are neither taken nor released (P5): the child's state is the same, and neither side
/// writes the lock words while their pages are shared copy-on-write.
#[inline(never)]
pub fn fork() -> KResult<i32> {
    prepare_handlers();
    let locks = !thread::alone();
    if locks {
        lock_all();
    }
    touch_used();
    let r = raw_fork();
    if r == Ok(0) {
        if locks {
            unlock_all(true);
        }
        child_reset(USED.load(Acquire));
        heap::HEAP.park_others(&CSys, &heap::KernelPages);
        handlers(2, call);
    } else {
        if locks {
            unlock_all(false);
        }
        handlers(1, call);
    }
    r
}

/// `_Fork` (async-signal-safe): no handlers, no locks; the child's thread state is reset.
pub fn fork_raw() -> KResult<i32> {
    touch_used();
    let r = raw_fork();
    if r == Ok(0) {
        child_reset(USED.load(Acquire));
    }
    r
}

/// `clone(fn, stack, flags, arg, ptid, tls, ctid)`: the child runs `fn(arg)` on `stack` and
/// exits with its result. `EINVAL` without a function or a stack.
pub fn clone(f: usize, stack: usize, flags: i32, arg: usize, ptid: usize, tls: usize, ctid: usize) -> KResult<i32> {
    if f == 0 || stack < 16 {
        return Err(Errno::EINVAL);
    }
    let sp = (stack & !15).wrapping_sub(16);
    // The two words the C layer pops in the child: the function and its argument (written
    // just below the caller's stack top, in its stack).
    crate::conv::store_words_user(sp, [f, arg])?;
    let flags = u64::from(u32::from_ne_bytes(flags.to_ne_bytes()));
    // A child sharing our memory while we keep running: the mutexes must use atomics from
    // now on (MUTEX-3). With CLONE_VFORK the caller is suspended until the child executes or
    // exits, so the two never run at once.
    if flags & CLONE_VM != 0 && flags & CLONE_VFORK == 0 {
        thread::leave_lock_alone();
    }
    let r = ffi::niji_machine_clone_raw(flags, sp, ptid, ctid, tls);
    Errno::decode(r).map(|v| i32::try_from(v).unwrap_or(0))
}

/// `__register_atfork(prepare, parent, child, dso)`: `dso` names the registering object, whose
/// handlers [`forget_dso`] drops at its `__cxa_finalize` (its `dlclose`, DL-17).
pub fn register_dso(prepare: usize, parent: usize, child: usize, dso: usize) -> KResult<()> {
    register_with(prepare, parent, child, dso)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    /// The steps `child_reset` runs in every child: state every start sets up (the thread's own
    /// descriptor, the streams, the name-service cache, `__libc_single_threaded`).
    const ALWAYS: [&str; 4] = [
        "thread::after_fork_child()",
        "crate::stdio::after_fork_in_child()",
        "NSCACHE.after_fork_child()",
        "__libc_single_threaded",
    ];

    // no spec clause (D-X.235): a child reads the state only of the subsystems the parent used.
    #[test]
    fn every_reset_is_gated() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let src = std::fs::read_to_string(dir.join("fork.rs")).unwrap();
        let body = &src[src.find("fn child_reset(used: u32) {").unwrap()..];
        let body = &body[..body.find("\n}\n").unwrap()];
        let mut crate_src = String::new();
        let mut todo = vec![dir];
        while let Some(d) = todo.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    todo.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    crate_src.push_str(&std::fs::read_to_string(&p).unwrap());
                }
            }
        }
        let mut gate: Option<&str> = None;
        let mut gated = 0;
        for line in body.lines().skip(1) {
            let t = line.trim();
            if let Some(c) = t.strip_prefix("if used & ") {
                let bit = c.strip_suffix(" != 0 {").unwrap_or_else(|| panic!("child_reset: `{t}` is not a USED bit test"));
                assert!(bit.starts_with("USED_"), "child_reset: `{t}` is not a USED bit test");
                let marked = [format!("mark_used(fork::{bit})"), format!("mark_used(crate::fork::{bit})"), format!("ResetLock::new(crate::fork::{bit})")];
                assert!(marked.iter().any(|m| crate_src.contains(m.as_str())), "{bit}: no ResetLock or mark_used sets it, so its reset never runs");
                gate = Some(bit);
            } else if t == "}" {
                gate = None;
            } else if ALWAYS.iter().any(|a| t.contains(a)) {
                assert!(gate.is_none(), "child_reset: `{t}` runs in every child, not under a bit");
            } else if !t.is_empty() {
                assert!(gate.is_some(), "child_reset runs `{t}` with no USED bit: give its subsystem a bit (a fork::ResetLock, or fork::mark_used on its first-use path) and test it");
                gated += 1;
            }
        }
        assert!(gated >= 9, "child_reset: {gated} gated steps");
    }
}
