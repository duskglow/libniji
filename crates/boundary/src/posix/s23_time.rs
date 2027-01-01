//! Translation for spec §23: time (§23.1–§23.3 clocks and sleeping, §23.4 timers, §23.5–§23.6
//! broken-down time and zones, §23.7 formatting and parsing).
//!
//! `clock_gettime` reads the vDSO through `Sys` (P3). The older readings are translations of
//! it (D-23.1), and what glibc adds is in `niji_legacy::clock_compat`. Structures are typed
//! parameters (D-X.8). `alarm`, `ualarm` and the itimers are the kernel's shared timers
//! (D-23.2); `timerfd_*` are the system calls; the POSIX timers go through `crate::timer`,
//! which keeps the `SIGEV_THREAD` timers (D-23.3).
//!
//! Broken-down time and zones go through `crate::zone` (the zone engine is `niji::time`, the
//! process's zone and the globals `niji_legacy::time_compat`; D-23.4 to D-23.6). NULL
//! pointers are `EFAULT` (S6). Formatting and parsing go through `crate::timefmt` (the engines
//! `niji::time::{format, parse}` and `niji_legacy::getdate`; D-23.7).

use niji_abi::ctypes::{c_char, c_int, c_long, c_uint, c_void, locale_t, size_t, wchar_t};
use niji_abi::layout::{struct_ntptimeval, struct_timeb, struct_tm};
use niji_kernel::errno::{Errno, KResult};
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{
    Itimerspec, Itimerval, SigEvent, Timespec, Timeval, Timex, Timezone, Tms, CLOCK_MONOTONIC, CLOCK_PROCESS_CPUTIME_ID,
    CLOCK_REALTIME, CLOCK_THREAD_CPUTIME_ID,
};
use niji_legacy::clock_compat;
use niji_legacy::time_compat::ASCTIME_LEN;

use crate::cancel;
use crate::conv;
use crate::export;
use crate::locale;
use crate::posix::cptr;
use crate::raw;
use crate::ret;
use crate::strz;
use crate::sys::{self, CSys, CP};
use crate::timefmt;
use crate::timer;
use crate::zone;

export! { "GLIBC_2.17";
pub extern "C" fn clock_gettime(clock: c_int, ts: Option<&mut Timespec>) -> c_int {
    ret::store(ts, CSys.clock_gettime(clock))
}}

export! { "GLIBC_2.17";
pub extern "C" fn clock_getres(clock: c_int, res: Option<&mut Timespec>) -> c_int {
    ret::store_if(res, CSys.clock_getres(clock))
}}

export! { "GLIBC_2.17";
pub extern "C" fn clock_getcpuclockid(pid: c_int, id: Option<&mut c_int>) -> c_int {
    ret::errnum_store(id, clock_compat::clock_getcpuclockid(&CSys, pid))
}}

export! { asm "GLIBC_2.2.5";
pub extern "C" fn time(t: Option<&mut i64>) -> i64 {
    // Direct entry in machine/vdso.S (D-23.16): tail-jumps straight into the resolved vDSO `time`.
    sys::direct_time(t)
}}

export! { local "niji_hot_time_slow";
/// `time` before its vDSO slot is resolved (the first call), or on a kernel without a vDSO `time`,
/// reached by name from the direct entry `time` (machine/vdso.S).
// TIER(time_slow): fallback called from machine/vdso.S time entry before vDSO resolution.
pub extern "C" fn hot_time_slow(t: Option<&mut i64>) -> i64 {
    time_slow(t)
}}

/// Resolve the vDSO `time` slot and call it, or fall back to the clock syscall.
#[cold]
#[inline(never)]
// TIER(clock_compat::time): cold vDSO resolution and syscall fallback for time(2).
fn time_slow(mut t: Option<&mut i64>) -> i64 {
    if let Some(v) = CSys.vdso_time(t.as_deref_mut()) {
        return v;
    }
    ret::time_result(t, clock_compat::time(&CSys))
}

