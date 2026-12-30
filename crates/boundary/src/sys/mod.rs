//! `CSys`: the production implementation of `niji_kernel::{Sys, Machine}`. Safe code.
//!
//! Each method converts typed arguments to the C layer's register arguments, calls one
//! class-*sys* wrapper, and decodes the raw result (`Errno::decode`, rule X3). Pointers are
//! derived only from the references and slices the method received, so the kernel only
//! touches memory the caller lent for that purpose. The few checks here exist for
//! soundness, not policy (decision D-X.9): `MAP_FIXED` and `SHM_REMAP` are refused, lengths
//! handed to the kernel never exceed the Rust buffer, and a `Region`'s bookkeeping follows
//! each successful change.
//!
//! Clocks, `gettimeofday`, `time` and `getcpu` go through the vDSO when the kernel provides it
//! (rule P3); the symbols are resolved once, lazily.

#![allow(clippy::as_conversions)] // register-width reinterpretation is the kernel ABI (⚑ KERN)

use core::convert::Infallible;
use core::ffi::c_void;
use core::ptr;
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};

use niji_kernel::errno::{Errno, KResult};
use niji_kernel::fd::Fd;
use niji_kernel::machine::{Machine, X87Env, MXCSR_DEFINED};
use niji_kernel::mem::{
    IoVec, IoVecMut, KPtrArray, MMsgHdr, MMsgHdrMut, MsgHdr, MsgHdrMut, Region, RegionKind, RemoteIoVec, PAGE_SIZE,
};
use niji_kernel::ops::*;
use niji_kernel::path::KStr;
use niji_kernel::sys::{Disposition, FsValue, FutexArg, Sys};
use niji_kernel::uapi::*;
use niji_kernel::{auxv, vdso};

use crate::conv;
use crate::ffi;
use crate::ffi_sys::*;
use crate::nr;


/// The kernel, reached through the C syscall layer. A zero-sized value. With `CP` the blocking
/// calls are cancellation points (C0.2, D-22.11): they run inside the C layer's cancellation
/// window. Only the exports that are cancellation points use that form ([`CP`]); every other
/// use, the library's own reads included, cannot be cancelled ([`CSys`]).
#[derive(Clone, Copy, Default, Debug)]
pub struct CSysImpl<const CP: bool>;

/// The kernel (no call is a cancellation point).
pub type CSys = CSysImpl<false>;

/// The kernel value.
#[allow(non_upper_case_globals)]
pub const CSys: CSys = CSysImpl;

/// The kernel for the exports that are cancellation points.
pub type Cp = CSysImpl<true>;

/// The cancellation-point kernel value.
pub const CP: Cp = CSysImpl;

/// A system-call argument as a register.
trait Arg {
    fn raw(self) -> i64;
}
impl Arg for i64 {
    fn raw(self) -> i64 {
        self
    }
}
impl Arg for *const c_void {
    fn raw(self) -> i64 {
        self.expose_provenance() as i64
    }
}
impl Arg for *mut c_void {
    fn raw(self) -> i64 {
        self.expose_provenance() as i64
    }
}

/// System call `nr`: inside the cancellation window when `CP` and the calling thread has a
/// descriptor (D-22.11), the plain path otherwise.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn call<const CP: bool>(nr: i64, a: [i64; 6]) -> i64 {
    let [a0, a1, a2, a3, a4, a5] = a;
    if CP
        && let Some(r) = crate::thread::with_current_desc(|d| {
            let r =
                // UNSAFE(extern) SAFETY: cancellation state word is a live atomic and syscall arguments satisfy the Linux kernel ABI.
                unsafe { ffi::niji_machine_syscall_cancel(&d.cancel, nr, a0, a1, a2, a3, a4, a5) };
            // -ECANCELED (125) from the window, or an interruption, while a request is due: the
            // export acts once its result is formed (`crate::cancel::point`).
            if found_due(&d.cancel, r) {
                d.cancel.fetch_or(niji_rt::thread::CANCEL_HIT, core::sync::atomic::Ordering::AcqRel);
            }
            r
        })
    {
        return r;
    }
    // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `syscall(2)`.
    unsafe { niji_sys_syscall(nr, a0, a1, a2, a3, a4, a5) }
}

