//! The §22 exports' calls (spec §22.1–§22.3, §22.6, §22.8): each export converts its C
//! arguments and makes one call here. This module joins the attribute object
//! (`niji_legacy::pthread_compat`), the thread runtime (`crate::thread`), the heap (affinity
//! copies) and the kernel.

use niji_rt::cap::Alloc;
use core::sync::atomic::{AtomicUsize, Ordering::{AcqRel, Acquire, Relaxed, Release}};

use niji_abi::ctypes::c_int;
use niji_abi::layout::{pthread_t, struct_sched_param};
use niji_kernel::errno::{Errno, KResult};
use niji_kernel::fd::Fd;
use niji_kernel::path::KStr;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{
    SchedParam, SigSet, Timespec, MAP_ANONYMOUS, MAP_PRIVATE, O_CLOEXEC, O_RDONLY, O_WRONLY, PROT_READ, PROT_WRITE,
};
use niji_legacy::pthread_compat::{self as pc, AttrWords, ATTR_WORDS};
use niji_rt::futex::Clock;
use niji_rt::sync::{MutexGuard, RawMutex};
use niji_rt::thread::{Attr, DESC_POLICY_KNOWN, DESC_PRIO_KNOWN, DESC_SCHED_EXPLICIT, PAGE};

use crate::heap;
use crate::sys::CSys;
use crate::thread::{self, JoinWait};
use crate::{conv, tb};

// ------------------------------------------------------------------------------ attributes

niji_kernel::phase! { startup(fork), zeroed;
    /// Serialises all reads and writes of [`DEFAULT_ATTR`].
    pub(crate) static DEFAULT_ATTR_LOCK: RawMutex = RawMutex::new();
}

/// The process-wide default attributes (`pthread_setattr_default_np`).
static DEFAULT_ATTR: [AtomicUsize; ATTR_WORDS] = [const { AtomicUsize::new(0) }; ATTR_WORDS];
/// Words preceding the affinity pointer word (word 6, updated only via `swap_affinity`).
const ATTR_NON_AFFINITY_WORDS: usize = ATTR_WORDS.saturating_sub(1);
static CONCURRENCY: AtomicUsize = AtomicUsize::new(0);

fn words(w: KResult<&[AtomicUsize]>) -> KResult<AttrWords<'_>> {
    w.map(AttrWords::new)
}

/// The affinity copy of an attribute object: (address of the mask, its length).
fn affinity_of(a: &AttrWords<'_>) -> Option<(usize, usize)> {
    match a.affinity_block() {
        0 => None,
        block => {
            let len = tb::with_words64(block, 1, |w| w.first().map_or(0, |w| w.load(Relaxed)));
            Some((block.wrapping_add(8), len))
        }
    }
}

fn free_block(block: usize) {
    if block != 0 {
        heap::release("free", block);
    }
}

/// A heap copy of `mask`: its length, then the bytes.
fn copy_mask(al: Alloc<'_>, mask: &[u8]) -> KResult<usize> {
    let block = heap::with_ctx(al, |c| niji_legacy::malloc_compat::malloc(c, mask.len().saturating_add(8))).map_err(|_| Errno::ENOMEM)?;
    tb::with_words64(block, 1, |w| {
        if let Some(slot) = w.first() {
            slot.store(mask.len(), Relaxed);
        }
    });
    conv::copy_mapped(core::ptr::from_ref(mask).cast::<u8>().expose_provenance(), block.wrapping_add(8), mask.len());
    Ok(block)
}

/// `pthread_attr_init`.
pub fn attr_init(w: KResult<&[AtomicUsize]>) -> KResult<()> {
    words(w)?.init();
    Ok(())
}

/// `pthread_attr_destroy`: frees the affinity copy.
pub fn attr_destroy(w: KResult<&[AtomicUsize]>) -> KResult<()> {
    let a = words(w)?;
    free_block(a.swap_affinity(0));
    Ok(())
}

/// `pthread_attr_setdetachstate`.
pub fn attr_setdetachstate(w: KResult<&[AtomicUsize]>, v: c_int) -> KResult<()> {
    words(w)?.set_detachstate(v)
}

/// `pthread_attr_getdetachstate`.
pub fn attr_getdetachstate(w: KResult<&[AtomicUsize]>) -> KResult<c_int> {
    Ok(words(w)?.detachstate())
}

/// `pthread_attr_setstacksize`.
pub fn attr_setstacksize(w: KResult<&[AtomicUsize]>, n: usize) -> KResult<()> {
    words(w)?.set_stacksize(n)
}

/// `pthread_attr_getstacksize`.
pub fn attr_getstacksize(w: KResult<&[AtomicUsize]>) -> KResult<usize> {
    Ok(words(w)?.stacksize(thread::default_stack()))
}

/// `pthread_attr_setstack`.
pub fn attr_setstack(w: KResult<&[AtomicUsize]>, addr: usize, size: usize) -> KResult<()> {
    words(w)?.set_stack(addr, size)
}

/// `pthread_attr_getstack`: (lowest address, size).
pub fn attr_getstack(w: KResult<&[AtomicUsize]>) -> KResult<(usize, usize)> {
    Ok(words(w)?.stack(thread::default_stack()))
}

/// `pthread_attr_setstackaddr`.
pub fn attr_setstackaddr(w: KResult<&[AtomicUsize]>, top: usize) -> KResult<()> {
    words(w)?.set_stackaddr(top);
    Ok(())
}

/// `pthread_attr_getstackaddr`.
pub fn attr_getstackaddr(w: KResult<&[AtomicUsize]>) -> KResult<*mut core::ffi::c_void> {
    Ok(core::ptr::with_exposed_provenance_mut(words(w)?.stackaddr()))
}

/// `pthread_attr_getstack` with its two out-parameters.
pub fn attr_getstack_out(w: KResult<&[AtomicUsize]>, addr: Option<&mut *mut core::ffi::c_void>, size: Option<&mut usize>) -> c_int {
    let r = attr_getstack(w).and_then(|(lo, n)| match (addr, size) {
        (Some(a), Some(s)) => {
            *a = core::ptr::with_exposed_provenance_mut(lo);
            *s = n;
            Ok(())
        }
        _ => Err(Errno::EINVAL),
    });
    r.err().map_or(0, Errno::get)
}

