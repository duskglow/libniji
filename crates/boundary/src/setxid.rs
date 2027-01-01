//! Process-wide credential changes (spec §17.2; D-17.1, D-17.7). Linux credentials are per
//! thread, so a change made by one thread is replayed by every other thread the runtime runs:
//! the caller makes the system call, publishes it as a request, and sends the internal signal
//! (D-20.1) to each other thread, whose handler makes the same raw call ([`serve`]) and reports
//! back. A thread that fails where the caller succeeded ends the process (the contract).
//!
//! Threads the host C library created (a test process, D-22.10) are not reached.

use core::sync::atomic::{AtomicI64, AtomicU32, Ordering::{AcqRel, Acquire, Relaxed, Release}};

use niji_kernel::errno::{Errno, KResult};
use niji_kernel::sys::Sys;
use niji_rt::futex::{self, Scope};
use niji_rt::sync::RawMutex;
use niji_rt::thread::Thread;

use crate::sys::CSys;
use crate::{cancel, raw, tb, thread};

niji_kernel::phase! { startup(fork), zeroed;
    /// One broadcast at a time (lock order: always acquired before `thread::LIST`).
    pub(crate) static SERIAL: RawMutex = RawMutex::new();
}
/// Even generation step: completed generations are even (0, 2, 4, ..., skipping 0 on wrap);
/// bit 0 (`ASSIGNED`) in a thread's `setxid` word marks it as counted in `PENDING` for the
/// active broadcast.
const GEN_STEP: u32 = 2;
const ASSIGNED: u32 = 1;
/// The latest completed broadcast generation (always even).
static GENERATION: AtomicU32 = AtomicU32::new(0);
/// The active broadcast's generation (non-zero even), or 0 when no broadcast is in progress.
static ACTIVE: AtomicU32 = AtomicU32::new(0);
/// The request: the system call number and its three arguments.
static REQUEST: [AtomicI64; 4] = [const { AtomicI64::new(0) }; 4];
/// Threads still to account for the active request (plus 1 sentinel during the broadcast walk).
static PENDING: AtomicU32 = AtomicU32::new(0);
/// Set when a thread's replay failed.
static FAILED: AtomicU32 = AtomicU32::new(0);

/// The latest completed generation, read under [`SERIAL`] when initializing a new descriptor.
pub(crate) fn current_generation() -> u32 {
    GENERATION.load(Acquire)
}

/// Decrement [`PENDING`] and wake the broadcaster when the last claimed thread finishes.
fn complete_one() {
    if PENDING.fetch_sub(1, AcqRel) == 1 {
        let _ = futex::wake(&CSys, &PENDING, 1, Scope::Private);
    }
}

/// The internal signal's handler, for this thread: replay the active request if this thread was
/// claimed for it. Async-signal-safe (atomics, one raw system call, one futex wake).
pub(crate) fn serve(d: &Thread) {
    let g = ACTIVE.load(Acquire);
    if g == 0 {
        return;
    }
    if d.setxid.compare_exchange(g | ASSIGNED, g, AcqRel, Relaxed).is_err() {
        return;
    }
    let [nr, a, b, c] = core::array::from_fn(|i| REQUEST.get(i).map_or(0, |x| x.load(Relaxed)));
    if raw::syscall(nr, [a, b, c, 0, 0, 0]).is_err() {
        FAILED.store(1, Release);
    }
    complete_one();
}

/// Called by an exiting thread after blocking signals and marking `DESC_EXITED` under
/// `thread::LIST`: if an active broadcast already claimed this thread, release its slot so
/// `broadcast` cannot hang when `exit_thread` discards the queued signal.
pub(crate) fn thread_exiting(d: &Thread) {
    let g = ACTIVE.load(Acquire);
    if g != 0 && d.setxid.compare_exchange(g | ASSIGNED, g, AcqRel, Relaxed).is_ok() {
        complete_one();
    }
}

