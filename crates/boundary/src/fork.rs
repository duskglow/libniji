//! Process creation (spec §18.2; D-18.1, D-18.6): `fork` with `atfork` handlers and the
//! library's locks, `_Fork`, `clone` (`vfork` is csys/src/machine/vfork.S), and the handler registry.
//!
//! **`fork`** (D-18.6): the *prepare* handlers run newest first; the library's locks are taken
//! in one order (the loader's state lock in a program `ld.so` started; the handler
//! registry, `popen`'s list and `system`'s count, the stdio list, the setxid broadcast's, the
//! thread list, the stack cache's, the time zone's, the environment's, named semaphores', the
//! locale arena's, default thread attributes', and the heap's; none while the caller is the
//! process's only thread, P5); then
//! `clone`. The parent releases them in reverse order and runs the *parent* handlers in
//! registration order. The child releases them (it is their only thread), resets the thread
//! runtime to itself, drops the `SIGEV_THREAD` timers (timers are not inherited, §23.4; D-23.3),
//! leaves vanished threads' per-thread heap caches untouched, registers its robust list again,
//! and runs the *child* handlers.

use niji_rt::cap::Alloc;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};

use niji_kernel::errno::{Errno, KResult};
use niji_kernel::uapi::{CLONE_CHILD_CLEARTID, CLONE_CHILD_SETTID, CLONE_VFORK, CLONE_VM, SIGCHLD};
use niji_rt::futex::Scope;
use niji_rt::sync::RawMutex;

use crate::sys::CSys;
use crate::{ffi, heap, raw, tb, thread};

niji_kernel::phase! { startup(fork), zeroed;
    /// The registry's lock.
    static ATFORK_LOCK: RawMutex = RawMutex::new();
}
niji_kernel::phase! { startup(fork), zeroed;
    /// The registered handlers, oldest first: heap nodes of five words (prepare, parent, child,
    /// next, the registering object's DSO handle; 0 for `pthread_atfork`). A dropped registration
    /// ([`forget_dso`]) keeps its node with the three handler words 0: a `fork` in another thread may be
    /// walking the list without the lock.
    static FIRST: AtomicUsize = AtomicUsize::new(0);
}
// MEMO(none; list tail): tail pointer of the registered atfork handler list paired with FIRST.
static LAST: AtomicUsize = AtomicUsize::new(0);

fn node(addr: usize) -> &'static [AtomicUsize] {
    tb::permanent_words64(addr, 5)
}

/// `__register_atfork(prepare, parent, child, dso)` / `pthread_atfork`: `ENOMEM` without
/// memory.
pub fn register(al: Alloc<'_>, prepare: usize, parent: usize, child: usize) -> KResult<()> {
    register_dso(al, prepare, parent, child, 0)
}

/// `__cxa_finalize(dso)` for a non-zero `dso` (`spec/behaviour/dynlink.md`:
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
/// handlers lies in it is never called again. Other registrations are untouched.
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