/// `pthread_attr_setguardsize`.
pub fn attr_setguardsize(w: KResult<&[AtomicUsize]>, n: usize) -> KResult<()> {
    words(w)?.set_guardsize(n);
    Ok(())
}

/// `pthread_attr_getguardsize`.
pub fn attr_getguardsize(w: KResult<&[AtomicUsize]>) -> KResult<usize> {
    Ok(words(w)?.guardsize(thread::DEFAULT_GUARD.load(Relaxed)))
}

fn priority_range(policy: c_int) -> KResult<(i32, i32)> {
    let p = u32::try_from(policy).map_err(|_| Errno::EINVAL)?;
    Ok((CSys.sched_get_priority_min(p)?, CSys.sched_get_priority_max(p)?))
}

/// `pthread_attr_setschedparam`.
pub fn attr_setschedparam(w: KResult<&[AtomicUsize]>, param: Option<&struct_sched_param>) -> KResult<()> {
    let a = words(w)?;
    let prio = param.ok_or(Errno::EINVAL)?.sched_priority;
    a.set_priority(prio, priority_range(a.policy())?)
}

/// `pthread_attr_getschedparam`.
pub fn attr_getschedparam(w: KResult<&[AtomicUsize]>) -> KResult<struct_sched_param> {
    Ok(struct_sched_param { sched_priority: words(w)?.priority() })
}

/// `pthread_attr_setschedpolicy`.
pub fn attr_setschedpolicy(w: KResult<&[AtomicUsize]>, p: c_int) -> KResult<()> {
    words(w)?.set_policy(p)
}

/// `pthread_attr_getschedpolicy`.
pub fn attr_getschedpolicy(w: KResult<&[AtomicUsize]>) -> KResult<c_int> {
    Ok(words(w)?.policy())
}

/// `pthread_attr_setinheritsched`.
pub fn attr_setinheritsched(w: KResult<&[AtomicUsize]>, v: c_int) -> KResult<()> {
    words(w)?.set_inherit(v)
}

/// `pthread_attr_getinheritsched`.
pub fn attr_getinheritsched(w: KResult<&[AtomicUsize]>) -> KResult<c_int> {
    Ok(words(w)?.inherit())
}

/// `pthread_attr_setscope`.
pub fn attr_setscope(w: KResult<&[AtomicUsize]>, v: c_int) -> KResult<()> {
    words(w)?;
    pc::check_scope(v)
}

/// `pthread_attr_getscope`: always `PTHREAD_SCOPE_SYSTEM`.
pub fn attr_getscope(w: KResult<&[AtomicUsize]>) -> KResult<c_int> {
    words(w)?;
    Ok(pc::SCOPE_SYSTEM)
}

/// `pthread_attr_setaffinity_np`: a NULL mask or size 0 removes the affinity.
pub fn attr_setaffinity(al: Alloc<'_>, w: KResult<&[AtomicUsize]>, mask: KResult<&[u8]>) -> KResult<()> {
    let a = words(w)?;
    let mask = mask.unwrap_or(&[]);
    let block = if mask.is_empty() { 0 } else { copy_mask(al, mask)? };
    free_block(a.swap_affinity(block));
    Ok(())
}

/// `pthread_attr_getaffinity_np`: the stored mask (zero-padded), or every CPU when none was
/// set; `EINVAL` if the stored mask has bits beyond `out`.
pub fn attr_getaffinity(w: KResult<&[AtomicUsize]>, out: KResult<&mut [u8]>) -> KResult<()> {
    let a = words(w)?;
    let out = out?;
    match affinity_of(&a) {
        None => conv::fill(out, 0xff),
        Some((addr, len)) => conv::with_mapped_bytes(addr, len, |stored| {
            if stored.get(out.len()..).is_some_and(|rest| rest.iter().any(|&b| b != 0)) {
                return Err(Errno::EINVAL);
            }
            conv::fill(out, 0);
            let _ = conv::copy_units(out, stored);
            Ok(())
        })?,
    }
    Ok(())
}

/// `pthread_attr_setsigmask_np`: NULL removes the mask.
pub fn attr_setsigmask(w: KResult<&[AtomicUsize]>, set: Option<&niji_abi::layout::sigset_t>) -> KResult<()> {
    words(w)?.set_sigmask(conv::sigmask(set).map(|s| s.0));
    Ok(())
}

/// `pthread_attr_getsigmask_np`: 0 with the mask, `PTHREAD_ATTR_NO_SIGMASK_NP` with an empty
/// set when none was set, or an error number.
pub fn attr_getsigmask(w: KResult<&[AtomicUsize]>, out: Option<&mut niji_abi::layout::sigset_t>) -> c_int {
    let Ok(a) = words(w) else { return Errno::EINVAL.get() };
    let Some(out) = out else { return Errno::EINVAL.get() };
    let mask = a.sigmask();
    *out = niji_legacy::signal_compat::c_set(SigSet(mask.unwrap_or(0)));
    if mask.is_some() { 0 } else { pc::NO_SIGMASK_NP }
}

/// `pthread_getattr_default_np`.
pub fn getattr_default(al: Alloc<'_>, w: KResult<&[AtomicUsize]>) -> KResult<()> {
    let w = w?;
    let _g = DEFAULT_ATTR_LOCK.lock(&CSys);
    let d = AttrWords::new(&DEFAULT_ATTR);
    let copy = affinity_of(&d).map(|(addr, len)| conv::with_mapped_bytes(addr, len, |b| copy_mask(al, b))).transpose()?;
    for (i, slot) in w.iter().enumerate().take(ATTR_NON_AFFINITY_WORDS) {
        slot.store(DEFAULT_ATTR.get(i).map_or(0, |x| x.load(Relaxed)), Relaxed);
    }
    let a = AttrWords::new(w);
    a.swap_affinity(0);
    if let Err(e) = a.set_stacksize(d.stacksize(thread::default_stack())) {
        free_block(copy.unwrap_or(0));
        return Err(e);
    }
    a.set_guardsize(d.guardsize(PAGE));
    a.swap_affinity(copy.unwrap_or(0));
    Ok(())
}

