//! Regression tests for C-ABI raw-pointer exports: in-place aliasing (`nanosleep(&ts, &ts)`,
//! `sigorset(&s, &s, &o)`, `sigprocmask`, `sigaction`, `sigaltstack`, `setitimer(w, &it, &it)`,
//! `timer_settime`, `timerfd_settime`, `canonicalize(&x, &x)`, `sincos`, `select`, `pselect`,
//! `thrd_sleep`, `prlimit`, `getcpu`, `vtimes`, `mq_setattr`, `getresuid`, `getutmp`) and
//! unaligned/invalid pointer `EFAULT` handling.

#![no_builtins] // calls to libc names (sincos, sincosf) reach libniji's export, not LLVM's folding
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    missing_docs,
    reason = "test assertions"
)]

use core::ffi::{c_int, c_uint, c_void};
use core::ptr::{null, null_mut, without_provenance, without_provenance_mut};
use std::sync::Mutex;

use niji_abi::ctypes::{F128Bits, LdBits};
use niji_abi::layout::{sigset_t, struct_exit_status, struct_utmp, struct_utmp__ut_tv};
use niji_boundary::errno;
use niji_boundary::posix::{
    s10_math_gen as m, s11_lowio as io, s17_users as usr, s20_signals as sg, s22_threads as th, s23_time as tm,
    s24_system as sys, s25_ipc as ipc,
};
use niji_kernel::errno::Errno;
use niji_kernel::uapi::{
    FdSet, Itimerspec, Itimerval, MqAttr, Rlimit, SigEvent, SigSet, StackT, Timespec, Timeval, CLOCK_MONOTONIC,
    CLOCK_REALTIME, ITIMER_REAL, RLIMIT_NOFILE, SIGEV_NONE, SIGUSR2, SIG_BLOCK, SIG_SETMASK, SS_DISABLE, TFD_CLOEXEC,
};
use niji_legacy::signal_compat::{CSigaction, SIG_IGN};
use niji_legacy::sys_compat::Vtimes;

/// Serialises tests that temporarily touch process-wide signal handlers or `ITIMER_REAL`.
static SERIAL: Mutex<()> = Mutex::new(());

const EFAULT: i32 = Errno::EFAULT.get();
const EINVAL: i32 = Errno::EINVAL.get();

const UT0: struct_utmp = struct_utmp {
    ut_type: 0,
    ut_pid: 0,
    ut_line: [0; 32],
    ut_id: [0; 4],
    ut_user: [0; 32],
    ut_host: [0; 256],
    ut_exit: struct_exit_status { e_termination: 0, e_exit: 0 },
    ut_session: 0,
    ut_tv: struct_utmp__ut_tv { tv_sec: 0, tv_usec: 0 },
    ut_addr_v6: [0; 4],
    __glibc_reserved: [0; 20],
};

fn fd_set_with(fd: c_int) -> FdSet {
    let mut set = FdSet::default();
    let idx = usize::try_from(fd).unwrap();
    set.bits[idx / 64] |= 1u64 << (idx % 64);
    set
}

/// Clauses: s23_3_c_1, s23_3_c_2, s22_1_c_1: `nanosleep`, `__nanosleep`, `clock_nanosleep`, and
/// `thrd_sleep` accept in-place aliased `req == rem` pointers and report `EFAULT` (or `-2` for
/// `thrd_sleep`) for NULL or invalid pointers.
#[test]
fn time_sleeps_in_place_aliasing_and_efault() {
    let mut ts = Timespec { sec: 0, nsec: 1_000 };
    let p = &raw mut ts;
    assert_eq!(tm::nanosleep(p.cast_const(), p), 0);
    assert_eq!(tm::__nanosleep(p.cast_const(), p), 0);
    assert_eq!(tm::clock_nanosleep(CLOCK_MONOTONIC, 0, p.cast_const(), p), 0);
    assert_eq!(th::thrd_sleep(p.cast_const(), p), 0);

    errno::set_raw(0);
    assert_eq!(tm::nanosleep(null(), null_mut()), -1);
    assert_eq!(errno::get(), EFAULT);

    errno::set_raw(0);
    assert_eq!(tm::nanosleep(without_provenance(1), null_mut()), -1);
    assert_eq!(errno::get(), EFAULT);

    assert_eq!(tm::clock_nanosleep(CLOCK_MONOTONIC, 0, null(), null_mut()), EFAULT);
    assert_eq!(tm::clock_nanosleep(CLOCK_MONOTONIC, 0, without_provenance(1), null_mut()), EFAULT);

    assert_eq!(th::thrd_sleep(null(), null_mut()), -2);
    assert_eq!(th::thrd_sleep(without_provenance(1), null_mut()), -2);
}