/// System call `nr` with at most four arguments as a cancellation point (D-22.11),
/// acting on a due request itself (no `CANCEL_HIT` round trip through [`crate::cancel::point`]).
/// The window's first instruction is the one load that decides "nothing can be acted on", in a
/// single-threaded process and in every thread alike; what follows it is unchanged: -ECANCELED
/// from the window, or an interruption while a request is due, sets `errno` from the result and
/// acts, exactly as `call::<true>` followed by `point` did.
#[inline]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn point4(nr: i64, a0: i64, a1: i64, a2: i64, a3: i64) -> i64 {
    let Some((r, due)) = crate::thread::with_current_desc(|d| {
        let r =
            // UNSAFE(extern) SAFETY: cancellation state word is a live atomic and syscall arguments satisfy the Linux kernel ABI.
            unsafe { ffi::niji_machine_syscall_cancel4(&d.cancel, nr, a0, a1, a2, a3) };
        (r, found_due(&d.cancel, r))
    }) else {
        // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `syscall(2)`.
        return unsafe { niji_sys_syscall(nr, a0, a1, a2, a3, 0, 0) };
    };
    if due {
        crate::cancel::act(r);
    }
    r
}

/// D-22.11: a point's raw result `r` acts on a request only when the word says it
/// is due. -ECANCELED from the window implies that (the window returns it only for a due request,
/// and only the thread itself can make a due request not due); a kernel's own ECANCELED (a
/// timerfd read after a clock change, a seccomp filter) with no request due is an ordinary error.
#[inline]
pub(crate) fn found_due(word: &core::sync::atomic::AtomicU32, r: i64) -> bool {
    (r == -125 || r == -4) && niji_rt::thread::cancel_due(word.load(Ordering::Acquire))
}

/// The direct entries' error path (machine/points.S): a due request is acted on,
/// with errno from `r`, for an error result `r` that [`found_due`] accepts, or for any result of
/// `close` (`closed`: the descriptor is closed regardless, §22.3); otherwise `r` is returned.
pub(crate) fn point_result(r: i64, closed: bool) -> i64 {
    let due = crate::thread::with_current_desc(|d| {
        if closed { niji_rt::thread::cancel_due(d.cancel.load(Ordering::Acquire)) } else { found_due(&d.cancel, r) }
    })
    .unwrap_or(false);
    if due {
        crate::cancel::act(r);
    }
    r
}

/// `read` through its direct entry (machine/points.S): the C result, errno set on failure.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn direct_read(fd: i32, buf: *mut c_void, n: usize) -> isize {
    // UNSAFE(extern) SAFETY: caller's C I/O contract guarantees buffer validity for the requested byte count.
    unsafe { ffi::niji_machine_read(fd, buf, n) }
}

/// `write` through its direct entry (machine/points.S).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn direct_write(fd: i32, buf: *const c_void, n: usize) -> isize {
    // UNSAFE(extern) SAFETY: caller's C I/O contract guarantees buffer validity for the requested byte count.
    unsafe { ffi::niji_machine_write(fd, buf, n) }
}

/// `pread` through its direct entry (machine/points.S).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn direct_pread(fd: i32, buf: *mut c_void, n: usize, off: i64) -> isize {
    // UNSAFE(extern) SAFETY: caller's C I/O contract guarantees buffer validity for the requested byte count.
    unsafe { ffi::niji_machine_pread(fd, buf, n, off) }
}