/// `pthread_setattr_default_np`: a stack address is `EINVAL`.
pub fn setattr_default(al: Alloc<'_>, w: KResult<&[AtomicUsize]>) -> KResult<()> {
    let w = w?;
    let a = AttrWords::new(w);
    if a.stackaddr() != 0 {
        return Err(Errno::EINVAL);
    }
    let copy = affinity_of(&a).map(|(addr, len)| conv::with_mapped_bytes(addr, len, |b| copy_mask(al, b))).transpose()?;
    let old = {
        let _g = DEFAULT_ATTR_LOCK.lock(&CSys);
        let d = AttrWords::new(&DEFAULT_ATTR);
        let old = d.swap_affinity(copy.unwrap_or(0));
        for (i, slot) in DEFAULT_ATTR.iter().enumerate().take(ATTR_NON_AFFINITY_WORDS) {
            slot.store(w.get(i).map_or(0, |x| x.load(Relaxed)), Relaxed);
        }
        let size = a.stacksize(0);
        if size != 0 {
            thread::DEFAULT_STACK.store(size, Release);
        }
        thread::DEFAULT_GUARD.store(a.guardsize(PAGE), Release);
        old
    };
    free_block(old);
    Ok(())
}

/// `pthread_getconcurrency`: the hint last set (XSI; no effect, ⚑ HIST).
pub fn getconcurrency() -> c_int {
    c_int::try_from(CONCURRENCY.load(Relaxed)).unwrap_or(0)
}

/// `pthread_setconcurrency`: `EINVAL` for a negative hint.
pub fn setconcurrency(n: c_int) -> KResult<()> {
    CONCURRENCY.store(usize::try_from(n).map_err(|_| Errno::EINVAL)?, Relaxed);
    Ok(())
}

/// `pthread_getattr_np`: the running thread's actual attributes into a fresh attribute
/// object (the caller destroys it).
pub fn getattr_np(al: Alloc<'_>, t: pthread_t, w: KResult<&[AtomicUsize]>) -> KResult<()> {
    let tp = usize::try_from(t.0).map_err(|_| Errno::ESRCH)?;
    thread::with_find(tp, |d| {
        let tid = thread::tid_of(tp)?;
        let a = words(w)?;
        a.init();
        if d.join.load(Acquire) == niji_rt::thread::DETACHED {
            a.set_detachstate(pc::CREATE_DETACHED)?;
        }
        let (lo, size, guard) = match d.stack_size.load(Acquire) {
            0 => {
                // The initial thread (or one the host C library made): from the maps (§22.2).
                let here = core::ptr::from_ref(&tid).expose_provenance();
                // Without `/proc` the stack cannot be found: the read's error (ENOENT).
                let maps = niji::system::read_file(&CSys, b"/proc/self/maps\0")?;
                let cur = CSys.prlimit(0, niji_kernel::uapi::RLIMIT_STACK, None).map_or(u64::MAX, |r| r.cur);
                let (top, size) = pc::main_stack(&maps, here, cur).ok_or(Errno::ENOENT)?;
                (top.saturating_sub(size), size, 0)
            }
            size => (d.stack_lo.load(Acquire), size, d.guard.load(Acquire)),
        };
        a.set_stack(lo, size.max(niji_rt::thread::STACK_MIN))?;
        a.set_guardsize(guard);
        // Scheduling as libniji keeps it, known or not: no system call (D-22.35).
        let (policy, prio) = {
            let _g = SCHED.lock(&CSys);
            (d.sched_policy.load(Relaxed), d.sched_prio.load(Relaxed))
        };
        a.set_policy_kept(policy);
        a.set_priority(prio, (prio, prio))?;
        if d.has(DESC_SCHED_EXPLICIT) {
            a.set_inherit(pc::EXPLICIT_SCHED)?;
        }
        // No such call (a seccomp filter answering ENOSYS): the affinity stays unset, as on a fresh
        // attribute object; any other error is the caller's (D-22.40).
        let mut mask = [0u8; 128];
        match CSys.sched_getaffinity(tid, &mut mask) {
            Ok(n) => {
                a.swap_affinity(copy_mask(al, mask.get(..n).unwrap_or(&mask))?);
            }
            Err(Errno::ENOSYS) => {}
            Err(e) => return Err(e),
        }
        Ok(())
    })
    .ok_or(Errno::ESRCH)?
}

fn copy_words(al: Alloc<'_>, src: &[AtomicUsize], dst: &[AtomicUsize]) -> KResult<()> {
    let s = AttrWords::new(src);
    let copy = affinity_of(&s).map(|(mask, len)| conv::with_mapped_bytes(mask, len, |b| copy_mask(al, b))).transpose()?;
    for (d, s) in dst.iter().zip(src).take(ATTR_NON_AFFINITY_WORDS) {
        d.store(s.load(Relaxed), Relaxed);
    }
    AttrWords::new(dst).swap_affinity(copy.unwrap_or(0));
    Ok(())
}

/// A private copy of an attribute object, `None` copying the process-wide defaults (a
/// `SIGEV_THREAD` timer keeps its `sigev_notify_attributes` this way, §23.4, since the caller
/// may destroy them after `timer_create`). The affinity mask is copied too; `ENOMEM` without
/// memory for it. [`attr_release`] frees the copy's mask.
pub(crate) fn attr_copy(al: Alloc<'_>, src: Option<&[AtomicUsize]>, dst: &[AtomicUsize]) -> KResult<()> {
    match src {
        Some(s) => copy_words(al, s, dst),
        None => {
            let _g = DEFAULT_ATTR_LOCK.lock(&CSys);
            copy_words(al, &DEFAULT_ATTR, dst)
        }
    }
}

/// Release what [`attr_copy`] allocated.
pub(crate) fn attr_release(w: &[AtomicUsize]) {
    free_block(AttrWords::new(w).swap_affinity(0));
}

/// The thread attributes an attribute object (or an [`attr_copy`]) describes.
pub(crate) fn attr_decode(w: &[AtomicUsize]) -> Attr {
    let a = AttrWords::new(w);
    a.decode(affinity_of(&a))
}

// ------------------------------------------------------------------------------ lifecycle

/// Snapshot [`DEFAULT_ATTR`] under [`DEFAULT_ATTR_LOCK`] and start the thread.
fn create_default(start: usize, arg: usize, c11: bool) -> KResult<usize> {
    let g = DEFAULT_ATTR_LOCK.lock(&CSys);
    let d = AttrWords::new(&DEFAULT_ATTR);
    if d.affinity_block() != 0 {
        return create_default_with_affinity(g, start, arg, c11);
    }
    let a = d.decode(None);
    drop(g);
    thread::create(&a, start, arg, c11)
}

