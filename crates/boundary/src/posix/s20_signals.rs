//! Translation for spec §20: signals (§20.1–20.9).
//!
//! The internal signal is 32 alone (D-20.1), so `SIGRTMIN` is 33. Actions and sets are
//! converted by `niji_legacy::signal_compat`, which never lets a C caller block, catch or see
//! the internal signal; the handler's address reaches the kernel through `crate::raw`, with
//! the library's restorer (D-20.2, ⚑ KERN). `signal` has BSD semantics (D-20.4). `psignal` writes through
//! the `stderr` stream; `psiginfo` writes to descriptor 2 behind the stream's back (as glibc's does).

use niji_abi::ctypes::{c_char, c_int, c_void};
use niji_abi::layout::sigset_t;
use niji_kernel::errno::KResult;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{SigInfo, StackT, Timespec};
use niji_legacy::signal_compat::{self, CSigaction, CSigstack, CSigvec};

use crate::cancel;
use crate::conv;
use crate::export;
use crate::posix::cptr;
use crate::raw;
use crate::ret;
use crate::strz;
use crate::sys::{self, CSys, CP};

export! { "GLIBC_2.2.5";
pub extern "C" fn __libc_current_sigrtmin() -> c_int {
    signal_compat::current_rtmin()
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __libc_current_sigrtmax() -> c_int {
    signal_compat::current_rtmax()
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __libc_allocate_rtsig(high: c_int) -> c_int {
    signal_compat::allocate_rtsig(conv::flag(high))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigaction(sig: c_int, act: *const CSigaction, oact: *mut CSigaction) -> c_int {
    ret::zero(sigaction_raw(sig, act, oact))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __sigaction(sig: c_int, act: *const CSigaction, oact: *mut CSigaction) -> c_int {
    ret::zero(sigaction_raw(sig, act, oact))
}}

fn sigaction_raw(sig: c_int, act: *const CSigaction, oact: *mut CSigaction) -> KResult<()> {
    cptr::check_opt_mut(oact)?;
    let new = cptr::read_opt(act)?;
    let prev = signal_compat::sigaction(sig, new.as_ref(), sys::restorer_addr(), raw::sigaction)?;
    cptr::write_opt(oact, prev)
}

export! { "GLIBC_2.2.5";
pub extern "C" fn signal(sig: c_int, handler: usize) -> usize {
    ret::handler(signal_compat::bsd_signal(sig, handler, sys::restorer_addr(), raw::sigaction))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn bsd_signal(sig: c_int, handler: usize) -> usize {
    ret::handler(signal_compat::bsd_signal(sig, handler, sys::restorer_addr(), raw::sigaction))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn ssignal(sig: c_int, handler: usize) -> usize {
    ret::handler(signal_compat::bsd_signal(sig, handler, sys::restorer_addr(), raw::sigaction))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sysv_signal(sig: c_int, handler: usize) -> usize {
    ret::handler(signal_compat::sysv_signal(sig, handler, sys::restorer_addr(), raw::sigaction))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __sysv_signal(sig: c_int, handler: usize) -> usize {
    ret::handler(signal_compat::sysv_signal(sig, handler, sys::restorer_addr(), raw::sigaction))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn siginterrupt(sig: c_int, flag: c_int) -> c_int {
    ret::zero(signal_compat::siginterrupt(sig, conv::flag(flag), sys::restorer_addr(), raw::sigaction))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigset(sig: c_int, disp: usize) -> usize {
    ret::handler(signal_compat::sigset(&CSys, sig, disp, sys::restorer_addr(), raw::sigaction))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sighold(sig: c_int) -> c_int {
    ret::zero(signal_compat::sighold(&CSys, sig, true))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigrelse(sig: c_int) -> c_int {
    ret::zero(signal_compat::sighold(&CSys, sig, false))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigignore(sig: c_int) -> c_int {
    ret::zero(signal_compat::sigignore(sig, sys::restorer_addr(), raw::sigaction))
}}

crate::internal_entry! {
/// `sigvec@GLIBC_2.2.5`: legacy BSD signal interface.
pub extern "C" fn niji_compat_sigvec(sig: c_int, vec: *const CSigvec, ovec: *mut CSigvec) -> c_int {
    ret::zero(sigvec_raw(sig, vec, ovec))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigvec(sig: c_int, vec: *const CSigvec, ovec: *mut CSigvec) -> c_int {
    niji_compat_sigvec(sig, vec, ovec)
}}

fn sigvec_raw(sig: c_int, vec: *const CSigvec, ovec: *mut CSigvec) -> KResult<()> {
    cptr::check_opt_mut(ovec)?;
    let new = cptr::read_opt(vec)?;
    let prev = signal_compat::sigvec(sig, new.as_ref(), sys::restorer_addr(), raw::sigaction)?;
    cptr::write_opt(ovec, prev)
}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigreturn(_context: *mut c_void) -> c_int {
    ret::zero(signal_compat::sigreturn())
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn gsignal(sig: c_int) -> c_int {
    ret::zero(signal_compat::raise(&CSys, sig))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn raise(sig: c_int) -> c_int {
    ret::zero(signal_compat::raise(&CSys, sig))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigprocmask(how: c_int, set: *const sigset_t, oset: *mut sigset_t) -> c_int {
    ret::zero(sigprocmask_raw(how, set, oset))
}}

export! { "GLIBC_2.32";
pub extern "C" fn pthread_sigmask(how: c_int, set: *const sigset_t, oset: *mut sigset_t) -> c_int {
    ret::errnum(sigprocmask_raw(how, set, oset))
}}

/// `sigprocmask`/`pthread_sigmask` on raw pointers: reads only the first word of `set` before the
/// kernel call and writes only the first word of `oset` (leaving words 1..15 intact).
fn sigprocmask_raw(how: c_int, set: *const sigset_t, oset: *mut sigset_t) -> KResult<()> {
    cptr::check_opt_mut(oset)?;
    let input = cptr::read_opt(set.cast::<u64>())?.map(|w0| {
        let mut s = sigset_t { __val: [0; 16] };
        s.__val[0] = w0;
        s
    });
    let old = signal_compat::sigprocmask(&CSys, how, input.as_ref())?;
    cptr::write_opt(oset.cast::<u64>(), old)
}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigemptyset(set: Option<&mut sigset_t>) -> c_int {
    ret::zero(conv::req(set).map(signal_compat::emptyset))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigfillset(set: Option<&mut sigset_t>) -> c_int {
    ret::zero(conv::req(set).map(signal_compat::fillset))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigaddset(set: Option<&mut sigset_t>, sig: c_int) -> c_int {
    ret::zero(conv::req(set).and_then(|s| signal_compat::addset(s, sig)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigdelset(set: Option<&mut sigset_t>, sig: c_int) -> c_int {
    ret::zero(conv::req(set).and_then(|s| signal_compat::delset(s, sig)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigismember(set: Option<&sigset_t>, sig: c_int) -> c_int {
    ret::int(conv::req(set).and_then(|s| signal_compat::ismember(s, sig)).map(i64::from))
}}

crate::internal_entry! {
/// `__sigaddset@GLIBC_2.2.5`.
pub extern "C" fn niji_compat___sigaddset(set: Option<&mut sigset_t>, sig: c_int) -> c_int {
    conv::req(set).map_or(0, |s| signal_compat::raw_op(s, sig, b'+'))
}}
crate::internal_entry! {
/// `__sigdelset@GLIBC_2.2.5`.
pub extern "C" fn niji_compat___sigdelset(set: Option<&mut sigset_t>, sig: c_int) -> c_int {
    conv::req(set).map_or(0, |s| signal_compat::raw_op(s, sig, b'-'))
}}
crate::internal_entry! {
/// `__sigismember@GLIBC_2.2.5`.
pub extern "C" fn niji_compat___sigismember(set: Option<&sigset_t>, sig: c_int) -> c_int {
    conv::req(set).map_or(0, |s| signal_compat::raw_ismember(s, sig))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __sigaddset(set: Option<&mut sigset_t>, sig: c_int) -> c_int {
    niji_compat___sigaddset(set, sig)
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __sigdelset(set: Option<&mut sigset_t>, sig: c_int) -> c_int {
    niji_compat___sigdelset(set, sig)
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __sigismember(set: Option<&sigset_t>, sig: c_int) -> c_int {
    niji_compat___sigismember(set, sig)
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigisemptyset(set: Option<&sigset_t>) -> c_int {
    ret::int(conv::req(set).map(|s| i64::from(signal_compat::isemptyset(s))))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigandset(dest: *mut sigset_t, a: *const sigset_t, b: *const sigset_t) -> c_int {
    ret::zero(combine_sets(dest, a, b, false))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigorset(dest: *mut sigset_t, a: *const sigset_t, b: *const sigset_t) -> c_int {
    ret::zero(combine_sets(dest, a, b, true))
}}

fn combine_sets(dest: *mut sigset_t, a: *const sigset_t, b: *const sigset_t, or: bool) -> KResult<()> {
    cptr::check_mut(dest)?;
    let av = cptr::read(a)?;
    let bv = cptr::read(b)?;
    cptr::write(dest, signal_compat::combine(&av, &bv, or))
}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigblock(mask: c_int) -> c_int {
    ret::signed(signal_compat::sigblock(&CSys, mask).map(i64::from))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigsetmask(mask: c_int) -> c_int {
    ret::signed(signal_compat::sigsetmask(&CSys, mask).map(i64::from))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn siggetmask() -> c_int {
    ret::signed(signal_compat::siggetmask(&CSys).map(i64::from))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __sigpause(sig_or_mask: c_int, is_sig: c_int) -> c_int {
    ret::zero(signal_compat::sigpause(&CSys, sig_or_mask, conv::flag(is_sig)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigpause(mask: c_int) -> c_int {
    ret::zero(signal_compat::sigpause(&CSys, mask, false))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __xpg_sigpause(sig: c_int) -> c_int {
    ret::zero(signal_compat::sigpause(&CSys, sig, true))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn kill(pid: c_int, sig: c_int) -> c_int {
    ret::zero(CSys.kill(pid, sig))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn killpg(pgrp: c_int, sig: c_int) -> c_int {
    ret::zero(signal_compat::killpg(&CSys, pgrp, sig))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigqueue(pid: c_int, sig: c_int, value: u64) -> c_int {
    ret::zero(signal_compat::sigqueue(&CSys, pid, sig, value))
}}

export! { "GLIBC_2.30";
pub extern "C" fn tgkill(tgid: c_int, tid: c_int, sig: c_int) -> c_int {
    ret::zero(CSys.tgkill(tgid, tid, sig))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn pause() -> c_int {
    cancel::point(ret::zero(CP.pause()))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigsuspend(mask: Option<&sigset_t>) -> c_int {
    cancel::point(ret::zero(conv::req(mask).and_then(|m| signal_compat::sigsuspend(&CP, m))))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __sigsuspend(mask: Option<&sigset_t>) -> c_int {
    cancel::point(ret::zero(conv::req(mask).and_then(|m| signal_compat::sigsuspend(&CP, m))))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigwait(set: Option<&sigset_t>, sig: Option<&mut c_int>) -> c_int {
    cancel::point(ret::errnum_store(sig, conv::req(set).and_then(|s| signal_compat::sigwait(&CP, s))))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigwaitinfo(set: Option<&sigset_t>, info: Option<&mut SigInfo>) -> c_int {
    cancel::point(ret::int32(conv::req(set).and_then(|s| signal_compat::sigtimedwait(&CP, s, info, None))))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigtimedwait(set: Option<&sigset_t>, info: Option<&mut SigInfo>, timeout: Option<&Timespec>) -> c_int {
    cancel::point(ret::int32(conv::req(set).and_then(|s| signal_compat::sigtimedwait(&CP, s, info, timeout))))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigpending(set: Option<&mut sigset_t>) -> c_int {
    ret::store(set, signal_compat::sigpending(&CSys))
}}

export! { "GLIBC_2.7";
pub extern "C" fn signalfd(fd: c_int, mask: Option<&sigset_t>, flags: c_int) -> c_int {
    ret::fd(conv::req(mask).and_then(|m| CSys.signalfd(conv::opt_fd(fd), &signal_compat::kernel_set(m), conv::bits(flags))))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigaltstack(ss: *const StackT, oss: *mut StackT) -> c_int {
    ret::zero(raw::sigaltstack_raw(ss, oss))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sigstack(ss: *const CSigstack, oss: *mut CSigstack) -> c_int {
    ret::zero(sigstack_raw(ss, oss))
}}

fn sigstack_raw(ss: *const CSigstack, oss: *mut CSigstack) -> KResult<()> {
    cptr::check_opt_mut(oss)?;
    let old = signal_compat::sigstack(!ss.is_null(), || raw::sigaltstack(None))?;
    cptr::write_opt(oss, old)
}

export! { "GLIBC_2.2.5";
pub extern "C" fn strsignal(sig: c_int) -> *mut c_char {
    ret::ptr(crate::thread::with_result_slot(niji_rt::thread::SLOT_STRSIGNAL, |s| signal_compat::strsignal(sig, s)))
}}

export! { "GLIBC_2.32";
pub extern "C" fn sigdescr_np(sig: c_int) -> *const c_char {
    ret::ptr(signal_compat::text_addr(signal_compat::sigdescr(sig)))
}}

export! { "GLIBC_2.32";
pub extern "C" fn sigabbrev_np(sig: c_int) -> *const c_char {
    ret::ptr(signal_compat::text_addr(signal_compat::sigabbrev(sig)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn psignal(sig: c_int, s: *const c_char) {
    // UNSAFE(slice) SAFETY: s is NULL or a NUL-terminated string (§20.8).
    unsafe { strz::strz_opt(s) }.map_or((), |p| psignal_stream(sig, p))
}}

/// `psiginfo` writes each piece to descriptor 2 itself, not through the stream (glibc 2.39: ahead of
/// the stream's pending text, even after `fclose(stderr)`, no error flag); a failed write leaves its
/// error in `errno`, a successful one leaves `errno` alone.
fn psiginfo_direct(bytes: &[u8]) {
    if let Err(e) = Sys::write(&CSys, niji_kernel::Fd::new(2), bytes) {
        crate::errno::set(e);
    }
}

/// `psignal`'s text goes through the `stderr` stream, as `perror`'s does: after any text pending
/// in its buffer, in its orientation (an undecided stream becomes byte-oriented), setting its
/// error flag when descriptor 2 cannot be written, and nothing at all once the stream is closed
/// (observed on glibc 2.39). `errno` is kept unless the write failed. One write when memory allows.
fn psignal_stream(sig: c_int, prefix: Option<&[u8]>) {
    let saved = crate::errno::get();
    let mut whole = niji::mem::TryVec::new();
    let mut joined = true;
    signal_compat::psignal(sig, prefix, |b| joined = joined && whole.extend_from_slice(b).is_ok());
    if joined {
        crate::report::emit(&[whole.as_slice()], true, saved);
    } else {
        signal_compat::psignal(sig, prefix, |b| crate::report::emit(&[b], true, saved));
    }
}

export! { "GLIBC_2.10";
pub extern "C" fn psiginfo(info: Option<&SigInfo>, s: *const c_char) {
    // UNSAFE(slice) SAFETY: s is NULL or a NUL-terminated string (§20.8).
    unsafe { strz::strz_opt(s) }.ok().zip(info).map_or((), |(p, i)| signal_compat::psiginfo(i, p, psiginfo_direct))
}}