/// `pwrite` through its direct entry (machine/points.S).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn direct_pwrite(fd: i32, buf: *const c_void, n: usize, off: i64) -> isize {
    // UNSAFE(extern) SAFETY: caller's C I/O contract guarantees buffer validity for the requested byte count.
    unsafe { ffi::niji_machine_pwrite(fd, buf, n, off) }
}

/// `close` through its direct entry (machine/points.S).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn direct_close(fd: i32) -> i32 {
    // UNSAFE(extern) SAFETY: caller's C I/O contract guarantees buffer validity for the requested byte count.
    unsafe { ffi::niji_machine_close(fd) }
}

/// `time` through its direct entry (machine/vdso.S).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn direct_time(t: Option<&mut i64>) -> i64 {
    // UNSAFE(extern) SAFETY: `t` is `None` (NULL) or a valid mutable reference to an `i64`.
    unsafe { ffi::niji_machine_time(om(t)) }
}

/// Mark asynchronous I/O as started (before its first request or internal descriptor): from
/// then on the direct `close` takes the Rust path (`crate::aio::closing`).
pub(crate) fn mark_aio_used() {
    if !ffi::niji_machine_aio_used.load(Ordering::Relaxed) {
        ffi::niji_machine_aio_used.store(true, Ordering::Release);
    }
}

/// `read(2)` as a cancellation point: the raw result (`ret::raw_ssize`).
pub(crate) fn read_point(fd: Fd, buf: &mut [u8]) -> i64 {
    point4(nr::READ, f(fd), Arg::raw(bm(buf)), z(buf.len()), 0)
}

/// `pread64(2)` as a cancellation point: the raw result (`ret::raw_ssize`).
pub(crate) fn pread_point(fd: Fd, buf: &mut [u8], offset: i64) -> i64 {
    point4(nr::PREAD64, f(fd), Arg::raw(bm(buf)), z(buf.len()), offset)
}

/// `read(2)` as a cancellation point for the direct entry's Rust path (machine/points.S
/// `niji_read_rest`): the buffer and count go to the kernel untested, as on the direct entry
/// (the kernel's answers match glibc's). The raw result.
pub(crate) fn read_point_raw(fd: Fd, buf: *mut c_void, n: usize) -> i64 {
    point4(nr::READ, f(fd), buf.raw(), z(n), 0)
}

pub(crate) fn write_point_raw(fd: Fd, buf: *const c_void, n: usize) -> i64 {
    point4(nr::WRITE, f(fd), buf.raw(), z(n), 0)
}

pub(crate) fn pread_point_raw(fd: Fd, buf: *mut c_void, n: usize, offset: i64) -> i64 {
    point4(nr::PREAD64, f(fd), buf.raw(), z(n), offset)
}

pub(crate) fn pwrite_point_raw(fd: Fd, buf: *const c_void, n: usize, offset: i64) -> i64 {
    point4(nr::PWRITE64, f(fd), buf.raw(), z(n), offset)
}

/// `close(2)` as a cancellation point: the descriptor is closed regardless, outside
/// the window (§22.3, ⚑ KERN), then a due request is acted on with `errno` set from the result,
/// as `CP.close` followed by `point` did. The raw result (`ret::raw_zero`).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn close_point(fd: Fd) -> i64 {
    let r =
        // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `close(2)`.
        unsafe { niji_sys_close(f(fd)) };
    if crate::thread::with_current_desc(|d| niji_rt::thread::cancel_due(d.cancel.load(Ordering::Acquire))).unwrap_or(false) {
        crate::cancel::act(r);
    }
    r
}

/// `clock_nanosleep(2)` with raw caller pointers (supports `req == rem` aliasing and kernel `EFAULT`).
pub(crate) fn clock_nanosleep_raw<const CP: bool>(clock: i32, flags: u32, req: *const Timespec, rem: *mut Timespec) -> KResult<()> {
    unit(call::<CP>(nr::CLOCK_NANOSLEEP, [i64::from(clock), u(flags), req.cast::<c_void>().raw(), rem.cast::<c_void>().raw(), 0, 0]))
}