/// Clone a default affinity mask while holding [`DEFAULT_ATTR_LOCK`], then run `thread::create`
/// (whose start handshake waits for the child to finish reading the mask before returning).
#[cold]
#[inline(never)]
fn create_default_with_affinity(g: MutexGuard<'_, CSys>, start: usize, arg: usize, c11: bool) -> KResult<usize> {
    let d = AttrWords::new(&DEFAULT_ATTR);
    let mut stack_buf = [0u8; 128];
    let (a, mapped) = match affinity_of(&d) {
        None => (d.decode(None), None),
        Some((addr, len)) => conv::with_mapped_bytes(addr, len, |src| {
            if len <= stack_buf.len() {
                if let Some(dst) = stack_buf.get_mut(..len) {
                    let _ = conv::copy_units(dst, src);
                }
                let ptr = stack_buf.as_ptr().expose_provenance();
                Ok((d.decode(Some((ptr, len))), None))
            } else {
                let mut reg = CSys
                    .mmap(0, len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, None, 0)
                    .map_err(|_| Errno::EAGAIN)?;
                let Some(dst) = conv::region_bytes(&mut reg) else {
                    let _ = CSys.munmap(reg);
                    return Err(Errno::EAGAIN);
                };
                let _ = conv::copy_units(dst, src);
                let map_addr = reg.addr();
                Ok((d.decode(Some((map_addr, len))), Some(reg)))
            }
        })?,
    };
    drop(g);
    let res = thread::create(&a, start, arg, c11);
    if let Some(reg) = mapped {
        let _ = CSys.munmap(reg);
    }
    core::hint::black_box(&stack_buf);
    res
}

/// Spawn a new POSIX thread running the given entry routine.
pub fn create(attr: KResult<Option<&[AtomicUsize]>>, start: usize, arg: usize) -> KResult<pthread_t> {
    if start == 0 {
        return Err(Errno::EINVAL);
    }
    let tp = match attr? {
        Some(w) => {
            let a = AttrWords::new(w);
            thread::create(&a.decode(affinity_of(&a)), start, arg, false)?
        }
        None => create_default(start, arg, false)?,
    };
    Ok(pthread_t(u64::try_from(tp).unwrap_or(0)))
}

/// Return the opaque handle of the calling POSIX thread.
pub fn self_id() -> pthread_t {
    pthread_t(u64::try_from(tb::tp()).unwrap_or(0))
}

/// Return non-zero if two thread handles identify the same thread.
pub fn equal(a: pthread_t, b: pthread_t) -> c_int {
    c_int::from(a.0 == b.0)
}

fn tp_of(t: pthread_t) -> KResult<usize> {
    usize::try_from(t.0).map_err(|_| Errno::ESRCH)
}

/// `pthread_join` and its forms: the result as a pointer value.
pub fn join(t: pthread_t, how: JoinWait<'_>) -> KResult<*mut core::ffi::c_void> {
    let r = thread::join(tp_of(t)?, how)?;
    Ok(core::ptr::with_exposed_provenance_mut(r))
}

/// Block until the target thread exits and collect its return value.
pub fn join_block(t: pthread_t) -> KResult<*mut core::ffi::c_void> {
    join(t, JoinWait::Block)
}

/// Collect an already-exited thread without blocking, or return `EBUSY`.
pub fn join_try(t: pthread_t) -> KResult<*mut core::ffi::c_void> {
    join(t, JoinWait::Try)
}

/// `pthread_timedjoin_np` (`CLOCK_REALTIME`); NULL waits without limit.
pub fn join_timed(t: pthread_t, at: Option<&Timespec>) -> KResult<*mut core::ffi::c_void> {
    join_clock(t, 0, at)
}

/// `pthread_clockjoin_np`: `CLOCK_REALTIME` or `CLOCK_MONOTONIC`.
pub fn join_clock(t: pthread_t, clock: c_int, at: Option<&Timespec>) -> KResult<*mut core::ffi::c_void> {
    let c = clock_of(clock)?;
    match at {
        None => join(t, JoinWait::Block),
        // An invalid tv_nsec is checked by `join` only when the thread still runs.
        Some(ts) => join(t, JoinWait::Until(c, ts)),
    }
}

/// The clock of a timed wait (§22.4–§22.5).
pub fn clock_of(clock: c_int) -> KResult<Clock> {
    match clock {
        0 => Ok(Clock::Realtime),
        1 => Ok(Clock::Monotonic),
        _ => Err(Errno::EINVAL),
    }
}

/// Mark a thread so its resources are reclaimed automatically on exit.
pub fn detach(t: pthread_t) -> KResult<()> {
    thread::detach(tp_of(t)?)
}

/// `pthread_exit`: the cleanup buffers, then the thread's exit sequence.
pub fn exit(v: usize) -> ! {
    crate::cancel::unwind(v)
}

// ------------------------------------------------------------------------------ C11 threads

/// Spawn a new C11 thread and store its handle in `out`.
pub fn thrd_create(out: Option<&mut niji_abi::layout::thrd_t>, start: usize, arg: usize) -> c_int {
    let r = (|| {
        let out = out.ok_or(Errno::EINVAL)?;
        if start == 0 {
            return Err(Errno::EINVAL);
        }
        let tp = create_default(start, arg, true)?;
        *out = niji_abi::layout::thrd_t(u64::try_from(tp).unwrap_or(0));
        Ok(())
    })();
    pc::c11_create_code(r)
}

/// Wait for a C11 thread to finish and optionally store its exit code.
pub fn thrd_join(t: niji_abi::layout::thrd_t, res: Option<&mut c_int>) -> c_int {
    let r = thread::join(usize::try_from(t.0).unwrap_or(0), JoinWait::Block).map(|v| {
        if let Some(res) = res {
            // A C11 start routine returns `int`: the low 32 bits.
            *res = c_int::from_ne_bytes(u32::try_from(v & 0xffff_ffff).unwrap_or(0).to_ne_bytes());
        }
    });
    pc::c11_code(r)
}

/// Mark a C11 thread for automatic resource cleanup upon termination.
pub fn thrd_detach(t: niji_abi::layout::thrd_t) -> c_int {
    pc::c11_code(thread::detach(usize::try_from(t.0).unwrap_or(0)))
}

/// Terminate the calling C11 thread with an integer status code.
pub fn thrd_exit(res: c_int) -> ! {
    crate::cancel::unwind(usize::from_ne_bytes(i64::from(res).to_ne_bytes()))
}