/// Make system call `nr(a, b, c)` on every thread: the caller's result (an error leaves the
/// other threads unchanged).
pub(crate) fn broadcast(nr: i64, a: i64, b: i64, c: i64) -> KResult<i64> {
    let _g = SERIAL.lock(&CSys);
    let me = raw::syscall(nr, [a, b, c, 0, 0, 0])?;
    // The name-service cache re-keys before its next lookup (D-16.10).
    niji_legacy::nscache::NSCACHE.credentials_changed();
    let Some(g) = thread::with_current_desc(|me_desc| {
        let g = match GENERATION.load(Relaxed).wrapping_add(GEN_STEP) {
            0 => GEN_STEP,
            v => v,
        };
        for (slot, v) in REQUEST.iter().zip([nr, a, b, c]) {
            slot.store(v, Relaxed);
        }
        FAILED.store(0, Relaxed);
        // Sentinel of 1 while walking the list so PENDING cannot hit 0 before all targets are claimed.
        PENDING.store(1, Relaxed);
        ACTIVE.store(g, Release);
        me_desc.setxid.store(g, Relaxed);
        g
    }) else {
        return Ok(me);
    };
    let own = tb::tp();
    let pid = CSys.getpid();
    // Single list-locked pass: claim each live thread in PENDING before signalling it, and
    // reclaim its slot on ESRCH only if neither `serve` nor `thread_exiting` already took it.
    thread::each(|d| {
        if d.tp.load(Relaxed) == own || d.has(niji_rt::thread::DESC_EXITED) {
            return;
        }
        // The list lock is held here: the TID comes from the listed block directly.
        let tid = i32::try_from(tb::with_listed(d.tp.load(Relaxed), |b| b.tid.load(Acquire))).unwrap_or(0);
        if tid == 0 {
            return;
        }
        PENDING.fetch_add(1, AcqRel);
        d.setxid.store(g | ASSIGNED, Release);
        if CSys.tgkill(pid, tid, cancel::SIG_INTERNAL).is_err()
            && d.setxid.compare_exchange(g | ASSIGNED, g, AcqRel, Relaxed).is_ok()
        {
            let _ = PENDING.fetch_sub(1, AcqRel);
        }
    });
    if PENDING.fetch_sub(1, AcqRel) > 1 {
        loop {
            let n = PENDING.load(Acquire);
            if n == 0 {
                break;
            }
            let _ = futex::wait(&CSys, &PENDING, n, Scope::Private);
        }
    }
    GENERATION.store(g, Release);
    ACTIVE.store(0, Release);
    if FAILED.load(Acquire) != 0 {
        crate::process::fortify_fail(b"setxid failed on another thread");
    }
    Ok(me)
}

/// A credential change that returns no value.
pub(crate) fn change(nr: i64, a: i64, b: i64, c: i64) -> KResult<()> {
    broadcast(nr, a, b, c).map(drop)
}

/// `seteuid`/`setegid`: `-1` is `EINVAL`; otherwise `setres*(-1, id, -1)`.
pub(crate) fn set_effective(nr_setres: i64, id: u32) -> KResult<()> {
    if id == u32::MAX {
        return Err(Errno::EINVAL);
    }
    change(nr_setres, -1, i64::from(id), -1)
}

/// `setfsuid`/`setfsgid`: the previous value; cannot report failure (§17.2).
pub(crate) fn set_fs(nr: i64, id: u32) -> u32 {
    broadcast(nr, i64::from(id), 0, 0).map_or_else(|_| u32::try_from(raw::syscall(nr, [-1, 0, 0, 0, 0, 0]).unwrap_or(0)).unwrap_or(0), |v| u32::try_from(v).unwrap_or(0))
}

/// The argument word of an ID (`uid_t`/`gid_t`, `-1` meaning "unchanged" where allowed).
pub(crate) fn id(v: u32) -> i64 {
    if v == u32::MAX { -1 } else { i64::from(v) }
}

/// `setgroups(n, list)`: the list's address goes to every thread (it outlives the broadcast).
pub(crate) fn set_groups(list: &[u32]) -> KResult<()> {
    let n = i64::try_from(list.len()).map_err(|_| Errno::EINVAL)?;
    change(crate::nr::SETGROUPS, n, i64::from_ne_bytes(list.as_ptr().expose_provenance().to_ne_bytes()), 0)
}

/// `setgroups` with the caller's list (`EINVAL` beyond `NGROUPS_MAX`).
pub(crate) fn groups(list: KResult<&[u32]>) -> KResult<()> {
    let list = list?;
    if list.len() > 65536 {
        return Err(Errno::EINVAL);
    }
    set_groups(list)
}

/// The broadcast's lock, for `fork` (D-18.6).
pub(crate) fn lock() -> &'static RawMutex {
    &SERIAL
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::arithmetic_side_effects)] // test assertions
mod tests {
    use core::sync::atomic::{AtomicI32, AtomicU64, AtomicUsize};

    use niji_kernel::uapi::Rseq;
    use niji_rt::thread::UnwindArea;

    use super::*;

    fn zeroed_thread() -> Thread {
        Thread {
            robust: Default::default(),
            flags: AtomicU32::new(0),
            join: AtomicU32::new(0),
            cancel: AtomicU32::new(0),
            setxid: AtomicU32::new(0),
            start: AtomicUsize::new(0),
            arg: AtomicUsize::new(0),
            result: AtomicUsize::new(0),
            cleanup_jmp: AtomicUsize::new(0),
            cleanup_old: AtomicUsize::new(0),
            joining: AtomicUsize::new(0),
            map_base: AtomicUsize::new(0),
            map_len: AtomicUsize::new(0),
            stack_lo: AtomicUsize::new(0),
            stack_size: AtomicUsize::new(0),
            guard: AtomicUsize::new(0),
            sigmask: AtomicU64::new(0),
            next: AtomicUsize::new(0),
            prev: AtomicUsize::new(0),
            sched_policy: AtomicI32::new(0),
            sched_prio: AtomicI32::new(0),
            keys: AtomicUsize::new(0),
            started: AtomicU32::new(0),
            start_error: AtomicU32::new(0),
            slots: AtomicUsize::new(0),
            affinity: AtomicUsize::new(0),
            affinity_len: AtomicUsize::new(0),
            tp: AtomicUsize::new(0),
            reclaim: AtomicU32::new(0),
            rseq: Rseq::new(),
            unwind: UnwindArea::default(),
        }
    }