/// Clauses: s23_1_c_2, s23_2_c_2, s23_4_c_2, s23_4_c_3, s23_4_c_4: `setitimer`, `timer_settime`,
/// `timerfd_settime`, `adjtime`, `gettimeofday`, `clock_settime`, and `adjtimex` accept in-place
/// aliasing and report `EFAULT` on NULL or unaligned/invalid pointers.
#[test]
fn time_timers_and_clocks_in_place_aliasing_and_efault() {
    let _g = SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    // setitimer in-place aliasing: arm, then disarm with new == old and observe the old remaining value.
    let mut it = Itimerval {
        interval: Timeval { sec: 0, usec: 0 },
        value: Timeval { sec: 10, usec: 0 },
    };
    let mut prev = Itimerval::default();
    assert_eq!(tm::setitimer(ITIMER_REAL, &raw const it, &raw mut prev), 0);
    it = Itimerval::default();
    let pit = &raw mut it;
    assert_eq!(tm::setitimer(ITIMER_REAL, pit.cast_const(), pit), 0);
    assert!(it.value.sec > 0 || it.value.usec > 0, "expected previous remaining value: {it:?}");

    // NULL and invalid pointers on setitimer/getitimer -> EFAULT.
    errno::set_raw(0);
    assert_eq!(tm::setitimer(ITIMER_REAL, null(), null_mut()), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(tm::setitimer(ITIMER_REAL, without_provenance(1), null_mut()), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(tm::getitimer(ITIMER_REAL, without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);

    // timerfd_settime in-place aliasing + EFAULT.
    let tfd = tm::timerfd_create(CLOCK_MONOTONIC, TFD_CLOEXEC);
    assert!(tfd >= 0);
    let mut its = Itimerspec {
        interval: Timespec { sec: 0, nsec: 0 },
        value: Timespec { sec: 10, nsec: 0 },
    };
    assert_eq!(tm::timerfd_settime(tfd, 0, &raw const its, null_mut()), 0);
    its = Itimerspec::default();
    let pits = &raw mut its;
    assert_eq!(tm::timerfd_settime(tfd, 0, pits.cast_const(), pits), 0);
    assert!(its.value.sec > 0 || its.value.nsec > 0, "expected old timerfd value: {its:?}");
    errno::set_raw(0);
    assert_eq!(tm::timerfd_settime(tfd, 0, null(), null_mut()), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(tm::timerfd_settime(tfd, 0, without_provenance(1), null_mut()), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(tm::timerfd_gettime(tfd, without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);
    assert_eq!(io::close(tfd), 0);

    // POSIX kernel timer_settime in-place aliasing + NULL/EFAULT.
    let mut id: *mut c_void = null_mut();
    assert_eq!(tm::timer_create(CLOCK_MONOTONIC, Some(&SigEvent::new(SIGEV_NONE, 0, 0, 0)), Some(&mut id)), 0);
    its = Itimerspec {
        interval: Timespec { sec: 0, nsec: 0 },
        value: Timespec { sec: 10, nsec: 0 },
    };
    assert_eq!(tm::timer_settime(id, 0, &raw const its, null_mut()), 0);
    its = Itimerspec::default();
    let pits = &raw mut its;
    assert_eq!(tm::timer_settime(id, 0, pits.cast_const(), pits), 0);
    assert!(its.value.sec > 0 || its.value.nsec > 0, "expected old timer value: {its:?}");
    errno::set_raw(0);
    assert_eq!(tm::timer_settime(id, 0, null(), null_mut()), -1);
    assert_eq!(errno::get(), EINVAL);
    errno::set_raw(0);
    assert_eq!(tm::timer_gettime(id, without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);
    assert_eq!(tm::timer_delete(id), 0);

    // adjtime, gettimeofday, clock_settime, adjtimex EFAULT checks.
    let mut old_adj = Timeval::default();
    assert_eq!(tm::adjtime(null(), &raw mut old_adj), 0);
    errno::set_raw(0);
    assert_eq!(tm::adjtime(without_provenance(1), null_mut()), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(tm::adjtime(null(), without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);

    let mut tv = Timeval::default();
    assert_eq!(tm::gettimeofday(&raw mut tv, null_mut()), 0);
    errno::set_raw(0);
    assert_eq!(tm::gettimeofday(null_mut(), without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);

    errno::set_raw(0);
    assert_eq!(tm::clock_settime(CLOCK_REALTIME, without_provenance(1)), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(tm::adjtimex(without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);
}

/// Clauses: s20_2_c_1, s20_3_c_1, s20_3_c_2, s20_7_c_0: `sigorset`, `sigandset`, `sigprocmask`,
/// `pthread_sigmask`, `sigaction`, and `sigaltstack` support in-place pointer aliasing and reject
/// unaligned/invalid pointers with `EFAULT` without mutating state.
#[test]
fn signals_in_place_aliasing_and_efault() {
    let _g = SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);

    // sigorset(&s, &s, &o) and sigandset(&s, &s, &o) in-place aliasing.
    let mut s = sigset_t { __val: [0x0003, 0x1111, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xaa00] };
    let o = sigset_t { __val: [0x0006, 0x2222, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x0055] };
    let ps = &raw mut s;
    assert_eq!(sg::sigorset(ps, ps.cast_const(), &raw const o), 0);
    assert_eq!(s.__val[0], 0x0007);
    assert_eq!(s.__val[1], 0x3333);
    assert_eq!(s.__val[15], 0xaa55);

    assert_eq!(sg::sigandset(ps, ps.cast_const(), &raw const o), 0);
    assert_eq!(s.__val[0], 0x0006);
    assert_eq!(s.__val[1], 0x2222);
    assert_eq!(s.__val[15], 0x0055);

    errno::set_raw(0);
    assert_eq!(sg::sigorset(without_provenance_mut(1), ps.cast_const(), &raw const o), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(sg::sigandset(ps, without_provenance(1), &raw const o), -1);
    assert_eq!(errno::get(), EFAULT);

    // sigprocmask / pthread_sigmask in-place aliasing, word 1..15 preservation, and no mutation on bad oset.
    let bit_usr2 = 1u64 << (SIGUSR2 - 1);
    let mut saved = sigset_t { __val: [0; 16] };
    assert_eq!(sg::sigprocmask(SIG_BLOCK as c_int, null(), &raw mut saved), 0);
    // Start with SIGUSR2 unblocked so we can verify blocking and failed-call non-mutation.
    let base = sigset_t { __val: [saved.__val[0] & !bit_usr2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] };
    assert_eq!(sg::sigprocmask(SIG_SETMASK as c_int, &raw const base, null_mut()), 0);

    // Misaligned oset must fail with EFAULT BEFORE mutating the process signal mask.
    let block_usr2 = sigset_t { __val: [bit_usr2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] };
    errno::set_raw(0);
    assert_eq!(sg::sigprocmask(SIG_BLOCK as c_int, &raw const block_usr2, without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);
    let mut check = sigset_t { __val: [0; 16] };
    assert_eq!(sg::sigprocmask(SIG_BLOCK as c_int, null(), &raw mut check), 0);
    assert_eq!(check.__val[0] & bit_usr2, 0, "misaligned oset must not mutate signal mask");

    // In-place aliasing sigprocmask(SIG_BLOCK, &m, &m) preserves words 1..15.
    const SENTINEL: u64 = 0xdead_beef_cafe_babe;
    let mut mask = sigset_t { __val: [SENTINEL; 16] };
    mask.__val[0] = bit_usr2;
    let pm = &raw mut mask;
    assert_eq!(sg::sigprocmask(SIG_BLOCK as c_int, pm.cast_const(), pm), 0);
    assert_eq!(mask.__val[0] & bit_usr2, 0, "old mask had SIGUSR2 unblocked");
    assert!(mask.__val[1..].iter().all(|&w| w == SENTINEL), "words 1..15 must be preserved");

    // Restore via in-place pthread_sigmask(SIG_SETMASK, &m, &m): old mask now has SIGUSR2 blocked.
    assert_eq!(sg::pthread_sigmask(SIG_SETMASK as c_int, pm.cast_const(), pm), 0);
    assert_ne!(mask.__val[0] & bit_usr2, 0, "old mask before restore had SIGUSR2 blocked");
    assert!(mask.__val[1..].iter().all(|&w| w == SENTINEL), "words 1..15 must be preserved");
    assert_eq!(sg::pthread_sigmask(SIG_SETMASK as c_int, &raw const saved, null_mut()), 0);
    assert_eq!(sg::pthread_sigmask(SIG_BLOCK as c_int, null(), without_provenance_mut(1)), EFAULT);

    // sigaction in-place aliasing: swap SIGUSR2 to SIG_IGN and back via act == oact.
    let mut orig = CSigaction::new(0, SigSet::empty(), 0);
    assert_eq!(sg::sigaction(SIGUSR2, null(), &raw mut orig), 0);
    let mut sa = CSigaction::new(SIG_IGN, SigSet::empty(), 0);
    let psa = &raw mut sa;
    assert_eq!(sg::sigaction(SIGUSR2, psa.cast_const(), psa), 0);
    assert_eq!(sa.handler, orig.handler);
    assert_eq!(sg::sigaction(SIGUSR2, psa.cast_const(), psa), 0);
    assert_eq!(sa.handler, SIG_IGN);
    errno::set_raw(0);
    assert_eq!(sg::sigaction(SIGUSR2, without_provenance(1), null_mut()), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(sg::sigaction(SIGUSR2, null(), without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);

    // sigaltstack in-place aliasing + EFAULT.
    let mut ss = StackT::default();
    assert_eq!(sg::sigaltstack(null(), &raw mut ss), 0);
    if ss.flags & SS_DISABLE != 0 {
        let pss = &raw mut ss;
        assert_eq!(sg::sigaltstack(pss.cast_const(), pss), 0);
        assert_ne!(ss.flags & SS_DISABLE, 0);
    }
    errno::set_raw(0);
    assert_eq!(sg::sigaltstack(without_provenance(1), null_mut()), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(sg::sigaltstack(null(), without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);
}

/// Clauses: s10_2_t_r16, s10_3_c_r4, s10_1_c_4: `canonicalize` (all IEC 60559 precisions),
/// `sincos`/`sincosf`, and `totalorder`/`totalordermag` accept aliased raw pointers cleanly.
#[test]
fn math_in_place_aliasing_and_invalid_ptrs() {
    // canonicalize(&x, &x) on normal and signaling NaN (sNaN -> qNaN written back in-place).
    let mut d = 1.5_f64;
    let pd = &raw mut d;
    assert_eq!(m::canonicalize(pd, pd.cast_const()), 0);
    assert_eq!(d.to_bits(), 1.5_f64.to_bits());
    assert_eq!(m::canonicalizef64(pd, pd.cast_const()), 0);
    assert_eq!(m::canonicalizef32x(pd, pd.cast_const()), 0);

    let mut snan = f64::from_bits(0x7ff0_0000_0000_0001);
    let psnan = &raw mut snan;
    assert_eq!(m::canonicalize(psnan, psnan.cast_const()), 0);
    assert_ne!(snan.to_bits() & (1u64 << 51), 0, "canonicalize must quiet sNaN in-place");

    let mut dst_d = 0.0_f64;
    assert_eq!(m::canonicalize(&raw mut dst_d, &raw const d), 0);
    assert_eq!(dst_d.to_bits(), d.to_bits());

    let mut f = -2.25_f32;
    let pf = &raw mut f;
    assert_eq!(m::canonicalizef(pf, pf.cast_const()), 0);
    assert_eq!(f.to_bits(), (-2.25_f32).to_bits());
    assert_eq!(m::canonicalizef32(pf, pf.cast_const()), 0);

    // long double / _Float64x canonicalize in-place: canonical 1.0 returns 0, pseudo-normal returns 1.
    let mut ld = LdBits::from_bits(0x3fff_8000_0000_0000_0000_u128);
    let pld = &raw mut ld;
    assert_eq!(m::canonicalizel(pld, pld.cast_const()), 0);
    assert_eq!(ld.to_bits(), 0x3fff_8000_0000_0000_0000_u128);
    assert_eq!(m::canonicalizef64x(pld, pld.cast_const()), 0);

    let mut pseudo = LdBits::from_bits(0x3fff_0000_0000_0000_0000_u128);
    let ppseudo = &raw mut pseudo;
    assert_eq!(m::canonicalizel(ppseudo, ppseudo.cast_const()), 1);

    let mut f128 = F128Bits::from_bits(0x3fff_0000_0000_0000_0000_0000_0000_0000_u128);
    let pf128 = &raw mut f128;
    assert_eq!(m::canonicalizef128(pf128, pf128.cast_const()), 0);
    assert_eq!(f128.to_bits(), 0x3fff_0000_0000_0000_0000_0000_0000_0000_u128);

    // sincos(x, &v, &v) with aliased output pointers.
    let mut v = 0.0_f64;
    let pv = &raw mut v;
    m::sincos(0.5, pv, pv);
    let mut s_ref = 0.0_f64;
    let mut c_ref = 0.0_f64;
    m::sincos(0.5, &raw mut s_ref, &raw mut c_ref);
    assert!(v.to_bits() == c_ref.to_bits() || v.to_bits() == s_ref.to_bits());

    let mut vf = 0.0_f32;
    let pvf = &raw mut vf;
    m::sincosf(0.5, pvf, pvf);
    assert!(vf.is_finite());

    // totalorder(&x, &x) / totalordermag(&x, &x).
    assert_eq!(m::totalorder(pd.cast_const(), pd.cast_const()), 1);
    assert_eq!(m::totalordermag(pd.cast_const(), pd.cast_const()), 1);
}

/// Clauses: s11_7_c_1, s11_9_c_1: `select`, `__select`, `pselect`, `sendfile`, `copy_file_range`,
/// and `splice` accept aliased raw pointers and report `EFAULT` on invalid/unaligned pointers.
#[test]
fn lowio_aliasing_and_efault() {
    let mut fds = [0 as c_int; 2];
    assert_eq!(ipc::pipe(&raw mut fds), 0);

    // Alias r == w == e on select / __select / pselect; write end of fresh pipe is writable.
    let mut set = fd_set_with(fds[1]);
    let pset = &raw mut set;
    let mut tv = Timeval { sec: 0, usec: 0 };
    assert!(io::select(fds[1] + 1, pset, pset, pset, &raw mut tv) >= 1);

    let mut set = fd_set_with(fds[1]);
    let pset = &raw mut set;
    tv = Timeval { sec: 0, usec: 0 };
    assert!(io::__select(fds[1] + 1, pset, pset, pset, &raw mut tv) >= 1);

    let mut set = fd_set_with(fds[1]);
    let pset = &raw mut set;
    let ts = Timespec { sec: 0, nsec: 0 };
    assert!(io::pselect(fds[1] + 1, pset, pset, pset, &raw const ts, null()) >= 1);

    // Invalid/unaligned fd_set, timeout, and sigmask -> EFAULT.
    tv = Timeval { sec: 0, usec: 0 };
    errno::set_raw(0);
    assert_eq!(io::select(1, without_provenance_mut(1), null_mut(), null_mut(), &raw mut tv), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(io::select(0, null_mut(), null_mut(), null_mut(), without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(io::pselect(0, null_mut(), null_mut(), null_mut(), without_provenance(1), null()), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(io::pselect(0, null_mut(), null_mut(), null_mut(), null(), without_provenance(1)), -1);
    assert_eq!(errno::get(), EFAULT);

    assert_eq!(io::close(fds[0]), 0);
    assert_eq!(io::close(fds[1]), 0);

    // copy_file_range with aliased in_off == out_off and invalid pointer EFAULT on a memfd.
    let mfd = io::memfd_create(c"cabi_raw".as_ptr(), 0);
    if mfd >= 0 {
        let mut off = 0i64;
        let poff = &raw mut off;
        assert_eq!(io::copy_file_range(mfd, poff, mfd, poff, 0, 0), 0);
        errno::set_raw(0);
        assert_eq!(io::sendfile(mfd, mfd, without_provenance_mut(1), 1), -1);
        assert_eq!(errno::get(), EFAULT);
        errno::set_raw(0);
        assert_eq!(io::copy_file_range(mfd, without_provenance_mut(1), mfd, null_mut(), 1, 0), -1);
        assert_eq!(errno::get(), EFAULT);
        assert_eq!(io::close(mfd), 0);
    }
}

/// Clauses: s24_1_c_1, s24_2_c_0, s24_3_c_1, s24_5_c_1, s24_6_c_1: `prlimit`, `getrlimit`,
/// `setrlimit`, `getrusage`, `vtimes`, `getcpu`, `sched_*`, `uname`, and `sysinfo` handle
/// in-place aliasing and report `EFAULT` on NULL or invalid pointers.
#[test]
fn system_aliasing_and_efault() {
    let mut rl = Rlimit { cur: 0, max: 0 };
    assert_eq!(sys::getrlimit(RLIMIT_NOFILE as c_int, &raw mut rl), 0);
    let saved = rl;
    let prl = &raw mut rl;
    assert_eq!(sys::prlimit(0, RLIMIT_NOFILE as c_int, prl.cast_const(), prl), 0);
    assert_eq!(rl, saved);
    assert_eq!(sys::prlimit64(0, RLIMIT_NOFILE as c_int, prl.cast_const(), prl), 0);
    assert_eq!(rl, saved);

    errno::set_raw(0);
    assert_eq!(sys::getrlimit(RLIMIT_NOFILE as c_int, null_mut()), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(sys::getrlimit(RLIMIT_NOFILE as c_int, without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(sys::setrlimit(RLIMIT_NOFILE as c_int, null()), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(sys::setrlimit(RLIMIT_NOFILE as c_int, without_provenance(1)), -1);
    assert_eq!(errno::get(), EFAULT);

    let mut cell: c_uint = 0;
    let pcell = &raw mut cell;
    assert_eq!(sys::getcpu(pcell, pcell), 0);
    errno::set_raw(0);
    assert_eq!(sys::getcpu(without_provenance_mut(1), null_mut()), -1);
    assert_eq!(errno::get(), EFAULT);

    let mut vt = Vtimes::default();
    let pvt = &raw mut vt;
    assert_eq!(sys::vtimes(pvt, pvt), 0);
    errno::set_raw(0);
    assert_eq!(sys::vtimes(without_provenance_mut(1), null_mut()), -1);
    assert_eq!(errno::get(), EFAULT);

    errno::set_raw(0);
    assert_eq!(sys::getrusage(0, without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(sys::uname(without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(sys::sysinfo(without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(sys::sched_getparam(0, without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(sys::sched_setparam(0, without_provenance(1)), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(sys::sched_setscheduler(0, 0, without_provenance(1)), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(sys::sched_rr_get_interval(0, without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);
}

/// Clauses: s25_1_c_0, s25_3_c_1, s17_1_c_0, s17_6_c_1: `pipe`/`pipe2`, `mq_setattr`,
/// `getresuid`/`getresgid`, `getutmp`/`getutmpx`, and `getutid_r` handle aliased pointers and
/// invalid/unaligned pointers with `EFAULT`.
#[test]
fn ipc_and_users_aliasing_and_efault() {
    errno::set_raw(0);
    assert_eq!(ipc::pipe(without_provenance_mut(1)), -1);
    assert_eq!(errno::get(), EFAULT);
    errno::set_raw(0);
    assert_eq!(ipc::pipe2(without_provenance_mut(1), 0), -1);
    assert_eq!(errno::get(), EFAULT);

    // Optional POSIX mqueue in-place mq_setattr aliasing when the kernel supports mqueues.
    let qname = format!("/niji_cabi_raw_{}\0", std::process::id());
    let q = ipc::niji_mq_open4(qname.as_ptr().cast(), 0o102 | 0o2000000, 0o600, null());
    if q >= 0 {
        let mut attr = MqAttr::default();
        assert_eq!(ipc::mq_getattr(q, &raw mut attr), 0);
        let pattr = &raw mut attr;
        assert_eq!(ipc::mq_setattr(q, pattr.cast_const(), pattr), 0);
        errno::set_raw(0);
        assert_eq!(ipc::mq_getattr(q, without_provenance_mut(1)), -1);
        assert_eq!(errno::get(), EFAULT);
        assert_eq!(ipc::mq_close(q), 0);
        let _ = ipc::mq_unlink(qname.as_ptr().cast());
    }

    // getresuid(&u, &u, &u) and getresgid(&g, &g, &g) with all three pointers aliased.
    let mut u: c_uint = u32::MAX;
    let pu = &raw mut u;
    assert_eq!(usr::getresuid(pu, pu, pu), 0);
    assert_eq!(u, usr::getuid());
    errno::set_raw(0);
    assert_eq!(usr::getresuid(without_provenance_mut(1), pu, pu), -1);
    assert_eq!(errno::get(), EFAULT);

    let mut g: c_uint = u32::MAX;
    let pg = &raw mut g;
    assert_eq!(usr::getresgid(pg, pg, pg), 0);
    assert_eq!(g, usr::getgid());
    errno::set_raw(0);
    assert_eq!(usr::getresgid(pg, without_provenance_mut(1), pg), -1);
    assert_eq!(errno::get(), EFAULT);

    // getutmp(&u, &u) and getutmpx(&u, &u) in-place aliasing + misaligned getutid_r -> EFAULT.
    let mut rec = UT0;
    rec.ut_type = 7;
    rec.ut_pid = 4242;
    let prec = &raw mut rec;
    usr::getutmp(prec.cast_const(), prec);
    assert_eq!((rec.ut_type, rec.ut_pid), (7, 4242));
    usr::getutmpx(prec.cast_const(), prec);
    assert_eq!((rec.ut_type, rec.ut_pid), (7, 4242));

    let mut out = UT0;
    let mut res = 123usize;
    errno::set_raw(0);
    assert_eq!(usr::getutid_r(without_provenance(1), &raw mut out, &raw mut res), -1);
    assert_eq!(errno::get(), EFAULT);
    assert_eq!(res, 0);
}