/// Return the C11 handle identifying the calling thread.
pub fn thrd_current() -> niji_abi::layout::thrd_t {
    niji_abi::layout::thrd_t(self_id().0)
}

/// Return non-zero if two C11 handles refer to the same thread.
pub fn thrd_equal(a: niji_abi::layout::thrd_t, b: niji_abi::layout::thrd_t) -> c_int {
    c_int::from(a.0 == b.0)
}

/// `thrd_sleep`: 0, -1 if interrupted (the rest stored), another negative value on error.
pub fn thrd_sleep(d: *const Timespec, rem: *mut Timespec) -> c_int {
    if d.is_null() {
        return -2;
    }
    match crate::raw::clock_nanosleep(0, 0, d, rem) {
        Ok(()) => 0,
        Err(Errno::EINTR) => -1,
        Err(_) => -2,
    }
}

/// `pthread_yield`: 0.
pub fn yield_now() -> c_int {
    CSys.sched_yield();
    0
}

/// Voluntarily relinquish the processor to another runnable thread.
pub fn thrd_yield() {
    CSys.sched_yield();
}

/// `pthread_kill_other_threads_np`: a no-op kept for binary compatibility (⚑ COMPAT).
pub fn no_op() {}

// ------------------------------------------------------------------------------ keys

/// Allocate a process-wide thread-specific storage slot with optional destructor.
pub fn key_create(dtor: usize) -> KResult<niji_abi::layout::pthread_key_t> {
    let k = thread::KEYS.create(dtor).ok_or(Errno::EAGAIN)?;
    Ok(niji_abi::layout::pthread_key_t(u32::try_from(k).map_err(|_| Errno::EAGAIN)?))
}

/// Release a thread-specific storage slot without invoking destructors.
pub fn key_delete(k: niji_abi::layout::pthread_key_t) -> KResult<()> {
    if thread::KEYS.delete(usize::try_from(k.0).unwrap_or(usize::MAX)) { Ok(()) } else { Err(Errno::EINVAL) }
}

/// `pthread_getspecific`: NULL for no value (or no memory for the thread's area).
pub fn getspecific(k: niji_abi::layout::pthread_key_t) -> *mut core::ffi::c_void {
    let v = thread::with_specific(|s| s.get(&thread::KEYS, usize::try_from(k.0).unwrap_or(usize::MAX))).unwrap_or(0);
    core::ptr::with_exposed_provenance_mut(v)
}

/// Bind a pointer value to a TLS slot for the calling thread.
pub fn setspecific(k: niji_abi::layout::pthread_key_t, v: usize) -> KResult<()> {
    if thread::with_specific(|s| s.set(&thread::KEYS, usize::try_from(k.0).unwrap_or(usize::MAX), v))? { Ok(()) } else { Err(Errno::EINVAL) }
}

/// Allocate a C11 thread-specific storage slot with optional destructor.
pub fn tss_create(out: Option<&mut niji_abi::layout::tss_t>, dtor: usize) -> c_int {
    let r = out.ok_or(Errno::EINVAL).and_then(|o| key_create(dtor).map(|k| *o = niji_abi::layout::tss_t(k.0)));
    pc::c11_code(r)
}

/// Store a per-thread pointer value in a C11 storage slot.
pub fn tss_set(k: niji_abi::layout::tss_t, v: usize) -> c_int {
    pc::c11_code(setspecific(niji_abi::layout::pthread_key_t(k.0), v))
}

/// Read the calling thread's pointer value from a C11 storage slot.
pub fn tss_get(k: niji_abi::layout::tss_t) -> *mut core::ffi::c_void {
    getspecific(niji_abi::layout::pthread_key_t(k.0))
}

/// Release a C11 thread-specific storage slot.
pub fn tss_delete(k: niji_abi::layout::tss_t) {
    let _ = key_delete(niji_abi::layout::pthread_key_t(k.0));
}

// ------------------------------------------------------------------------------ naming, scheduling

/// `pthread_setname_np`: at most 15 bytes (`ERANGE`).
pub fn setname(t: pthread_t, name: KResult<&[u8]>) -> KResult<()> {
    let comm = pc::comm(name?)?;
    let tp = tp_of(t)?;
    if tp == tb::tp() {
        return CSys.prctl_set_name(&comm);
    }
    let tid = thread::tid_of(tp)?;
    let path = pc::comm_path(tid);
    let fd = CSys.openat(Fd::CWD, KStr::from_nul_terminated(path.get(..=path.iter().position(|&b| b == 0).unwrap_or(0)).unwrap_or(&[]))?, O_WRONLY | O_CLOEXEC, 0)?;
    let len = comm.iter().position(|&b| b == 0).unwrap_or(16);
    let r = CSys.write(fd, comm.get(..len).unwrap_or(&[]));
    let _ = CSys.close(fd);
    r.map(drop)
}

/// `pthread_getname_np`: `ERANGE` for a buffer under 16 bytes.
pub fn getname(t: pthread_t, out: KResult<&mut [u8]>) -> KResult<()> {
    let out = out?;
    if out.len() < 16 {
        return Err(Errno::ERANGE);
    }
    let tp = tp_of(t)?;
    let name = if tp == tb::tp() {
        CSys.prctl_get_name()?
    } else {
        let tid = thread::tid_of(tp)?;
        let path = pc::comm_path(tid);
        let fd = CSys.openat(Fd::CWD, KStr::from_nul_terminated(path.get(..=path.iter().position(|&b| b == 0).unwrap_or(0)).unwrap_or(&[]))?, O_RDONLY | O_CLOEXEC, 0)?;
        let mut buf = [0u8; 16];
        let r = CSys.read(fd, &mut buf);
        let _ = CSys.close(fd);
        let n = r?;
        let mut name = [0u8; 16];
        let text = buf.get(..n).unwrap_or(&[]);
        let text = text.strip_suffix(b"\n").unwrap_or(text);
        let _ = conv::copy_units(&mut name[..15], text);
        name
    };
    conv::fill(out, 0);
    let len = name.iter().position(|&b| b == 0).unwrap_or(15);
    let _ = conv::copy_units(out, name.get(..len).unwrap_or(&[]));
    Ok(())
}