export! { "GLIBC_2.2.5";
pub extern "C" fn gettimeofday(tv: *mut Timeval, tz: *mut Timezone) -> c_int {
    read_timeofday(tv, tz)
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __gettimeofday(tv: *mut Timeval, tz: *mut Timezone) -> c_int {
    read_timeofday(tv, tz)
}}

/// `gettimeofday` per call: without a zone and with the vDSO slot resolved, the vDSO stores the
/// time itself; everything else is [`timeofday_slow`], out of line.
#[inline(always)]
fn read_timeofday(tv: *mut Timeval, tz: *mut Timezone) -> c_int {
    if tz.is_null() {
        match CSys.vdso_gettimeofday_ready(tv) {
            Ok(Ok(())) => return 0,
            Ok(r) => return timeofday_failed(r),
            Err(_) => {}
        }
    }
    timeofday_slow(tv, tz)
}

/// A vDSO `gettimeofday` that fell back to the system call inside the vDSO and failed: -1 and
/// errno, out of line so the per-call path keeps no register across the call.
#[cold]
#[inline(never)]
fn timeofday_failed(r: KResult<()>) -> c_int {
    ret::zero(r)
}

/// `gettimeofday` with a zone (zero-filled, D-23.1), before the vDSO slot is resolved, or on a
/// kernel without a vDSO `gettimeofday`.
#[cold]
#[inline(never)]
// TIER(clock_compat::gettimeofday): cold fallback for non-NULL tz, unresolved vDSO, or syscall.
fn timeofday_slow(tv: *mut Timeval, tz: *mut Timezone) -> c_int {
    if tz.is_null()
        && let Some(r) = CSys.vdso_gettimeofday(tv)
    {
        return ret::zero(r);
    }
    ret::zero(cptr::check_opt_mut(tv).and_then(|_| cptr::check_opt_mut(tz)).and_then(|_| {
        let (v, z) = clock_compat::gettimeofday(&CSys)?;
        cptr::write_opt(tv, v)?;
        cptr::write_opt(tz, z)
    }))
}

export! { "GLIBC_2.2.5";
pub extern "C" fn ftime(tb: Option<&mut struct_timeb>) -> c_int {
    ret::store(tb, clock_compat::ftime(&CSys))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn clock() -> c_long {
    clock_compat::clock(&CSys)
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn times(buf: Option<&mut Tms>) -> c_long {
    ret::value_store(buf, clock_compat::times(&CSys))
}}

export! { "GLIBC_2.16";
pub extern "C" fn timespec_get(ts: Option<&mut Timespec>, base: c_int) -> c_int {
    ret::base_store(ts, clock_compat::timespec_get(&CSys, base))
}}

export! { "GLIBC_2.34";
pub extern "C" fn timespec_getres(ts: Option<&mut Timespec>, base: c_int) -> c_int {
    ret::base_store(ts, clock_compat::timespec_getres(&CSys, base))
}}

export! { "GLIBC_2.17";
pub extern "C" fn clock_settime(clock: c_int, ts: *const Timespec) -> c_int {
    ret::zero(raw::clock_settime(clock, ts))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn settimeofday(tv: *const Timeval, tz: *const Timezone) -> c_int {
    ret::zero(settimeofday_raw(tv, tz))
}}

fn settimeofday_raw(tv: *const Timeval, tz: *const Timezone) -> KResult<()> {
    let tv = cptr::read_opt(tv)?;
    let tz = cptr::read_opt(tz)?;
    clock_compat::settimeofday(&CSys, tv.as_ref(), tz.as_ref())
}

// `stime` is a compat-only symbol: `stime@GLIBC_2.2.5`, no default version in 2.39. Old binaries
// resolve it in `libc.so.6`; a program linked anew (static or dynamic) must not find it, so the
// translation is exported under an internal name and a `.symver` stub
// (`csys/src/machine/compat_aliases.S`, generated by `cargo xtask compat-gen`) gives it the non-default version (single `@`; the stub's symbol is named `stime@GLIBC_2.2.5`, which no `stime`
// reference matches in `libc.a`). Tests call it as the plain Rust function (D-27.4).
crate::internal_entry! {
/// `stime`'s translation, exported only as `stime@GLIBC_2.2.5` (compat-only; see above).
pub extern "C" fn niji_compat_stime(t: Option<&i64>) -> c_int {
    ret::zero(conv::req(t).and_then(|t| clock_compat::stime(&CSys, conv::copy(t))))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn adjtime(delta: *const Timeval, old: *mut Timeval) -> c_int {
    ret::zero(adjtime_raw(delta, old))
}}

fn adjtime_raw(delta: *const Timeval, old: *mut Timeval) -> KResult<()> {
    cptr::check_opt_mut(old)?;
    let d = cptr::read_opt(delta)?;
    let prev = clock_compat::adjtime(&CSys, d.as_ref())?;
    cptr::write_opt(old, prev)
}

export! { "GLIBC_2.2.5";
pub extern "C" fn adjtimex(tx: *mut Timex) -> c_int {
    ret::int32(raw::clock_adjtime(CLOCK_REALTIME, tx))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __adjtimex(tx: *mut Timex) -> c_int {
    ret::int32(raw::clock_adjtime(CLOCK_REALTIME, tx))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn ntp_adjtime(tx: *mut Timex) -> c_int {
    ret::int32(raw::clock_adjtime(CLOCK_REALTIME, tx))
}}

export! { "GLIBC_2.14";
pub extern "C" fn clock_adjtime(clock: c_int, tx: *mut Timex) -> c_int {
    ret::int32(raw::clock_adjtime(clock, tx))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn ntp_gettime(ntv: Option<&mut clock_compat::NtpTimevalOld>) -> c_int {
    ret::state_store(ntv, clock_compat::ntp_gettime(&CSys))
}}

export! { "GLIBC_2.12";
pub extern "C" fn ntp_gettimex(ntv: Option<&mut struct_ntptimeval>) -> c_int {
    ret::state_store(ntv, clock_compat::ntp_gettimex(&CSys))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sleep(seconds: c_uint) -> c_uint {
    cancel::point(clock_compat::sleep(&CP, seconds))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn usleep(us: c_uint) -> c_int {
    cancel::point(ret::zero(clock_compat::usleep(&CP, us)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn nanosleep(req: *const Timespec, rem: *mut Timespec) -> c_int {
    cancel::point(ret::zero(nanosleep_raw(req, rem)))
}}

export! { "GLIBC_2.2.6";
pub extern "C" fn __nanosleep(req: *const Timespec, rem: *mut Timespec) -> c_int {
    cancel::point(ret::zero(nanosleep_raw(req, rem)))
}}

fn nanosleep_raw(req: *const Timespec, rem: *mut Timespec) -> KResult<()> {
    if req.is_null() {
        return Err(Errno::EFAULT);
    }
    sys::clock_nanosleep_raw::<true>(CLOCK_MONOTONIC, 0, req, rem)
}

export! { "GLIBC_2.17";
pub extern "C" fn clock_nanosleep(clock: c_int, flags: c_int, req: *const Timespec, rem: *mut Timespec) -> c_int {
    cancel::point(ret::errnum(clock_nanosleep_raw(clock, flags, req, rem)))
}}

fn clock_nanosleep_raw(clock: c_int, flags: c_int, req: *const Timespec, rem: *mut Timespec) -> KResult<()> {
    if req.is_null() {
        return Err(Errno::EFAULT);
    }
    let clock = match clock {
        CLOCK_THREAD_CPUTIME_ID => return Err(Errno::EINVAL),
        CLOCK_PROCESS_CPUTIME_ID => ((!0i32) << 3) | 2,
        c => c,
    };
    let flags = u32::try_from(flags).map_err(|_| Errno::EINVAL)?;
    sys::clock_nanosleep_raw::<true>(clock, flags, req, rem)
}

// ------------------------------------------------------------------------------ §23.4 timers

export! { "GLIBC_2.2.5";
pub extern "C" fn alarm(seconds: c_uint) -> c_uint {
    // It cannot fail (§23.4): the kernel's call always succeeds.
    CSys.alarm(seconds).unwrap_or(0)
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn ualarm(value: c_uint, interval: c_uint) -> c_uint {
    clock_compat::ualarm(&CSys, value, interval).unwrap_or_else(|e| ret::value_with(c_uint::MAX, Some(e)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn setitimer(which: c_int, new: *const Itimerval, old: *mut Itimerval) -> c_int {
    // A NULL setting is EFAULT (S6; the kernel would take it as zero, which it deprecates).
    ret::zero(raw::setitimer(conv::bits(which), new, old))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn getitimer(which: c_int, cur: *mut Itimerval) -> c_int {
    ret::zero(raw::getitimer(conv::bits(which), cur))
}}

export! { "GLIBC_2.34";
pub extern "C" fn timer_create(clock: c_int, event: Option<&SigEvent>, id: Option<&mut *mut c_void>) -> c_int {
    // UNSAFE(slice) SAFETY: a SIGEV_THREAD event's sigev_notify_attributes is NULL or an initialised pthread_attr_t (§22.2).
    ret::zero(conv::req(id).and_then(|id| timer::create(crate::heap::grant(), clock, event, unsafe { conv::opt_obj64(timer::attributes(event)) }).map(|t| *id = ret::addr(t))))
}}

export! { "GLIBC_2.34";
pub extern "C" fn timer_delete(id: *mut c_void) -> c_int {
    ret::zero(timer::delete(conv::addr(id)))
}}

export! { "GLIBC_2.34";
pub extern "C" fn timer_settime(id: *mut c_void, flags: c_int, new: *const Itimerspec, old: *mut Itimerspec) -> c_int {
    ret::zero(timer::settime(conv::addr(id), flags, new, old))
}}

export! { "GLIBC_2.34";
pub extern "C" fn timer_gettime(id: *mut c_void, cur: *mut Itimerspec) -> c_int {
    ret::zero(timer::gettime(conv::addr(id), cur))
}}

export! { "GLIBC_2.34";
pub extern "C" fn timer_getoverrun(id: *mut c_void) -> c_int {
    ret::int32(timer::getoverrun(conv::addr(id)))
}}

crate::internal_entry! {
/// `timer_create@GLIBC_2.2.5`: old 32-bit `timer_t` ABI (writes 4 bytes only).
pub extern "C" fn niji_compat_timer_create(clock: c_int, event: Option<&SigEvent>, id: Option<&mut i32>) -> c_int {
    ret::zero(conv::req(id).and_then(|id| {
        timer::create_compat(
            crate::heap::grant(),
            clock,
            event,
            // UNSAFE(slice): sigev_notify_attributes is NULL or an initialised pthread_attr_t (§22.2).
            // SAFETY: validated by the caller per POSIX sigevent contract; conv::opt_obj64 handles NULL.
            unsafe { conv::opt_obj64(timer::attributes(event)) },
        )
        .map(|t| *id = t)
    }))
}}

crate::internal_entry! {
/// `timer_delete@GLIBC_2.2.5`: old 32-bit `timer_t` ABI.
pub extern "C" fn niji_compat_timer_delete(id: c_int) -> c_int {
    ret::zero(timer::delete_compat(id))
}}

crate::internal_entry! {
/// `timer_settime@GLIBC_2.2.5`: old 32-bit `timer_t` ABI.
pub extern "C" fn niji_compat_timer_settime(
    id: c_int,
    flags: c_int,
    new: *const Itimerspec,
    old: *mut Itimerspec,
) -> c_int {
    ret::zero(timer::settime_compat(id, flags, new, old))
}}

crate::internal_entry! {
/// `timer_gettime@GLIBC_2.2.5`: old 32-bit `timer_t` ABI.
pub extern "C" fn niji_compat_timer_gettime(id: c_int, cur: *mut Itimerspec) -> c_int {
    ret::zero(timer::gettime_compat(id, cur))
}}

crate::internal_entry! {
/// `timer_getoverrun@GLIBC_2.2.5`: old 32-bit `timer_t` ABI.
pub extern "C" fn niji_compat_timer_getoverrun(id: c_int) -> c_int {
    ret::int32(timer::getoverrun_compat(id))
}}

export! { "GLIBC_2.8";
pub extern "C" fn timerfd_create(clock: c_int, flags: c_int) -> c_int {
    ret::fd(CSys.timerfd_create(clock, conv::bits(flags)))
}}

export! { "GLIBC_2.8";
pub extern "C" fn timerfd_settime(fd: c_int, flags: c_int, new: *const Itimerspec, old: *mut Itimerspec) -> c_int {
    ret::zero(raw::timerfd_settime(conv::fd(fd), conv::bits(flags), new, old))
}}

export! { "GLIBC_2.8";
pub extern "C" fn timerfd_gettime(fd: c_int, cur: *mut Itimerspec) -> c_int {
    ret::zero(raw::timerfd_gettime(conv::fd(fd), cur))
}}

// ------------------------------------------------------------------------------ §23.5 broken-down time

export! { "GLIBC_2.2.5";
pub extern "C" fn gmtime_r(t: Option<&i64>, out: Option<&mut struct_tm>) -> *mut struct_tm {
    ret::null(zone::store_tm(out, conv::req(t).and_then(|t| zone::gmtime(*t))))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __gmtime_r(t: Option<&i64>, out: Option<&mut struct_tm>) -> *mut struct_tm {
    ret::null(zone::store_tm(out, conv::req(t).and_then(|t| zone::gmtime(*t))))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn gmtime(t: Option<&i64>) -> *mut struct_tm {
    ret::null(conv::req(t).and_then(|t| zone::gmtime(*t)).and_then(zone::static_tm))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn localtime_r(t: Option<&i64>, out: Option<&mut struct_tm>) -> *mut struct_tm {
    ret::null(zone::store_tm(out, conv::req(t).and_then(|t| zone::localtime_r(*t))))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn localtime(t: Option<&i64>) -> *mut struct_tm {
    ret::null(conv::req(t).and_then(|t| zone::localtime(*t)).and_then(zone::static_tm))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn mktime(tm: Option<&mut struct_tm>) -> i64 {
    ret::long(conv::req(tm).and_then(zone::mktime))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn timelocal(tm: Option<&mut struct_tm>) -> i64 {
    ret::long(conv::req(tm).and_then(zone::mktime))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn timegm(tm: Option<&mut struct_tm>) -> i64 {
    ret::long(conv::req(tm).and_then(zone::timegm))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn difftime(t1: i64, t0: i64) -> f64 {
    niji::time::difftime(t1, t0)
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn dysize(year: c_int) -> c_int {
    niji::time::dysize(year)
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn asctime(tm: Option<&struct_tm>) -> *mut c_char {
    ret::null(conv::req(tm).and_then(zone::asctime_static))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn asctime_r(tm: Option<&struct_tm>, buf: *mut c_char) -> *mut c_char {
    // UNSAFE(slice) SAFETY: buf is NULL or has room for 26 bytes (§23.5's fixed format).
    ret::null(conv::req(tm).and_then(|tm| zone::asctime_into(tm, unsafe { conv::buf_mut(buf.cast(), ASCTIME_LEN) }?)).map(|()| conv::addr(buf)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn ctime(t: Option<&i64>) -> *mut c_char {
    ret::null(conv::req(t).and_then(|t| zone::ctime(*t)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn ctime_r(t: Option<&i64>, buf: *mut c_char) -> *mut c_char {
    // UNSAFE(slice) SAFETY: buf is NULL or has room for 26 bytes (§23.5's fixed format).
    ret::null(conv::req(t).and_then(|t| zone::ctime_r(*t, unsafe { conv::buf_mut(buf.cast(), ASCTIME_LEN) }?)).map(|()| conv::addr(buf)))
}}

// ------------------------------------------------------------------------------ §23.6 time zones

export! { "GLIBC_2.2.5";
pub extern "C" fn tzset() {
    zone::tzset()
}}

// ------------------------------------------------------------------------------ §23.7 formatting and parsing

export! { "GLIBC_2.2.5";
pub extern "C" fn strftime(s: *mut c_char, max: size_t, fmt: *const c_char, tm: Option<&struct_tm>) -> size_t {
    // UNSAFE(slice) SAFETY: s has room for max bytes; fmt is a string (§23.7).
    ret::size0(timefmt::strftime(unsafe { conv::buf_mut(s.cast(), max) }, unsafe { strz::strz(fmt) }, tm, locale::view()))
}}

export! { "GLIBC_2.3";
pub extern "C" fn strftime_l(s: *mut c_char, max: size_t, fmt: *const c_char, tm: Option<&struct_tm>, loc: locale_t) -> size_t {
    // UNSAFE(slice) SAFETY: as strftime.
    ret::size0(timefmt::strftime(unsafe { conv::buf_mut(s.cast(), max) }, unsafe { strz::strz(fmt) }, tm, locale::view_of(conv::addr(loc))))
}}

export! { "GLIBC_2.3";
pub extern "C" fn __strftime_l(s: *mut c_char, max: size_t, fmt: *const c_char, tm: Option<&struct_tm>, loc: locale_t) -> size_t {
    // UNSAFE(slice) SAFETY: as strftime.
    ret::size0(timefmt::strftime(unsafe { conv::buf_mut(s.cast(), max) }, unsafe { strz::strz(fmt) }, tm, locale::view_of(conv::addr(loc))))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn wcsftime(s: *mut wchar_t, max: size_t, fmt: *const wchar_t, tm: Option<&struct_tm>) -> size_t {
    // UNSAFE(slice) SAFETY: s has room for max wide characters; fmt is a wide string (§23.7).
    ret::size0(timefmt::wcsftime(unsafe { conv::wide_mut(s, max) }, unsafe { strz::wcsz(fmt) }, tm, locale::current()))
}}

export! { "GLIBC_2.3";
pub extern "C" fn wcsftime_l(s: *mut wchar_t, max: size_t, fmt: *const wchar_t, tm: Option<&struct_tm>, loc: locale_t) -> size_t {
    // UNSAFE(slice) SAFETY: as wcsftime.
    ret::size0(timefmt::wcsftime(unsafe { conv::wide_mut(s, max) }, unsafe { strz::wcsz(fmt) }, tm, locale::of(conv::addr(loc))))
}}

export! { "GLIBC_2.3";
pub extern "C" fn __wcsftime_l(s: *mut wchar_t, max: size_t, fmt: *const wchar_t, tm: Option<&struct_tm>, loc: locale_t) -> size_t {
    // UNSAFE(slice) SAFETY: as wcsftime.
    ret::size0(timefmt::wcsftime(unsafe { conv::wide_mut(s, max) }, unsafe { strz::wcsz(fmt) }, tm, locale::of(conv::addr(loc))))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn strptime(s: *const c_char, fmt: *const c_char, tm: Option<&mut struct_tm>) -> *mut c_char {
    // UNSAFE(slice) SAFETY: s and fmt are strings (§23.7).
    ret::ptr(ret::size0(timefmt::strptime_auto(unsafe { strz::c_bytes(s) }, unsafe { strz::c_bytes(fmt) }, tm, None)))
}}

export! { "GLIBC_2.3.2";
pub extern "C" fn strptime_l(s: *const c_char, fmt: *const c_char, tm: Option<&mut struct_tm>, loc: locale_t) -> *mut c_char {
    // UNSAFE(slice) SAFETY: as strptime.
    ret::ptr(ret::size0(timefmt::strptime_auto(unsafe { strz::c_bytes(s) }, unsafe { strz::c_bytes(fmt) }, tm, Some(conv::addr(loc)))))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn getdate(s: *const c_char) -> *mut struct_tm {
    // UNSAFE(slice) SAFETY: s is a string (§23.7).
    ret::ptr(timefmt::getdate(unsafe { strz::strz(s) }))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn getdate_r(s: *const c_char, res: Option<&mut struct_tm>) -> c_int {
    // UNSAFE(slice) SAFETY: s is a string (§23.7).
    timefmt::getdate_r(unsafe { strz::strz(s) }, res)
}}