/// `pselect6(2)` with raw caller fd_set pointers (supports aliasing `r`/`w`/`e` and kernel `EFAULT`).
pub(crate) fn pselect6_raw<const CP: bool>(
    nfds: u32,
    r: *mut FdSet,
    w: *mut FdSet,
    e: *mut FdSet,
    timeout: *mut Timespec,
    mask: Option<&SigSet>,
) -> KResult<usize> {
    if nfds > 1024 {
        return Err(Errno::EINVAL);
    }
    let sig = mask.map(|mk| [ptr::from_ref(mk).expose_provenance(), 8usize]);
    let sigp: *const c_void = sig.as_ref().map_or(ptr::null(), |s| s.as_ptr().cast());
    size(call::<CP>(
        nr::PSELECT6,
        [u(nfds), r.cast::<c_void>().raw(), w.cast::<c_void>().raw(), e.cast::<c_void>().raw(), timeout.cast::<c_void>().raw(), sigp.raw()],
    ))
}

/// `mq_timedsend(2)` with raw caller timeout pointer.
pub(crate) fn mq_timedsend_raw<const CP: bool>(fd: Fd, msg: &[u8], prio: u32, timeout: *const Timespec) -> KResult<()> {
    unit(call::<CP>(nr::MQ_TIMEDSEND, [f(fd), b(msg).raw(), z(msg.len()), u(prio), timeout.cast::<c_void>().raw(), 0]))
}

/// `mq_timedreceive(2)` with raw caller priority and timeout pointers.
pub(crate) fn mq_timedreceive_raw<const CP: bool>(fd: Fd, buf: &mut [u8], prio: *mut u32, timeout: *const Timespec) -> KResult<usize> {
    size(call::<CP>(nr::MQ_TIMEDRECEIVE, [f(fd), bm(buf).raw(), z(buf.len()), prio.cast::<c_void>().raw(), timeout.cast::<c_void>().raw(), 0]))
}

/// A blocking system call by number, a cancellation point in the `CP` kernel.
macro_rules! sc {
    ($nr:expr; $($arg:expr),* $(,)?) => {{
        let mut args = [0i64; 6];
        for (slot, v) in args.iter_mut().zip([$(Arg::raw($arg)),*]) {
            *slot = v;
        }
        call::<CP>($nr, args)
    }};
}

// ---------------------------------------------------------------------------- conversions