/// Update the scheduling policy and priority of a target thread.
pub fn setschedparam(t: pthread_t, policy: c_int, param: Option<&struct_sched_param>) -> KResult<()> {
    let tp = tp_of(t)?;
    let tid = thread::tid_of(tp)?;
    let p = param.ok_or(Errno::EINVAL)?;
    thread::with_find(tp, |d| {
        let _g = SCHED.lock(&CSys);
        CSys.sched_setscheduler(tid, u32::try_from(policy).map_err(|_| Errno::EINVAL)?, &SchedParam { priority: p.sched_priority })?;
        d.sched_policy.store(policy, Relaxed);
        d.sched_prio.store(p.sched_priority, Relaxed);
        d.flags.fetch_or(DESC_POLICY_KNOWN | DESC_PRIO_KNOWN, AcqRel);
        Ok(())
    })
    .ok_or(Errno::ESRCH)?
}

/// The lock over every thread's scheduling record (D-22.35): a change and its record, or a
/// lookup and its record, are one step.
pub(crate) static SCHED: niji_rt::sync::GroupMutex<{ niji_rt::sync::group::SCHED }> = niji_rt::sync::GroupMutex::new();

/// `pthread_getschedparam`: (policy, parameters), from the thread's record; a part libniji
/// neither set nor learned yet is asked of the kernel once and kept (D-22.35).
pub fn getschedparam(t: pthread_t) -> KResult<(c_int, struct_sched_param)> {
    let tp = tp_of(t)?;
    let tid = thread::tid_of(tp)?;
    thread::with_find(tp, |d| {
        let _g = SCHED.lock(&CSys);
        if !d.has(DESC_POLICY_KNOWN) {
            let policy = CSys.sched_getscheduler(tid)?;
            d.sched_policy.store(c_int::try_from(policy).map_err(|_| Errno::EINVAL)?, Relaxed);
            d.flags.fetch_or(DESC_POLICY_KNOWN, AcqRel);
        }
        if !d.has(DESC_PRIO_KNOWN) {
            d.sched_prio.store(CSys.sched_getparam(tid)?.priority, Relaxed);
            d.flags.fetch_or(DESC_PRIO_KNOWN, AcqRel);
        }
        Ok((d.sched_policy.load(Relaxed), struct_sched_param { sched_priority: d.sched_prio.load(Relaxed) }))
    })
    .ok_or(Errno::ESRCH)?
}

/// Query the scheduling class and priority of a target thread.
pub fn getschedparam_out(t: pthread_t, policy: Option<&mut c_int>, param: Option<&mut struct_sched_param>) -> c_int {
    let r = getschedparam(t).and_then(|(p, q)| match (policy, param) {
        (Some(a), Some(b)) => {
            *a = p;
            *b = q;
            Ok(())
        }
        _ => Err(Errno::EINVAL),
    });
    r.err().map_or(0, Errno::get)
}

/// Change the scheduling priority of a target thread without changing policy.
pub fn setschedprio(t: pthread_t, prio: c_int) -> KResult<()> {
    let tp = tp_of(t)?;
    let tid = thread::tid_of(tp)?;
    thread::with_find(tp, |d| {
        let _g = SCHED.lock(&CSys);
        CSys.sched_setparam(tid, &SchedParam { priority: prio })?;
        d.sched_prio.store(prio, Relaxed);
        d.flags.fetch_or(DESC_PRIO_KNOWN, AcqRel);
        Ok(())
    })
    .ok_or(Errno::ESRCH)?
}

/// Restrict which CPU cores a target thread may run on.
pub fn setaffinity(t: pthread_t, mask: KResult<&[u8]>) -> KResult<()> {
    let tid = thread::tid_of(tp_of(t)?)?;
    CSys.sched_setaffinity(tid, mask?)
}

/// `pthread_getaffinity_np`: the rest of the caller's mask is cleared.
pub fn getaffinity(t: pthread_t, out: KResult<&mut [u8]>) -> KResult<()> {
    let tid = thread::tid_of(tp_of(t)?)?;
    let out = out?;
    let n = CSys.sched_getaffinity(tid, out)?;
    if let Some(rest) = out.get_mut(n..) {
        conv::fill(rest, 0);
    }
    Ok(())
}

/// Obtain the per-thread CPU-time clock identifier for `clock_gettime`.
pub fn getcpuclockid(t: pthread_t) -> KResult<c_int> {
    Ok(pc::thread_cpuclock(thread::tid_of(tp_of(t)?)?))
}

/// `gettid`: the thread block's word in a thread libniji runs (D-22.9).
pub fn gettid() -> c_int {
    thread::own_tid()
}

// ------------------------------------------------------------------------------ cancellation, signals

/// Request asynchronous or deferred termination of a target thread.
pub fn cancel(t: pthread_t) -> KResult<()> {
    crate::cancel::request(tp_of(t)?)
}

/// Deliver a POSIX signal to a specific thread in the current process.
pub fn kill(t: pthread_t, sig: c_int) -> KResult<()> {
    crate::cancel::kill(tp_of(t)?, sig)
}

/// `pthread_sigqueue` (the value as `union sigval`, one word).
pub fn sigqueue(t: pthread_t, sig: c_int, value: usize) -> KResult<()> {
    crate::cancel::sigqueue(tp_of(t)?, sig, u64::try_from(value).unwrap_or(0))
}

#[cfg(test)]
#[allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    reason = "test assertions"
)]
mod tests {
    use core::sync::atomic::{AtomicBool, Ordering::SeqCst};

    use niji_rt::futex::Scope;

    use super::*;

    /// Serialise tests that mutate process-wide `DEFAULT_ATTR`.
    static TEST_SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    static CHILD_AFFINITY: [AtomicUsize; 16] = [const { AtomicUsize::new(0) }; 16];
    static CHILD_AFFINITY_LEN: AtomicUsize = AtomicUsize::new(0);

    fn new_attr() -> [AtomicUsize; ATTR_WORDS] {
        let w = [const { AtomicUsize::new(0) }; ATTR_WORDS];
        attr_init(Ok(&w)).expect("attr_init");
        w
    }

    struct DefaultRestore([AtomicUsize; ATTR_WORDS]);

    impl DefaultRestore {
        fn save() -> Self {
            let saved = [const { AtomicUsize::new(0) }; ATTR_WORDS];
            getattr_default(heap::test_grant(), Ok(&saved)).expect("save default attr");
            Self(saved)
        }
    }

    impl Drop for DefaultRestore {
        fn drop(&mut self) {
            let _ = setattr_default(heap::test_grant(), Ok(&self.0));
            let _ = attr_destroy(Ok(&self.0));
        }
    }