fn register_with(al: Alloc<'_>, prepare: usize, parent: usize, child: usize, dso: usize) -> KResult<()> {
    let n = heap::with_ctx(al, |c| niji_legacy::malloc_compat::malloc(c, 40)).map_err(|_| Errno::ENOMEM)?;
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

// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn call(f: usize) {
    if f != 0 {
        let _ =
            // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
            unsafe { ffi::niji_machine_call0(f) };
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

/// The loader first (`plan/ph14/dl-16-dlopen.md` §4's lock order: loader, thread list,
/// loader arena, the library's own locks): its step waits for a `dlopen` that is changing the
/// loader's state, never for one that is running constructors.
fn lock_all() {
    crate::posix::s27_dynlink::loader_fork(0);
    ATFORK_LOCK.lock_raw(&CSys, Scope::Private);
    crate::spawn::fork_locks(true);
    niji_legacy::stdio_compat::hold_list(&CSys, true);
    crate::setxid::lock().lock_raw(&CSys, Scope::Private);
    thread::list_lock().lock_raw(&CSys, Scope::Private);
    thread::recycle_lock().lock_raw(&CSys, Scope::Private);
    niji_legacy::time_compat::lock().lock_raw(&CSys, Scope::Private);
    crate::process::hold_env_lock(true);
    crate::sync::NAMED_LOCK.lock_raw(&CSys, Scope::Private);
    crate::locale::PERM_LOCK.lock_raw(&CSys, Scope::Private);
    crate::pthread::DEFAULT_ATTR_LOCK.lock_raw(&CSys, Scope::Private);
    heap::DEBUG.lock().lock_raw(&CSys, Scope::Private);
    heap::HEAP.lock_all(&CSys);
}

/// The locks of [`lock_all`] in reverse; `child`: in the new process (the loader's step then also
/// frees its writer lock when a thread that does not exist there held it).
fn unlock_all(child: bool) {
    heap::HEAP.unlock_all(&CSys);
    heap::DEBUG.lock().unlock(&CSys, Scope::Private);
    crate::pthread::DEFAULT_ATTR_LOCK.unlock(&CSys, Scope::Private);
    crate::locale::PERM_LOCK.unlock(&CSys, Scope::Private);
    crate::sync::NAMED_LOCK.unlock(&CSys, Scope::Private);
    crate::process::hold_env_lock(false);
    niji_legacy::time_compat::lock().unlock(&CSys, Scope::Private);
    thread::recycle_lock().unlock(&CSys, Scope::Private);
    thread::list_lock().unlock(&CSys, Scope::Private);
    crate::setxid::lock().unlock(&CSys, Scope::Private);
    niji_legacy::stdio_compat::hold_list(&CSys, false);
    crate::spawn::fork_locks(false);
    ATFORK_LOCK.unlock(&CSys, Scope::Private);
    crate::posix::s27_dynlink::loader_fork(if child { 2 } else { 1 });
}

/// `clone(SIGCHLD | CLONE_CHILD_SETTID | CLONE_CHILD_CLEARTID)` naming the thread block's TID
/// word, so the child's block holds its own TID (D-18.6).
fn raw_fork() -> KResult<i32> {
    let flags = u64::try_from(SIGCHLD).unwrap_or(17) | CLONE_CHILD_SETTID | CLONE_CHILD_CLEARTID;
    let tid = tb::with_current(|b| core::ptr::from_ref(&b.tid).expose_provenance());
    let tid = i64::from_ne_bytes(tid.to_ne_bytes());
    let r = raw::syscall(crate::nr::CLONE, [i64::from_ne_bytes(flags.to_ne_bytes()), 0, 0, tid, 0, 0])?;
    Ok(i32::try_from(r).unwrap_or(0))
}

niji_kernel::phase! { startup(fork), zeroed;
    /// The subsystems a `fork` child resets only once the process has used them (D-18.8,
    /// D-X.235): a child of a process that never used one reads none of its state, so that state
    /// needs no start-up page. Each sets its bit on its first-use path, never at start-up; a
    /// subsystem's lock is a [`ResetLock`], which sets it.
    static USED: AtomicU32 = AtomicU32::new(0);
}
/// `aio_*` took its lock.
pub(crate) const USED_AIO: u32 = 1;
/// `getaddrinfo_a` took its lock.
pub(crate) const USED_GAI: u32 = 2;
/// makecontext recorded a shadow stack (D-21.7 (5)).
pub(crate) const USED_CONTEXT: u32 = 4;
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
/// `profil` or `sprofil` updated its sampling configuration.
pub(crate) const USED_PROFIL: u32 = 512;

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

    #[cfg(feature = "selftest")]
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

/// The library's process-wide locks no subsystem reset frees, freed in a `fork` or `_Fork`
/// child of a threaded parent (D-22.38): a thread that held one does not exist there. Every
/// `static` lock (a lock type or a struct holding one) is here, reset by its subsystem's after-fork
/// function, or taken by [`lock_all`] (the `fork-locks` static check). The data a freed lock guards
/// are as that thread left them; [`lock_all`] takes its locks first, so theirs are whole in a `fork`
/// child. Locks on the start-up and fork clusters' pages are always freed; every other lock is in a
/// lock group (`niji_rt::sync::group`), freed only once the process took one of the group's locks,
/// so a child reads no page of a subsystem its parent never used.
#[cold]
#[inline(never)]
fn free_gone_holders() {
    if crate::locale::PERM_LOCK.is_locked() {
        crate::locale::after_fork_child();
    }
    for l in [
        &crate::fork::ATFORK_LOCK,
        &crate::thread::LIST,
        &crate::thread::RECYCLE,
        &crate::setxid::SERIAL,
        &crate::process::ENV_LOCK,
        &crate::sync::NAMED_LOCK,
        &crate::locale::PERM_LOCK,
        &crate::pthread::DEFAULT_ATTR_LOCK,
        &crate::heap::RESERVE_LOCK,
        &crate::stdio::SLOTS,
        &niji_legacy::global_locale::LOCK,
        &niji_legacy::time_compat::LOCK,
    ] {
        l.reset();
    }
    crate::process::EXIT_HANDLERS.reset_lock();
    crate::stdio::free_gone_holders();
    let used = niji_rt::sync::groups_used();
    if used != 0 {
        free_used_groups(used);
    }
}

/// The lock groups of [`free_gone_holders`] the parent took (`used`, `niji_rt::sync::groups_used`):
/// apart, so a child whose parent took none runs (and its trace places) none of this.
#[cold]
#[inline(never)]
fn free_used_groups(used: u32) {
    // Each lock's group is its type's: `reset_if_used` tests that bit, so no pairing here can be wrong.
    crate::report::LAST_LOCK.reset_if_used(used);
    crate::users::PASS_LOCK.reset_if_used(used);
    crate::fmtmsg::LOCK.reset_if_used(used);
    crate::netdb::NETGR_LOCK.reset_if_used(used);
    crate::pthread::SCHED.reset_if_used(used);
    crate::terminal::TTY_LOCK.reset_if_used(used);
    niji_legacy::intl::LOCK.reset_if_used(used);
    niji_legacy::accounting::PWD_LOCK_GUARD.reset_if_used(used);
    niji_legacy::accounting::SHELL_LOCK.reset_if_used(used);
    crate::options::LOCK.reset_if_used(used);
    niji_legacy::prng_global::LOCK.reset_if_used(used);
    niji_legacy::regex_compat::LOCK.reset_if_used(used);
    for c in [&niji_legacy::cursors::PW_CURSOR, &niji_legacy::cursors::GR_CURSOR, &niji_legacy::cursors::SP_CURSOR, &niji_legacy::cursors::SG_CURSOR, &niji_legacy::cursors::HOST_CURSOR, &niji_legacy::cursors::NET_CURSOR, &niji_legacy::cursors::SERV_CURSOR, &niji_legacy::cursors::PROTO_CURSOR, &niji_legacy::cursors::RPC_CURSOR, &niji_legacy::cursors::ALIAS_CURSOR, &niji_legacy::cursors::TTY_CURSOR, &niji_legacy::cursors::FS_CURSOR, &crate::netdb::HT_CURSOR] {
        c.reset_lock_if_used(used);
    }
    niji_legacy::nss::SWITCH.reset_lock_if_used(used);
    niji_legacy::nss::HOST_CONF.reset_lock_if_used(used);
    niji_legacy::gai::GAI_CONF.reset_lock_if_used(used);
    niji_legacy::resolv_compat::RESOLV_CONF.reset_lock_if_used(used);
    niji_legacy::nss::NETGROUP_CURSOR.reset_lock_if_used(used);
    niji_legacy::accounting::UTMP_DB.reset_lock_if_used(used);
    niji_legacy::log_compat::GLOBAL.reset_lock_if_used(used);
    crate::process::QUICK_HANDLERS.reset_lock_if_used(used);
    if used & niji_rt::sync::group::DIRTREE != 0 {
        crate::dirtree::after_fork_child();
    }
}

/// The child's resets, `used` being [`USED`] read in the child (on a start-up page, so
/// without a fault): a bit another thread set before the clone is seen. Each step but the always-run ones (state every start sets up:
/// the thread's own descriptor, the streams, the name-service cache) sits behind its subsystem's
/// bit, and the lock registry behind the mode (only a threaded parent's child, D-22.38);
/// `tests::every_reset_is_gated` holds that.
#[inline(never)]
fn child_reset(used: u32, parent_tid: u32) {
    if let niji_rt::thread::mode::Now::Shared(_) = niji_rt::thread::mode::now() {
        free_gone_holders();
    }
    thread::after_fork_child();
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
    crate::stdio::after_fork_in_child(parent_tid);
    if used & USED_SPAWN != 0 {
        crate::spawn::after_fork_child();
    }
    if used & USED_PROFIL != 0 {
        crate::posix::s28_profiling::after_fork_child();
    }
    niji_legacy::nscache::NSCACHE.after_fork_child();
    set_if_differs!(crate::data::__libc_single_threaded, 1);
}

/// `fork`. While the caller is the process's only thread (the mode `Alone`, read after the
/// *prepare* handlers, which may create one), no other thread can hold a library lock, so the
/// locks are neither taken nor released (P5): the child's state is the same, and neither side
/// writes the lock words while their pages are shared copy-on-write.
#[inline(never)]
pub fn fork() -> KResult<i32> {
    prepare_handlers();
    let locks = matches!(niji_rt::thread::mode::now(), niji_rt::thread::mode::Now::Shared(_));
    if locks {
        lock_all();
    }
    let parent_tid = u32::try_from(thread::own_tid()).unwrap_or(0);
    let r = raw_fork();
    if r == Ok(0) {
        if locks {
            unlock_all(true);
        }
        child_reset(USED.load(Acquire), parent_tid);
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
    let parent_tid = u32::try_from(thread::own_tid()).unwrap_or(0);
    let r = raw_fork();
    if r == Ok(0) {
        child_reset(USED.load(Acquire), parent_tid);
    }
    r
}

/// `clone(fn, stack, flags, arg, ptid, tls, ctid)`: the child runs `fn(arg)` on `stack` and
/// exits with its result. `EINVAL` without a function or a stack.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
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
    // now on. With CLONE_VFORK the caller is suspended until the child executes or
    // exits, so the two never run at once.
    if flags & CLONE_VM != 0 && flags & CLONE_VFORK == 0 {
        thread::leave_lock_alone();
    }
    let r =
        // UNSAFE(extern) SAFETY: child stack, TLS block, and clone arguments are initialized and outlive the clone transition.
        unsafe { ffi::niji_machine_clone_raw(flags, sp, ptid, ctid, tls) };
    Errno::decode(r).map(|v| i32::try_from(v).unwrap_or(0))
}

/// `__register_atfork(prepare, parent, child, dso)`: `dso` names the registering object, whose
/// handlers [`forget_dso`] drops at its `__cxa_finalize` (its `dlclose`).
pub fn register_dso(al: Alloc<'_>, prepare: usize, parent: usize, child: usize, dso: usize) -> KResult<()> {
    register_with(al, prepare, parent, child, dso)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects)] // test assertions
mod tests {
    use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::SeqCst};
    use std::os::fd::IntoRawFd;

    use niji_kernel::ops::FcntlInt;
    use niji_kernel::sys::Sys;
    use niji_kernel::uapi::{O_CLOEXEC, O_NONBLOCK, SIGKILL};
    use niji_legacy::stdio_compat::Env as StdioEnv;
    use niji_rt::futex::Scope;

    use crate::sys::CSys;

    /// Serialise fork tests within one `cargo test` process so lock-state checks never collide.
    static TEST_SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Wait up to 5 s for `flag` to become true so a crashed helper never hangs the test.
    fn wait_flag(flag: &AtomicBool) -> bool {
        for _ in 0..5000 {
            if flag.load(SeqCst) {
                return true;
            }
            std::thread::sleep(core::time::Duration::from_millis(1));
        }
        flag.load(SeqCst)
    }

    /// Reap `pid` with a hang guard: returns `(exit_code, signal)`, killing with `SIGKILL` if hung.
    fn reap_with_guard(pid: i32) -> (i32, i32) {
        for _ in 0..5000 {
            match CSys.wait4(pid, 1, None) {
                Ok((got, st)) if got == pid => return ((st >> 8) & 0xff, st & 0x7f),
                Ok(_) => std::thread::sleep(core::time::Duration::from_millis(2)),
                Err(niji_kernel::errno::Errno::EINTR) => continue,
                Err(_) => break,
            }
        }
        let _ = CSys.kill(pid, SIGKILL);
        let (_, st) = CSys.wait4(pid, 0, None).unwrap_or((0, 0x7f));
        ((st >> 8) & 0xff, st & 0x7f)
    }

    /// The holder thread's step: 1 all held, 2 drop the thread list, 3 dropped, 4 drop the rest.
    static STEP: AtomicU32 = AtomicU32::new(0);
    /// The `DIR` whose lock the holder keeps, and one the child closes.
    static HELD_DIR: AtomicUsize = AtomicUsize::new(0);
    static FREE_DIR: AtomicUsize = AtomicUsize::new(0);

    fn wait_step(n: u32) {
        while STEP.load(SeqCst) != n {
            std::thread::yield_now();
        }
    }

    /// The child: each lock is checked free before anything takes it, so a lock still held
    /// ends the child with a code instead of a wait (the hang guard).
    fn child() -> i32 {
        if crate::dirtree::POOL.is_locked() {
            return 1;
        }
        if crate::thread::LIST.is_locked() {
            return 2;
        }
        // A lock group the parent used is freed.
        if crate::terminal::TTY_LOCK.is_locked() {
            return 5;
        }
        crate::thread::serialized(|| ());
        // The `DIR` the gone thread was in is retired, so `readdir` refuses it at once.
        if crate::dirtree::dir_is_valid(HELD_DIR.load(SeqCst)) || crate::dirtree::readdir_addr(HELD_DIR.load(SeqCst)) != 0 {
            return 3;
        }
        // Its slot lock and the free lists' lock are taken.
        if crate::dirtree::closedir(FREE_DIR.load(SeqCst)).is_err() {
            return 4;
        }
        0
    }

    /// No spec clause (D-22.38, D-18.6): in a `_Fork` and a `fork` child of a threaded parent, a
    /// library lock another thread held at the fork (dirtree's free lists, a `DIR`'s lock, the
    /// thread list, a lock group's lock) never makes the child wait.
    #[test]
    fn a_child_never_waits_for_a_lock_a_gone_thread_held() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        STEP.store(0, SeqCst);
        // A thread is about to exist: the locks are taken in their atomic forms from here on.
        niji_rt::thread::mode::leave();
        let open = || crate::dirtree::fdopendir(std::fs::File::open("/").expect("open /").into_raw_fd()).expect("fdopendir");
        let (held, free) = (open(), open());
        HELD_DIR.store(held, SeqCst);
        FREE_DIR.store(free, SeqCst);
        let holder = std::thread::spawn(move || {
            crate::dirtree::with_dir_lock(held, |dir| {
                crate::dirtree::POOL.lock_raw(&CSys, Scope::Private);
                dir.lock_raw(&CSys, Scope::Private);
                crate::terminal::TTY_LOCK.lock_raw(&CSys, Scope::Private);
                crate::thread::LIST.lock_raw(&CSys, Scope::Private);
                STEP.store(1, SeqCst);
                wait_step(2);
                crate::thread::LIST.unlock(&CSys, Scope::Private);
                STEP.store(3, SeqCst);
                wait_step(4);
                crate::terminal::TTY_LOCK.unlock(&CSys, Scope::Private);
                dir.unlock(&CSys, Scope::Private);
                crate::dirtree::POOL.unlock(&CSys, Scope::Private);
            })
            .expect("the DIR's lock");
        });
        wait_step(1);
        // `_Fork` takes no lock; `fork` takes the thread list itself, so the holder drops it first.
        let raw = super::fork_raw().expect("_Fork");
        if raw == 0 {
            CSys.exit_group(child());
        }
        let (_, raw_status) = CSys.wait4(raw, 0, None).expect("wait4");
        STEP.store(2, SeqCst);
        wait_step(3);
        let full = super::fork().expect("fork");
        if full == 0 {
            CSys.exit_group(child());
        }
        let (_, full_status) = CSys.wait4(full, 0, None).expect("wait4");
        STEP.store(4, SeqCst);
        holder.join().expect("holder");
        let _ = crate::dirtree::closedir(held);
        let _ = crate::dirtree::closedir(free);
        assert_eq!((raw_status >> 8, raw_status & 0x7f), (0, 0), "_Fork child: 1 dirtree pool, 2 thread list, 3 held DIR not refused, 4 closedir, 5 a used lock group");
        assert_eq!((full_status >> 8, full_status & 0x7f), (0, 0), "fork child: same codes");
    }

    /// The steps `child_reset` runs in every child: state every start sets up (the thread's own
    /// descriptor, the streams, the name-service cache, `__libc_single_threaded`).
    const ALWAYS: [&str; 4] = [
        "thread::after_fork_child()",
        "crate::stdio::after_fork_in_child(",
        "NSCACHE.after_fork_child()",
        "__libc_single_threaded",
    ];

    // no spec clause (D-X.235): a child reads the state only of the subsystems the parent used.
    #[test]
    fn every_reset_is_gated() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let src = std::fs::read_to_string(dir.join("fork.rs")).unwrap();
        let body = &src[src.find("fn child_reset(used: u32, parent_tid: u32) {").unwrap()..];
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
            } else if t == "if let niji_rt::thread::mode::Now::Shared(_) = niji_rt::thread::mode::now() {" {
                // The lock registry: only a threaded parent's child can find a lock a gone thread held.
                gate = Some("Shared");
            } else if t == "}" {
                gate = None;
            } else if ALWAYS.iter().any(|a| t.contains(a)) {
                assert!(gate.is_none(), "child_reset: `{t}` runs in every child, not under a bit");
            } else if !t.is_empty() {
                assert!(gate.is_some(), "child_reset runs `{t}` with no USED bit: give its subsystem a bit (a fork::ResetLock, or fork::mark_used on its first-use path) and test it");
                gated += 1;
            }
        }
        assert!(gated >= 8, "child_reset: {gated} gated steps");
    }

    /// Hold `outer` until `fork()` contends on it (or finishes without taking it), then sample
    /// `inner_locked()` before releasing `outer` (so an inverted order fails without hanging).
    fn check_lock_before(
        lock_outer: fn(),
        unlock_outer: fn(),
        outer_contended: fn() -> bool,
        inner_locked: fn() -> bool,
    ) -> (bool, bool) {
        let held = std::sync::Arc::new(AtomicBool::new(false));
        let done = std::sync::Arc::new(AtomicBool::new(false));
        let (h, d) = (held.clone(), done.clone());
        let holder = std::thread::spawn(move || {
            lock_outer();
            h.store(true, SeqCst);
            let mut waited = false;
            for _ in 0..2000 {
                if outer_contended() {
                    waited = true;
                    break;
                }
                if d.load(SeqCst) {
                    break;
                }
                std::thread::sleep(core::time::Duration::from_millis(1));
            }
            let inverted = inner_locked();
            unlock_outer();
            (waited, inverted)
        });
        assert!(wait_flag(&held), "holder did not acquire outer lock");
        let pid = super::fork().expect("fork");
        if pid == 0 {
            CSys.exit_group(0);
        }
        let end = reap_with_guard(pid);
        done.store(true, SeqCst);
        let (waited, inverted) = holder.join().expect("holder");
        assert_eq!(end, (0, 0), "child exited cleanly");
        (waited, inverted)
    }

    /// Clauses: s18_2_c_1_3 (D-18.6): `fork::lock_all` acquires `setxid::SERIAL` before
    /// `thread::LIST` and `ENV_LOCK`/`NAMED_LOCK`/`PERM_LOCK` before `heap::DEBUG`/`HEAP`,
    /// avoiding AB-BA deadlocks under concurrent `setxid` and environment/heap updates.
    #[test]
    fn fork_lock_order_matches_setxid_and_env() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        niji_rt::thread::mode::leave();
        // 1. setxid::SERIAL before thread::LIST.
        let (waited, inverted) = check_lock_before(
            || crate::setxid::lock().lock_raw(&CSys, Scope::Private),
            || crate::setxid::lock().unlock(&CSys, Scope::Private),
            || crate::setxid::lock().is_contended(),
            || crate::thread::LIST.is_locked(),
        );
        assert!(waited, "fork must contend on setxid::SERIAL");
        assert!(!inverted, "fork held thread::LIST while waiting on setxid::SERIAL");
        // 2. ENV_LOCK before heap::DEBUG / HEAP.
        let (waited, inverted) = check_lock_before(
            || crate::process::hold_env_lock(true),
            || crate::process::hold_env_lock(false),
            || crate::process::ENV_LOCK.is_contended(),
            || crate::heap::DEBUG.lock().is_locked(),
        );
        assert!(waited, "fork must contend on process::ENV_LOCK");
        assert!(!inverted, "fork held heap::DEBUG while waiting on process::ENV_LOCK");
        // 3. sync::NAMED_LOCK before heap::DEBUG / HEAP.
        let (waited, inverted) = check_lock_before(
            || crate::sync::NAMED_LOCK.lock_raw(&CSys, Scope::Private),
            || crate::sync::NAMED_LOCK.unlock(&CSys, Scope::Private),
            || crate::sync::NAMED_LOCK.is_contended(),
            || crate::heap::DEBUG.lock().is_locked(),
        );
        assert!(waited, "fork must contend on sync::NAMED_LOCK");
        assert!(!inverted, "fork held heap::DEBUG while waiting on sync::NAMED_LOCK");
        // 4. locale::PERM_LOCK before heap::DEBUG / HEAP.
        let (waited, inverted) = check_lock_before(
            || crate::locale::PERM_LOCK.lock_raw(&CSys, Scope::Private),
            || crate::locale::PERM_LOCK.unlock(&CSys, Scope::Private),
            || crate::locale::PERM_LOCK.is_contended(),
            || crate::heap::DEBUG.lock().is_locked(),
        );
        assert!(waited, "fork must contend on locale::PERM_LOCK");
        assert!(!inverted, "fork held heap::DEBUG while waiting on locale::PERM_LOCK");
        // 5. pthread::DEFAULT_ATTR_LOCK before heap::DEBUG / HEAP.
        let (waited, inverted) = check_lock_before(
            || crate::pthread::DEFAULT_ATTR_LOCK.lock_raw(&CSys, Scope::Private),
            || crate::pthread::DEFAULT_ATTR_LOCK.unlock(&CSys, Scope::Private),
            || crate::pthread::DEFAULT_ATTR_LOCK.is_contended(),
            || crate::heap::DEBUG.lock().is_locked(),
        );
        assert!(waited, "fork must contend on pthread::DEFAULT_ATTR_LOCK");
        assert!(!inverted, "fork held heap::DEBUG while waiting on pthread::DEFAULT_ATTR_LOCK");
        // 6. Concurrent setxid + env/heap + fork stress.
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let s1 = stop.clone();
        let t_setxid = std::thread::spawn(move || {
            while !s1.load(SeqCst) {
                let _ = crate::setxid::change(crate::nr::SETRESUID, -1, -1, -1);
                std::thread::yield_now();
            }
        });
        let s2 = stop.clone();
        let t_env = std::thread::spawn(move || {
            while !s2.load(SeqCst) {
                crate::process::hold_env_lock(true);
                crate::heap::KernelPages::with(|pages| {
                    if let Some(b) = crate::heap::HEAP.alloc(crate::heap::test_grant(), &CSys, pages, 64, niji_rt::heap::ALIGN) {
                        let _ = crate::heap::HEAP.free(&CSys, pages, b.addr);
                    }
                });
                crate::process::hold_env_lock(false);
                std::thread::yield_now();
            }
        });
        for _ in 0..12 {
            let pid = super::fork().expect("stress fork");
            if pid == 0 {
                let ok = crate::heap::KernelPages::with(|pages| {
                    crate::heap::HEAP
                        .alloc(crate::heap::test_grant(), &CSys, pages, 64, niji_rt::heap::ALIGN)
                        .is_some_and(|b| crate::heap::HEAP.free(&CSys, pages, b.addr).is_ok())
                });
                CSys.exit_group(if ok { 0 } else { 1 });
            }
            assert_eq!(reap_with_guard(pid), (0, 0), "stress fork child failed or deadlocked");
        }
        stop.store(true, SeqCst);
        t_setxid.join().expect("t_setxid");
        t_env.join().expect("t_env");
    }

    /// Clauses: s18_2_c_1_3 (D-18.6): `fork` does not walk or park vanished threads' per-thread
    /// heap caches in the child (those caches may be mid-mutation across `fork`).
    #[test]
    fn fork_does_not_park_other_threads_heap_caches() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        niji_rt::thread::mode::leave();
        let ready = std::sync::Arc::new(AtomicBool::new(false));
        let done = std::sync::Arc::new(AtomicBool::new(false));
        let cache_id = std::sync::Arc::new(AtomicU64::new(0));
        let (r, d, cid) = (ready.clone(), done.clone(), cache_id.clone());
        let worker = std::thread::spawn(move || {
            let (b, id) = crate::heap::KernelPages::with(|pages| {
                let b = crate::heap::HEAP.alloc(crate::heap::test_grant(), &CSys, pages, 48, niji_rt::heap::ALIGN).expect("worker alloc");
                let id = crate::heap::HEAP.own_cache_id(pages);
                (b, id)
            });
            cid.store(id, SeqCst);
            r.store(true, SeqCst);
            while !d.load(SeqCst) {
                std::thread::sleep(core::time::Duration::from_millis(1));
            }
            let _ = crate::heap::KernelPages::with(|pages| crate::heap::HEAP.free(&CSys, pages, b.addr));
        });
        assert!(wait_flag(&ready), "worker did not initialise heap cache");
        let other_id = cache_id.load(SeqCst);
        assert_ne!(other_id, 0, "worker has its own heap cache");
        let pid = super::fork().expect("fork");
        if pid == 0 {
            let mut parked = [0u64; 128];
            let n = crate::heap::KernelPages::with(|pages| crate::heap::HEAP.parked_ids(pages, &mut parked));
            let was_parked = parked[..n.min(parked.len())].contains(&other_id);
            if was_parked {
                CSys.exit_group(1);
            }
            let ok = crate::heap::KernelPages::with(|pages| {
                crate::heap::HEAP
                    .alloc(crate::heap::test_grant(), &CSys, pages, 48, niji_rt::heap::ALIGN)
                    .is_some_and(|b| crate::heap::HEAP.free(&CSys, pages, b.addr).is_ok())
            });
            CSys.exit_group(if ok { 0 } else { 2 });
        }
        let end = reap_with_guard(pid);
        done.store(true, SeqCst);
        worker.join().expect("worker");
        assert_eq!(end, (0, 0), "child: 1 vanished thread's cache was parked, 2 child alloc failed");
    }

    /// Clauses: s18_2_c_1_3, s18_2_c_2 (D-22.38): fork and `_Fork` children never deadlock on
    /// `GAI_CONF` or `RESOLV_CONF` held by vanished threads.
    #[test]
    fn fork_child_resets_legacy_config_locks() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        niji_rt::thread::mode::leave();
        // 1. GAI_CONF locked by a background thread.
        let held = std::sync::Arc::new(AtomicBool::new(false));
        let release = std::sync::Arc::new(AtomicBool::new(false));
        let (h, rel) = (held.clone(), release.clone());
        let t_gai = std::thread::spawn(move || {
            let _g = niji_legacy::gai::GAI_CONF.lock(&CSys);
            h.store(true, SeqCst);
            while !rel.load(SeqCst) {
                std::thread::sleep(core::time::Duration::from_millis(1));
            }
        });
        assert!(wait_flag(&held), "t_gai did not acquire GAI_CONF lock");
        for raw in [true, false] {
            let pid = if raw { super::fork_raw() } else { super::fork() }.expect("fork");
            if pid == 0 {
                if niji_legacy::gai::GAI_CONF.is_locked() {
                    CSys.exit_group(1);
                }
                let p = crate::heap::KernelPages::with(|pages| niji_legacy::gai::GAI_CONF.policy(&CSys, pages, b"/nonexistent-niji-gai\0"));
                CSys.exit_group(if p == niji::names::sort::Policy::DEFAULT { 0 } else { 2 });
            }
            assert_eq!(reap_with_guard(pid), (0, 0), "GAI_CONF lock in child (raw={raw})");
        }
        release.store(true, SeqCst);
        t_gai.join().expect("t_gai");

        // 2. RESOLV_CONF locked by a background thread.
        let held = std::sync::Arc::new(AtomicBool::new(false));
        let release = std::sync::Arc::new(AtomicBool::new(false));
        let (h, rel) = (held.clone(), release.clone());
        let t_res = std::thread::spawn(move || {
            let _g = niji_legacy::resolv_compat::RESOLV_CONF.lock(&CSys);
            h.store(true, SeqCst);
            while !rel.load(SeqCst) {
                std::thread::sleep(core::time::Duration::from_millis(1));
            }
        });
        assert!(wait_flag(&held), "t_res did not acquire RESOLV_CONF lock");
        for raw in [true, false] {
            let pid = if raw { super::fork_raw() } else { super::fork() }.expect("fork");
            if pid == 0 {
                if niji_legacy::resolv_compat::RESOLV_CONF.is_locked() {
                    CSys.exit_group(1);
                }
                let g = niji_legacy::resolv_compat::RESOLV_CONF.generation(&CSys, b"/nonexistent-niji-resolv\0");
                CSys.exit_group(if g >= 1 { 0 } else { 2 });
            }
            assert_eq!(reap_with_guard(pid), (0, 0), "RESOLV_CONF lock in child (raw={raw})");
        }
        release.store(true, SeqCst);
        t_res.join().expect("t_res");
    }

    /// Clauses: s18_2_c_1_3, s18_2_c_2 (no spec clause for internal locale arena): `_Fork`
    /// discards torn `(PERM_NEXT, PERM_END)` when a vanished thread held `PERM_LOCK`, and
    /// multithreaded `fork` keeps `locale::perm_place` consistent across chunk growth.
    #[test]
    fn locale_perm_place_across_multithreaded_fork() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        niji_rt::thread::mode::leave();
        let warm = crate::locale::perm_place(16, 8).expect("warm perm_place").addr();
        // 1. `_Fork` while another thread holds PERM_LOCK with torn bounds.
        let held = std::sync::Arc::new(AtomicBool::new(false));
        let release = std::sync::Arc::new(AtomicBool::new(false));
        let (h, rel) = (held.clone(), release.clone());
        let t_torn = std::thread::spawn(move || {
            let _g = crate::locale::PERM_LOCK.lock(&CSys);
            let saved = crate::locale::perm_bounds();
            crate::locale::set_perm_bounds(warm, warm.saturating_add(1 << 30));
            h.store(true, SeqCst);
            while !rel.load(SeqCst) {
                std::thread::sleep(core::time::Duration::from_millis(1));
            }
            crate::locale::set_perm_bounds(saved.0, saved.1);
        });
        assert!(wait_flag(&held), "t_torn did not acquire PERM_LOCK");
        let pid = super::fork_raw().expect("_Fork");
        if pid == 0 {
            if crate::locale::PERM_LOCK.is_locked() {
                CSys.exit_group(1);
            }
            if crate::locale::perm_bounds() != (0, 0) {
                CSys.exit_group(2);
            }
            let Ok(at) = crate::locale::perm_place(64, 8) else { CSys.exit_group(3) };
            for b in crate::tb::permanent_uninit_slice::<u8>(at, 64).unwrap_or(&mut []) {
                b.write(0x5a);
            }
            CSys.exit_group(0);
        }
        let end = reap_with_guard(pid);
        release.store(true, SeqCst);
        t_torn.join().expect("t_torn");
        assert_eq!(end, (0, 0), "_Fork child: 1 lock held, 2 torn bounds kept, 3 perm_place failed");

        // 2. Concurrent `perm_place` across bounded chunk growth + `fork`.
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        let t_grow = std::thread::spawn(move || {
            for _ in 0..32 {
                if s.load(SeqCst) {
                    break;
                }
                if let Ok(at) = crate::locale::perm_place(2048, 8) {
                    for b in crate::tb::permanent_uninit_slice::<u8>(at, 2048).unwrap_or(&mut []) {
                        b.write(0xa5);
                    }
                }
                std::thread::sleep(core::time::Duration::from_millis(1));
            }
        });
        for _ in 0..8 {
            let pid = super::fork().expect("fork");
            if pid == 0 {
                let Ok(at) = crate::locale::perm_place(256, 8) else { CSys.exit_group(1) };
                for b in crate::tb::permanent_uninit_slice::<u8>(at, 256).unwrap_or(&mut []) {
                    b.write(0x3c);
                }
                CSys.exit_group(0);
            }
            assert_eq!(reap_with_guard(pid), (0, 0), "concurrent perm_place fork child failed");
        }
        stop.store(true, SeqCst);
        t_grow.join().expect("t_grow");
    }

    /// Clauses: s18_2_c_1_3, s18_2_c_2 (D-18.6): a `flockfile` lock held by the forking thread
    /// stays held in the child remapped to the child's TID with depth preserved, a vanished
    /// thread's stream lock is freed, and `stdio_compat::FLUSHING` is reset in a `_Fork` child.
    #[test]
    fn flockfile_held_by_forking_thread_and_flushing_reset() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        niji_rt::thread::mode::leave();
        let mine = crate::stdio::fopen(crate::heap::test_grant(), Ok(niji_kernel::kpath!("/dev/null")), Ok(b"w")).expect("fopen mine");
        let other = crate::stdio::fopen(crate::heap::test_grant(), Ok(niji_kernel::kpath!("/dev/null")), Ok(b"w")).expect("fopen other");
        let held = std::sync::Arc::new(AtomicBool::new(false));
        let release = std::sync::Arc::new(AtomicBool::new(false));
        let (h, rel) = (held.clone(), release.clone());
        let t_other = std::thread::spawn(move || {
            crate::stdio::flockfile(other);
            h.store(true, SeqCst);
            while !rel.load(SeqCst) {
                std::thread::sleep(core::time::Duration::from_millis(1));
            }
            crate::stdio::funlockfile(other);
        });
        assert!(wait_flag(&held), "t_other did not acquire flockfile");
        crate::stdio::flockfile(mine);
        crate::stdio::flockfile(mine);
        for raw in [false, true] {
            let pid = if raw { super::fork_raw() } else { super::fork() }.expect("fork");
            if pid == 0 {
                // Vanished thread's stream is unlocked.
                if !crate::stdio::ftrylockfile(other) {
                    CSys.exit_group(1);
                }
                crate::stdio::funlockfile(other);
                // Forking thread's stream stays held under child's TID at depth 2.
                crate::stdio::Glue::with(|glue| {
                    let file = glue.file_at(mine);
                    let Some((lock, _)) = niji_legacy::stdio_compat::parts(glue, file) else { CSys.exit_group(2) };
                    let child_tid = glue.tid();
                    let alien_tid = child_tid.wrapping_add(1).max(1);
                    if lock.try_lock(alien_tid) {
                        CSys.exit_group(3);
                    }
                    if !lock.try_lock(child_tid) {
                        CSys.exit_group(4);
                    }
                    lock.unlock(&CSys, child_tid);
                    crate::stdio::funlockfile(mine);
                    if lock.try_lock(alien_tid) {
                        CSys.exit_group(5);
                    }
                    crate::stdio::funlockfile(mine);
                    if !lock.try_lock(alien_tid) {
                        CSys.exit_group(6);
                    }
                    lock.unlock(&CSys, alien_tid);
                });
                CSys.exit_group(0);
            }
            assert_eq!(reap_with_guard(pid), (0, 0), "flockfile child (raw={raw}): 1 other held, 2 parts, 3 mine unlocked, 4 child tid mismatch, 5 depth lost, 6 still locked after 2 unlocks");
        }
        crate::stdio::funlockfile(mine);
        crate::stdio::funlockfile(mine);
        release.store(true, SeqCst);
        t_other.join().expect("t_other");
        let _ = crate::stdio::fclose(mine);
        let _ = crate::stdio::fclose(other);

        // `_Fork` while another thread is inside `fflush(NULL)` (FLUSHING == true).
        let [rd, wr] = CSys.pipe2(O_CLOEXEC).expect("pipe2");
        CSys.fcntl_int(wr, FcntlInt::SetFl, i64::from(O_NONBLOCK)).expect("set O_NONBLOCK");
        let fill = [b'x'; 4096];
        while CSys.write(wr, &fill).is_ok() {}
        while CSys.write(wr, b"x").is_ok() {}
        CSys.fcntl_int(wr, FcntlInt::SetFl, 0).expect("clear O_NONBLOCK");
        let pfp = crate::stdio::fdopen(crate::heap::test_grant(), wr.raw(), Ok(b"w")).expect("fdopen");
        crate::stdio::fputs(Ok(b"hello"), pfp, crate::stdio::Locking::Locked).expect("fputs");
        let flush_done = std::sync::Arc::new(AtomicBool::new(false));
        let fd_flag = flush_done.clone();
        let t_flush = std::thread::spawn(move || {
            let _ = crate::stdio::fflush(0, crate::stdio::Locking::Locked);
            fd_flag.store(true, SeqCst);
        });
        let mut saw_flushing = false;
        for _ in 0..5000 {
            if niji_legacy::stdio_compat::is_flushing() {
                saw_flushing = true;
                break;
            }
            if flush_done.load(SeqCst) {
                break;
            }
            std::thread::sleep(core::time::Duration::from_millis(1));
        }
        assert!(saw_flushing, "t_flush did not enter FLUSHING state");
        let pid = super::fork_raw().expect("_Fork during fflush");
        if pid == 0 {
            if niji_legacy::stdio_compat::is_flushing() {
                CSys.exit_group(10);
            }
            if !crate::stdio::ftrylockfile(pfp) {
                CSys.exit_group(11);
            }
            crate::stdio::funlockfile(pfp);
            CSys.exit_group(0);
        }
        let end = reap_with_guard(pid);
        let mut drain = [0u8; 4096];
        let _ = CSys.read(rd, &mut drain);
        t_flush.join().expect("t_flush");
        let _ = crate::stdio::fclose(pfp);
        let _ = CSys.close(rd);
        assert_eq!(end, (0, 0), "_Fork during fflush: 10 FLUSHING not reset, 11 pipe stream still locked");
    }

    /// Clauses: s18_2_c_1_3, s18_2_c_2 (D-22.38): a `_Fork` child resets
    /// `pthread::DEFAULT_ATTR_LOCK` when a vanished thread held it.
    #[test]
    fn fork_child_resets_default_attr_lock() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        niji_rt::thread::mode::leave();
        let held = std::sync::Arc::new(AtomicBool::new(false));
        let release = std::sync::Arc::new(AtomicBool::new(false));
        let (h, rel) = (held.clone(), release.clone());
        let holder = std::thread::spawn(move || {
            let _g = crate::pthread::DEFAULT_ATTR_LOCK.lock(&CSys);
            h.store(true, SeqCst);
            while !rel.load(SeqCst) {
                std::thread::sleep(core::time::Duration::from_millis(1));
            }
        });
        assert!(wait_flag(&held), "holder did not acquire DEFAULT_ATTR_LOCK");
        let pid = super::fork_raw().expect("_Fork");
        if pid == 0 {
            if crate::pthread::DEFAULT_ATTR_LOCK.is_locked() {
                CSys.exit_group(1);
            }
            let _g = crate::pthread::DEFAULT_ATTR_LOCK.lock(&CSys);
            CSys.exit_group(0);
        }
        let end = reap_with_guard(pid);
        release.store(true, SeqCst);
        holder.join().expect("holder");
        assert_eq!(end, (0, 0), "_Fork child: 1 DEFAULT_ATTR_LOCK still locked");
    }
}