fn r(raw: i64) -> KResult<u64> {
    Errno::decode(raw)
}
fn unit(raw: i64) -> KResult<()> {
    r(raw).map(|_| ())
}
fn int(raw: i64) -> KResult<i32> {
    r(raw).map(|v| v as i32)
}
fn size(raw: i64) -> KResult<usize> {
    r(raw).map(|v| v as usize)
}
fn fdr(raw: i64) -> KResult<Fd> {
    r(raw).map(|v| Fd::new(v as i32))
}
fn f(fd: Fd) -> i64 {
    i64::from(fd.raw())
}
fn u(v: u32) -> i64 {
    i64::from(v)
}
fn z(v: usize) -> i64 {
    v as i64
}
fn c<T>(v: &T) -> *const c_void {
    ptr::from_ref(v).cast()
}
fn m<T>(v: &mut T) -> *mut c_void {
    ptr::from_mut(v).cast()
}
/// `accept` or `accept4` through `call(address, length cell)`: the peer address into `peer`
/// (its capacity offered, its length set from the kernel's), or NULL for both without one.
fn accept_peer(peer: Option<&mut SockAddrBuf>, call: impl FnOnce(*mut c_void, *mut c_void) -> i64) -> KResult<Fd> {
    match peer {
        None => fdr(call(ptr::null_mut(), ptr::null_mut())),
        Some(p) => {
            let mut len = p.capacity();
            let out = fdr(call(ptr::with_exposed_provenance_mut(p.storage_addr()), m(&mut len)))?;
            p.__set_len(len);
            Ok(out)
        }
    }
}
fn oc<T>(v: Option<&T>) -> *const c_void {
    v.map_or(ptr::null(), c)
}
fn om<T>(v: Option<&mut T>) -> *mut c_void {
    v.map_or(ptr::null_mut(), m)
}
fn s(k: KStr<'_>) -> *const c_void {
    k.as_ptr().cast()
}
fn os(k: Option<KStr<'_>>) -> *const c_void {
    k.map_or(ptr::null(), s)
}
fn b(v: &[u8]) -> *const c_void {
    v.as_ptr().cast()
}
fn bm(v: &mut [u8]) -> *mut c_void {
    v.as_mut_ptr().cast()
}
/// An exposed address as an integer argument (for calls whose C prototype is `long` but whose
/// kernel meaning is a pointer: `ioctl`, `fcntl`, `prctl`, `ptrace`, `arch_prctl`, `semctl`).
fn xm<T>(v: &mut T) -> i64 {
    ptr::from_mut(v).expose_provenance() as i64
}
fn xc<T>(v: &T) -> i64 {
    ptr::from_ref(v).expose_provenance() as i64
}
fn addr_ptr(a: usize) -> *const c_void {
    ptr::with_exposed_provenance(a)
}
fn page_round(len: usize) -> KResult<usize> {
    len.checked_add(PAGE_SIZE - 1).map(|v| v & !(PAGE_SIZE - 1)).ok_or(Errno::ENOMEM)
}

const PROT_VALID: u32 = PROT_READ | PROT_WRITE | PROT_EXEC | 0x8; // 0x8: PROT_SEM
const SIGSET_SIZE: i64 = 8;
const SHM_EXEC: u32 = 0o100000;


niji_kernel::phase! { startup(aux);
    /// `AT_SYSINFO_EHDR`: `usize::MAX` until known, 0 if the kernel provided no vDSO.
    static SYSINFO_EHDR: AtomicUsize = AtomicUsize::new(usize::MAX);
}
niji_kernel::phase! { startup(aux), zeroed;
    static VDSO_STATE: AtomicU8 = AtomicU8::new(0); // 0 unresolved, 1 resolved
}
niji_kernel::phase! { startup(aux), zeroed;
    static VDSO_FNS: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];
}

mod fs;
mod misc;
mod net;
mod ops;
mod proc;
mod vdso;

pub(crate) use vdso::auxv_from_proc;
#[cfg(feature = "runtime")]
pub(crate) use vdso::{set_sysinfo_ehdr, thread_pointer_or_zero};

// ---------------------------------------------------------------------------- Machine

/// Cached `MXCSR_MASK` (0 = not yet read).
static MXCSR_MASK: AtomicU32 = AtomicU32::new(0);

fn mxcsr_mask() -> u32 {
    let cached = MXCSR_MASK.load(Ordering::Relaxed);
    if cached != 0 {
        return cached;
    }
    // FXSAVE reports 0 when the CPU predates MXCSR_MASK; the architectural default then applies.
    let mask = match ffi::niji_machine_mxcsr_mask() {
        0 => MXCSR_DEFINED,
        v => v,
    };
    MXCSR_MASK.store(mask, Ordering::Relaxed);
    mask
}