    extern "C" fn noop_start(_: usize) -> usize {
        0
    }

    extern "C" fn noop_c11(_: usize) -> c_int {
        0
    }

    extern "C" fn record_affinity_start(_: usize) -> usize {
        let mut got = [0u8; 128];
        match CSys.sched_getaffinity(0, &mut got) {
            Ok(n) => {
                for (i, chunk) in got.as_chunks::<8>().0.iter().enumerate() {
                    CHILD_AFFINITY[i].store(usize::from_ne_bytes(*chunk), Release);
                }
                CHILD_AFFINITY_LEN.store(n, Release);
                1
            }
            Err(_) => 0,
        }
    }

    extern "C" fn record_affinity_c11(_: usize) -> c_int {
        if record_affinity_start(0) == 1 { 1 } else { 0 }
    }

    fn allowed_cpu() -> usize {
        let mut allowed = [0u8; 128];
        let n = CSys.sched_getaffinity(0, &mut allowed).expect("sched_getaffinity");
        for cpu in 0..(n * 8).min(1024) {
            if (allowed[cpu / 8] & (1u8 << (cpu % 8))) != 0 {
                return cpu;
            }
        }
        panic!("at least one allowed CPU");
    }

    fn assert_blocked_by_default_attr_lock(label: &str, op: impl FnOnce() + Send + 'static) {
        let done = std::sync::Arc::new(AtomicBool::new(false));
        let d = done.clone();
        DEFAULT_ATTR_LOCK.lock_raw(&CSys, Scope::Private);
        let t = std::thread::spawn(move || {
            op();
            d.store(true, SeqCst);
        });
        let mut contended = false;
        for _ in 0..2000 {
            if DEFAULT_ATTR_LOCK.is_contended() {
                contended = true;
                break;
            }
            if done.load(SeqCst) {
                break;
            }
            std::thread::sleep(core::time::Duration::from_millis(1));
        }
        let bypassed = done.load(SeqCst);
        DEFAULT_ATTR_LOCK.unlock(&CSys, Scope::Private);
        t.join().expect("worker panicked");
        assert!(!bypassed, "{label} completed while DEFAULT_ATTR_LOCK was held");
        assert!(contended, "{label} did not contend on DEFAULT_ATTR_LOCK");
    }

    /// Clauses: s22_2_c_1, s22_1_c_1 (no spec clause for internal lock): `setattr_default`,
    /// `getattr_default`, `attr_copy(None)`, `create(None)` and `thrd_create` all serialise on
    /// `DEFAULT_ATTR_LOCK`.
    #[test]
    fn default_attr_lock_serializes_all_accessors() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        niji_rt::thread::mode::leave();
        let _restore = DefaultRestore::save();