    fn reset_state() {
        ACTIVE.store(0, Release);
        PENDING.store(0, Release);
        FAILED.store(0, Release);
        GENERATION.store(0, Release);
        for slot in &REQUEST {
            slot.store(0, Release);
        }
    }

    /// s17_2_g_0, s17_2_c_4, s22_3_c_0: a SIG_INTERNAL arriving after a completed setgroups-style
    /// broadcast (e.g. from pthread_cancel on a new or recycled descriptor) must neither replay
    /// the stale REQUEST nor underflow PENDING.
    #[test]
    fn serve_does_not_replay_completed_request_or_underflow_pending() {
        let _serial = crate::thread::TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let _g = SERIAL.lock(&CSys);
        reset_state();
        for (slot, v) in REQUEST.iter().zip([crate::nr::SETGROUPS, 1, 0x1000, 0]) {
            slot.store(v, Release);
        }
        GENERATION.store(GEN_STEP, Release);
        ACTIVE.store(0, Release);
        PENDING.store(0, Release);
        FAILED.store(0, Release);

        let fresh = zeroed_thread();
        serve(&fresh);
        assert_eq!(PENDING.load(Acquire), 0, "fresh descriptor must not underflow PENDING");
        assert_eq!(FAILED.load(Acquire), 0, "fresh descriptor must not replay stale setgroups");
        assert_eq!(fresh.setxid.load(Acquire), 0);

        let stale_assigned = zeroed_thread();
        stale_assigned.setxid.store(GEN_STEP | ASSIGNED, Release);
        serve(&stale_assigned);
        assert_eq!(PENDING.load(Acquire), 0, "inactive broadcast must not underflow PENDING");
        assert_eq!(FAILED.load(Acquire), 0, "inactive broadcast must not replay stale setgroups");
        assert_eq!(stale_assigned.setxid.load(Acquire), GEN_STEP | ASSIGNED);

        reset_state();
    }

    /// s17_2_g_0, s22_3_c_0: a SIG_INTERNAL arriving during an active broadcast before the
    /// broadcaster claims this thread in PENDING must be ignored (no early replay or underflow).
    #[test]
    fn serve_ignores_unclaimed_thread_during_active_broadcast() {
        let _serial = crate::thread::TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let _g = SERIAL.lock(&CSys);
        reset_state();
        let g = GEN_STEP * 2;
        for (slot, v) in REQUEST.iter().zip([crate::nr::SETGROUPS, 1, 0x1000, 0]) {
            slot.store(v, Release);
        }
        GENERATION.store(GEN_STEP, Release);
        PENDING.store(1, Release);
        ACTIVE.store(g, Release);
        FAILED.store(0, Release);

        let unclaimed = zeroed_thread();
        unclaimed.setxid.store(GEN_STEP, Release);
        serve(&unclaimed);
        assert_eq!(PENDING.load(Acquire), 1, "unclaimed thread must not decrement PENDING");
        assert_eq!(FAILED.load(Acquire), 0, "unclaimed thread must not replay REQUEST");
        assert_eq!(unclaimed.setxid.load(Acquire), GEN_STEP);

        reset_state();
    }

    /// s17_2_g_0, s22_1_c_1: a claimed thread accounts for its PENDING slot at most once across
    /// duplicate signals and concurrent thread exit (no hang and no underflow).
    #[test]
    fn serve_and_thread_exiting_claim_slot_at_most_once() {
        let _serial = crate::thread::TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let _g = SERIAL.lock(&CSys);
        reset_state();
        let g = GEN_STEP * 3;
        for (slot, v) in REQUEST.iter().zip([crate::nr::GETPID, 0, 0, 0]) {
            slot.store(v, Release);
        }
        PENDING.store(2, Release);
        ACTIVE.store(g, Release);
        FAILED.store(0, Release);

        let served = zeroed_thread();
        served.setxid.store(g | ASSIGNED, Release);
        serve(&served);
        assert_eq!(PENDING.load(Acquire), 1);
        assert_eq!(FAILED.load(Acquire), 0);
        assert_eq!(served.setxid.load(Acquire), g);
        // Duplicate signal and subsequent exit must not decrement again.
        serve(&served);
        thread_exiting(&served);
        assert_eq!(PENDING.load(Acquire), 1);

        let exiting = zeroed_thread();
        exiting.setxid.store(g | ASSIGNED, Release);
        thread_exiting(&exiting);
        assert_eq!(PENDING.load(Acquire), 0);
        assert_eq!(exiting.setxid.load(Acquire), g);
        // Late signal after exit ack must not underflow.
        serve(&exiting);
        assert_eq!(PENDING.load(Acquire), 0);

        reset_state();
    }
}