impl Machine for CSys {
    fn thread_pointer(&self) -> usize {
        crate::tb::tp()
    }
    fn cpuid(&self, leaf: u32, subleaf: u32) -> [u32; 4] {
        let mut out = [0u32; 4];
        ffi::niji_machine_cpuid(leaf, subleaf, &mut out);
        out
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn xcr0(&self) -> Option<u64> {
        let [_, _, ecx, _] = self.cpuid(1, 0);
        (ecx & (1 << 27) != 0).then(||
            // UNSAFE(extern) SAFETY: caller verified CPUID.1:ECX.OSXSAVE before executing `xgetbv(0)`.
            unsafe { ffi::niji_machine_xgetbv0() })
    }
    fn mxcsr(&self) -> u32 {
        ffi::niji_machine_mxcsr_get()
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn set_mxcsr(&self, value: u32) {
        // UNSAFE(extern) SAFETY: caller masked reserved MXCSR bits against `niji_machine_mxcsr_mask()`.
        unsafe { ffi::niji_machine_mxcsr_set(value & mxcsr_mask()) };
    }
    fn x87_control(&self) -> u16 {
        ffi::niji_machine_x87_cw_get() as u16
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn set_x87_control(&self, value: u16) {
        // UNSAFE(extern) SAFETY: caller sets a valid x87 control word per the fenv contract.
        unsafe { ffi::niji_machine_x87_cw_set(u32::from(value)) };
    }
    fn x87_status(&self) -> u16 {
        ffi::niji_machine_x87_sw_get() as u16
    }
    fn x87_clear_exceptions(&self) {
        ffi::niji_machine_x87_clex();
    }
    fn x87_store_env(&self) -> X87Env {
        let mut env = X87Env::default();
        ffi::niji_machine_x87_env_store(&mut env);
        env
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn x87_load_env(&self, env: &X87Env) {
        // UNSAFE(extern) SAFETY: caller passes a valid saved `X87Env` reference to `fldenv`.
        unsafe { ffi::niji_machine_x87_env_load(env) };
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn pkru(&self) -> Option<u32> {
        let [_, _, ecx, _] = self.cpuid(7, 0);
        (ecx & (1 << 4) != 0).then(||
            // UNSAFE(extern) SAFETY: caller verified CPUID.7:ECX.OSPKE before executing `rdpkru`.
            unsafe { ffi::niji_machine_rdpkru() })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn set_pkru(&self, value: u32) -> bool {
        let [_, _, ecx, _] = self.cpuid(7, 0);
        if ecx & (1 << 4) == 0 {
            return false;
        }
        // UNSAFE(extern) SAFETY: caller verified CPUID.7:ECX.OSPKE and preserves accessible memory protection keys.
        unsafe { ffi::niji_machine_wrpkru(value & !3) };
        true
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn barrier(&self, bytes: &[u8]) {
        // UNSAFE(extern) SAFETY: `niji_machine_barrier` is an opaque compiler barrier that never dereferences `p`.
        unsafe { ffi::niji_machine_barrier(bytes.as_ptr()) };
    }
}

/// `FUTEX_WAIT_BITSET` on `word` while it holds `expected`, until `at` on `CLOCK_MONOTONIC`, inside
/// the cancellation window (D-22.11): a request due before or during the sleep is acted on by the
/// export (`crate::cancel::point`). LOCAL(the `CP` kernel's `futex` is the plain call for every op,
/// PI locks included; this is the one timed wait that must be a cancellation point, D-11.13).
pub(crate) fn futex_wait_until_cp(word: &AtomicU32, expected: u32, at: &Timespec) -> KResult<()> {
    if niji_rt::futex::past(at) {
        return Err(Errno::ETIMEDOUT);
    }
    let op = i64::from(FUTEX_WAIT_BITSET | FUTEX_PRIVATE_FLAG);
    let (w, t) = (word.as_ptr().addr() as i64, ptr::from_ref(at).addr() as i64);
    unit(call::<true>(nr::FUTEX, [w, op, i64::from(expected), t, 0, i64::from(FUTEX_BITSET_MATCH_ANY)]))
}

/// The restorer's address, for handler installation in `raw`.
pub(crate) fn restorer_addr() -> usize {
    ffi::niji_machine_restorer as unsafe extern "C" fn() as usize
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, clippy::byte_char_slices)]
mod tests {
    use super::*;

    #[test]
    fn no_vdso_resolves_nothing() {
        assert_eq!(vdso::resolve_vdso(0), [0; 5]);
    }
}