        assert_blocked_by_default_attr_lock("setattr_default", || {
            let w = new_attr();
            setattr_default(heap::test_grant(), Ok(&w)).expect("setattr_default");
            attr_destroy(Ok(&w)).expect("attr_destroy");
        });
        assert_blocked_by_default_attr_lock("getattr_default", || {
            let w = [const { AtomicUsize::new(0) }; ATTR_WORDS];
            getattr_default(heap::test_grant(), Ok(&w)).expect("getattr_default");
            attr_destroy(Ok(&w)).expect("attr_destroy");
        });
        assert_blocked_by_default_attr_lock("attr_copy(None)", || {
            let dst = [const { AtomicUsize::new(0) }; ATTR_WORDS];
            attr_copy(heap::test_grant(), None, &dst).expect("attr_copy");
            attr_release(&dst);
        });
        assert_blocked_by_default_attr_lock("create(Ok(None))", || {
            let tid = create(Ok(None), noop_start as extern "C" fn(usize) -> usize as usize, 0).expect("create");
            let _ = join_block(tid).expect("join_block");
        });
        assert_blocked_by_default_attr_lock("thrd_create", || {
            let mut tid = niji_abi::layout::thrd_t(0);
            assert_eq!(thrd_create(Some(&mut tid), noop_c11 as extern "C" fn(usize) -> c_int as usize, 0), 0);
            assert_eq!(thrd_join(tid, None), 0);
        });
    }

    /// Clauses: s22_2_c_1 (no spec clause for internal pointer isolation): `setattr_default`
    /// never publishes the caller's private affinity heap block into `DEFAULT_ATTR`.
    #[test]
    fn setattr_default_does_not_publish_caller_affinity_pointer() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = DefaultRestore::save();

        let cpu = allowed_cpu();
        let mut mask = [0u8; 128];
        mask[cpu / 8] = 1u8 << (cpu % 8);
        let caller = new_attr();
        attr_setaffinity(heap::test_grant(), Ok(&caller), Ok(&mask)).expect("setaffinity");
        let caller_block = AttrWords::new(&caller).affinity_block();
        assert_ne!(caller_block, 0);

        setattr_default(heap::test_grant(), Ok(&caller)).expect("setattr_default");
        let default_block = {
            let _g = DEFAULT_ATTR_LOCK.lock(&CSys);
            AttrWords::new(&DEFAULT_ATTR).affinity_block()
        };
        assert_ne!(default_block, 0);
        assert_ne!(default_block, caller_block, "DEFAULT_ATTR must own an independent affinity copy");

        // Destroying caller's attr must not affect DEFAULT_ATTR or cause a double-free.
        attr_destroy(Ok(&caller)).expect("destroy caller");
        let got = [const { AtomicUsize::new(0) }; ATTR_WORDS];
        getattr_default(heap::test_grant(), Ok(&got)).expect("getattr_default");
        let mut out = [0u8; 128];
        attr_getaffinity(Ok(&got), Ok(&mut out)).expect("getaffinity");
        assert_eq!(out, mask);
        attr_destroy(Ok(&got)).expect("destroy got");
    }

    /// Clauses: s22_1_c_1, s22_2_c_1: `create(None)` and `thrd_create` clone and apply both
    /// small (<= 128 B) and large (> 128 B) default affinity masks, and reject unallowed masks.
    #[test]
    fn create_default_applies_small_and_large_affinity_masks() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        niji_rt::thread::mode::leave();
        let _restore = DefaultRestore::save();

        let cpu = allowed_cpu();
        // 1. Small (128-byte) mask via stack buffer.
        let mut small = [0u8; 128];
        small[cpu / 8] = 1u8 << (cpu % 8);
        let a_small = new_attr();
        attr_setaffinity(heap::test_grant(), Ok(&a_small), Ok(&small)).expect("setaffinity small");
        setattr_default(heap::test_grant(), Ok(&a_small)).expect("setattr small");
        attr_destroy(Ok(&a_small)).expect("destroy small");

        CHILD_AFFINITY_LEN.store(0, SeqCst);
        let tid = create(Ok(None), record_affinity_start as extern "C" fn(usize) -> usize as usize, 0).expect("create small");
        let res = join_block(tid).expect("join small");
        assert_eq!(res.expose_provenance(), 1);
        assert!(CHILD_AFFINITY_LEN.load(Acquire) > 0);
        assert_ne!(CHILD_AFFINITY[cpu / 64].load(Acquire) & (1usize << (cpu % 64)), 0);

        // 2. Large (256-byte) mask via temporary mmap + thrd_create.
        let mut large = [0u8; 256];
        large[cpu / 8] = 1u8 << (cpu % 8);
        let a_large = new_attr();
        attr_setaffinity(heap::test_grant(), Ok(&a_large), Ok(&large)).expect("setaffinity large");
        setattr_default(heap::test_grant(), Ok(&a_large)).expect("setattr large");
        attr_destroy(Ok(&a_large)).expect("destroy large");

        CHILD_AFFINITY_LEN.store(0, SeqCst);
        let mut ctid = niji_abi::layout::thrd_t(0);
        assert_eq!(thrd_create(Some(&mut ctid), record_affinity_c11 as extern "C" fn(usize) -> c_int as usize, 0), 0);
        let mut cres = 0;
        assert_eq!(thrd_join(ctid, Some(&mut cres)), 0);
        assert_eq!(cres, 1);
        assert!(CHILD_AFFINITY_LEN.load(Acquire) > 0);
        assert_ne!(CHILD_AFFINITY[cpu / 64].load(Acquire) & (1usize << (cpu % 64)), 0);

        // 3. Empty (all-zero) masks must be forwarded to apply_start_attrs and fail with EINVAL
        // on both the <= 128 B stack-buffer path and the > 128 B mmap path.
        for bad in [[0u8; 128].as_slice(), [0u8; 256].as_slice()] {
            let a_bad = new_attr();
            attr_setaffinity(heap::test_grant(), Ok(&a_bad), Ok(bad)).expect("setaffinity empty");
            setattr_default(heap::test_grant(), Ok(&a_bad)).expect("setattr empty");
            attr_destroy(Ok(&a_bad)).expect("destroy empty");

            let Err(err) = create(Ok(None), noop_start as extern "C" fn(usize) -> usize as usize, 0) else {
                panic!("empty affinity mask (len {}) must fail with EINVAL", bad.len());
            };
            assert_eq!(err, Errno::EINVAL);
        }
    }

    /// Clauses: s22_2_c_1, s23_4_c_1: concurrent `attr_copy(None)` and `setattr_default` never
    /// observe torn attributes or UAF on default affinity blocks.
    #[test]
    fn concurrent_attr_copy_none_and_setattr_default() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        niji_rt::thread::mode::leave();
        let _restore = DefaultRestore::save();

        let cpu = allowed_cpu();
        let mut mask_a = [0u8; 128];
        mask_a[cpu / 8] = 1u8 << (cpu % 8);
        let mut mask_b = [0u8; 256];
        mask_b[cpu / 8] = 1u8 << (cpu % 8);

        let a = new_attr();
        attr_setstacksize(Ok(&a), 256 * 1024).expect("stack a");
        attr_setguardsize(Ok(&a), 8192).expect("guard a");
        attr_setaffinity(heap::test_grant(), Ok(&a), Ok(&mask_a)).expect("aff a");
        setattr_default(heap::test_grant(), Ok(&a)).expect("init default");
        attr_destroy(Ok(&a)).expect("destroy init");

        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let s1 = stop.clone();
        let writer = std::thread::spawn(move || {
            let pa = new_attr();
            attr_setstacksize(Ok(&pa), 256 * 1024).expect("stack a");
            attr_setguardsize(Ok(&pa), 8192).expect("guard a");
            attr_setaffinity(heap::test_grant(), Ok(&pa), Ok(&mask_a)).expect("aff a");

            let pb = new_attr();
            attr_setstacksize(Ok(&pb), 512 * 1024).expect("stack b");
            attr_setguardsize(Ok(&pb), 16384).expect("guard b");
            attr_setaffinity(heap::test_grant(), Ok(&pb), Ok(&mask_b)).expect("aff b");

            let pc = new_attr();
            attr_setstacksize(Ok(&pc), 384 * 1024).expect("stack c");
            attr_setguardsize(Ok(&pc), 4096).expect("guard c");

            for i in 0..400u32 {
                let src = match i % 3 {
                    0 => &pa,
                    1 => &pb,
                    _ => &pc,
                };
                setattr_default(heap::test_grant(), Ok(src)).expect("setattr_default");
            }
            s1.store(true, SeqCst);
            attr_destroy(Ok(&pa)).expect("destroy pa");
            attr_destroy(Ok(&pb)).expect("destroy pb");
            attr_destroy(Ok(&pc)).expect("destroy pc");
        });

        let mut copies = 0u32;
        while !stop.load(SeqCst) || copies < 100 {
            let dst = [const { AtomicUsize::new(0) }; ATTR_WORDS];
            attr_copy(heap::test_grant(), None, &dst).expect("attr_copy");
            let dec = attr_decode(&dst);
            match dec.stack_size {
                262_144 => {
                    assert_eq!(dec.guard, Some(8192), "torn guard for profile A");
                    assert!(dec.affinity.is_some_and(|(_, len)| len == 128), "torn affinity for profile A");
                }
                524_288 => {
                    assert_eq!(dec.guard, Some(16384), "torn guard for profile B");
                    assert!(dec.affinity.is_some_and(|(_, len)| len == 256), "torn affinity for profile B");
                }
                393_216 => {
                    assert_eq!(dec.guard, Some(4096), "torn guard for profile C");
                    assert!(dec.affinity.is_none(), "torn affinity for profile C");
                }
                other => panic!("unexpected stack_size {other} from attr_copy(None)"),
            }
            attr_release(&dst);
            copies += 1;
            if stop.load(SeqCst) && copies >= 100 {
                break;
            }
        }
        writer.join().expect("writer panicked");
    }
}
