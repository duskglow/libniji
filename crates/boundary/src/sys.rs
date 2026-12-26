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

/// `write(2)`, as [`read_point_raw`].
pub(crate) fn write_point_raw(fd: Fd, buf: *const c_void, n: usize) -> i64 {
    point4(nr::WRITE, f(fd), buf.raw(), z(n), 0)
}

/// `pread64(2)`, as [`read_point_raw`].
pub(crate) fn pread_point_raw(fd: Fd, buf: *mut c_void, n: usize, offset: i64) -> i64 {
    point4(nr::PREAD64, f(fd), buf.raw(), z(n), offset)
}

/// `pwrite64(2)`, as [`read_point_raw`].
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

// ---------------------------------------------------------------------------- the vDSO

const V_CLOCK_GETTIME: usize = 0;
const V_CLOCK_GETRES: usize = 1;
const V_GETTIMEOFDAY: usize = 2;
const V_TIME: usize = 3;
const V_GETCPU: usize = 4;
/// In [`crate::startup_names`]: the first heap slow path resolves them.
const VDSO_NAMES: [&[u8]; 5] = {
    use crate::startup_names as n;
    [n::VDSO_CLOCK_GETTIME, n::VDSO_CLOCK_GETRES, n::VDSO_GETTIMEOFDAY, n::VDSO_TIME, n::VDSO_GETCPU]
};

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

/// The thread pointer (`ARCH_GET_FS`), or 0 when the query fails: the kernel then writes nothing
/// and the word keeps its 0. `runtime::start` reads 0 as "no thread pointer yet" (a static
/// program) either way, so it tests one word instead of the call's result and then the word.
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn thread_pointer_or_zero() -> u64 {
    let mut v = 0u64;
    let _ =
        // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `arch_prctl(2)`.
        unsafe { niji_sys_arch_prctl(u(niji_kernel::ops::ArchGet::Fs.code()), xm(&mut v)) };
    v
}

/// Record the vDSO base from the process's auxiliary vector (the process entry,
/// `runtime::start`). A process the entry did not start reads `/proc/self/auxv` on first use.
/// Only the kernel's own value may be passed here: it becomes a slice (`conv::kernel_image`).
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
pub(crate) fn set_sysinfo_ehdr(base: usize) {
    SYSINFO_EHDR.store(base, Ordering::Release);
}

fn sysinfo_ehdr() -> usize {
    let known = SYSINFO_EHDR.load(Ordering::Acquire);
    if known != usize::MAX {
        return known;
    }
    let base = auxv_from_proc(AT_SYSINFO_EHDR).unwrap_or(0) as usize;
    SYSINFO_EHDR.store(base, Ordering::Release);
    base
}

/// One auxiliary-vector value read from `/proc/self/auxv` (hosted processes, and processes
/// started before the entry code records the vector).
pub(crate) fn auxv_from_proc(key: u64) -> Option<u64> {
    // The vector never changes during the process's life: it is read once. Concurrent first
    // readers store the same words, so the race is benign; the length is published last.
    static WORDS: [AtomicU64; 512] = [const { AtomicU64::new(0) }; 512];
    static LEN: AtomicUsize = AtomicUsize::new(0);
    if LEN.load(Ordering::Acquire) == 0 {
        let mut words = [0u64; 512];
        let n = auxv_read_proc(&mut words)?;
        for (a, w) in WORDS.iter().zip(&words).take(n) {
            a.store(*w, Ordering::Relaxed);
        }
        LEN.store(n, Ordering::Release);
    }
    // The (key, value) pairs in place, up to AT_NULL.
    let n = LEN.load(Ordering::Acquire);
    WORDS
        .get(..n)?
        .as_chunks::<2>().0.iter()
        .filter_map(|p| Some((p.first()?.load(Ordering::Relaxed), p.get(1)?.load(Ordering::Relaxed))))
        .take_while(|&(k, _)| k != 0)
        .find(|&(k, _)| k == key)
        .map(|(_, v)| v)
}

/// `/proc/self/auxv` as words into `words`; how many.
fn auxv_read_proc(words: &mut [u64; 512]) -> Option<usize> {
    let sys = CSys;
    let path = niji_kernel::kpath!("/proc/self/auxv");
    let fd = sys.openat(Fd::CWD, path, O_RDONLY | O_CLOEXEC, 0).ok()?;
    let mut bytes = [0u8; 4096];
    let mut len = 0usize;
    while let Some(rest) = bytes.get_mut(len..) {
        match sys.read(fd, rest) {
            Ok(0) | Err(_) => break,
            Ok(n) => len = len.saturating_add(n),
        }
    }
    let _ = sys.close(fd);
    let n = auxv::words_from_bytes(bytes.get(..len)?, words);
    (n != 0).then_some(n)
}

/// Resolve the vDSO functions from the image at `base` (0 = no vDSO: nothing resolves).
fn resolve_vdso(base: usize) -> [usize; 5] {
    let mut out = [0usize; 5];
    if base == 0 {
        return out;
    }
    let header = conv::kernel_image(base, vdso::HEADER_LEN);
    let Some(len) = vdso::image_len(header) else { return out };
    let Some(image) = vdso::Vdso::parse(conv::kernel_image(base, len)) else { return out };
    // One walk over the symbols for all five.
    for (slot, off) in out.iter_mut().zip(image.lookup_many(&VDSO_NAMES, crate::startup_names::VDSO_VERSION)) {
        *slot = off.map_or(0, |off| base.wrapping_add(off));
    }
    out
}

/// A vDSO function's address, or `None` when the kernel has none. A resolved slot is read inline
/// (one load per call on the clock paths); the first call and an absent function go through
/// [`vdso_resolve`].
#[inline(always)]
fn vdso_fn(which: usize) -> Option<usize> {
    match vdso_ready(which) {
        0 => vdso_resolve(which),
        a => Some(a),
    }
}

/// A vDSO function's address once its slot is resolved, else 0: one relaxed load and no call, for
/// the per-call paths that leave for a cold function when it is 0.
#[inline(always)]
fn vdso_ready(which: usize) -> usize {
    VDSO_FNS.get(which).map_or(0, |a| a.load(Ordering::Relaxed))
}

// Fixed boundary for its start-up/fork hot-text key (off the hot paths: the call is free).
#[inline(never)]
#[cold]
// UNSAFE(extern): publishes the resolved vDSO `time` pointer to the assembly direct entry.
#[allow(unsafe_code)]
fn vdso_resolve(which: usize) -> Option<usize> {
    if VDSO_STATE.load(Ordering::Acquire) == 0 {
        let fns = resolve_vdso(sysinfo_ehdr());
        for (slot, v) in VDSO_FNS.iter().zip(fns) {
            slot.store(v, Ordering::Relaxed);
        }
        let time_fn = fns.get(V_TIME).copied().unwrap_or(0);
        // UNSAFE(extern) SAFETY: `time_fn` is 0 or the kernel vDSO `time(time_t *)` address.
        unsafe { ffi::niji_machine_set_vdso_time(time_fn) };
        VDSO_STATE.store(1, Ordering::Release);
    }
    VDSO_FNS.get(which).map(|a| a.load(Ordering::Relaxed)).filter(|&a| a != 0)
}

impl<const CP: bool> CSysImpl<CP> {
    /// True if the kernel provides a vDSO `clock_gettime` (spec Appendix A.2 vDSO).
    pub fn vdso_clock_gettime_available(&self) -> bool {
        vdso_fn(V_CLOCK_GETTIME).is_some()
    }

    /// `clock_gettime` through the system call, bypassing the vDSO (for tests of the call).
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn clock_gettime_syscall(&self, clock: i32) -> KResult<Timespec> {
        let mut ts = Timespec::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `clock_gettime(2)`.
            unsafe { niji_sys_clock_gettime(i64::from(clock), m(&mut ts)) }).map(|()| ts)
    }

    /// `time(t)` through the vDSO when its slot is already resolved: one load, a test and a tail
    /// jump, no frame. `Err(t)` gives `t` back when the slot is not resolved yet (or the kernel has no
    /// vDSO `time`), for [`Self::vdso_time`] and the fallback, kept out of line by the caller.
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn vdso_time_ready<'a>(&self, t: Option<&'a mut i64>) -> Result<i64, Option<&'a mut i64>> {
        match vdso_ready(V_TIME) {
            0 => Err(t),
            func => Ok(
                // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
                unsafe { ffi::niji_machine_vtail1(om(t), func) }),
        }
    }

    /// `time(t)` straight through the vDSO, which stores into `t` itself and cannot fail; `None`
    /// when the kernel has no vDSO `time`. Resolves the slot on the first call.
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn vdso_time(&self, t: Option<&mut i64>) -> Option<i64> {
        vdso_fn(V_TIME).map(|func|
            // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
            unsafe { ffi::niji_machine_vtail1(om(t), func) })
    }

    /// `gettimeofday(tv, NULL)` through the vDSO when its slot is already resolved; `Err(tv)` gives
    /// `tv` back otherwise (as [`Self::vdso_time_ready`]). The zone is never asked of it (D-23.1).
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(crate) fn vdso_gettimeofday_ready(&self, tv: *mut Timeval) -> Result<KResult<()>, *mut Timeval> {
        match vdso_ready(V_GETTIMEOFDAY) {
            0 => Err(tv),
            func => Ok(unit(
                // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
                unsafe { ffi::niji_machine_vtail2(tv.cast(), ptr::null_mut(), func) })),
        }
    }

    /// `gettimeofday(tv, NULL)` straight through the vDSO, which stores into `tv` itself; `None`
    /// when the kernel has no vDSO `gettimeofday`. Resolves the slot on the first call. The zone
    /// is never asked of it (D-23.1).
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(crate) fn vdso_gettimeofday(&self, tv: *mut Timeval) -> Option<KResult<()>> {
        vdso_fn(V_GETTIMEOFDAY).map(|func| unit(
            // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
            unsafe { ffi::niji_machine_vtail2(tv.cast(), ptr::null_mut(), func) }))
    }

    /// `gettimeofday` through the system call.
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn gettimeofday_syscall(&self) -> KResult<(Timeval, Timezone)> {
        let (mut tv, mut tz) = (Timeval::default(), Timezone::default());
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `gettimeofday(2)`.
            unsafe { niji_sys_gettimeofday(m(&mut tv), m(&mut tz)) }).map(|()| (tv, tz))
    }

    /// `time` through the system call.
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn time_syscall(&self) -> KResult<i64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `time(2)`.
            unsafe { niji_sys_time(ptr::null_mut()) }).map(|v| v as i64)
    }

    /// `getcpu` through the system call.
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn getcpu_syscall(&self) -> KResult<(u32, u32)> {
        let (mut cpu, mut node) = (0u32, 0u32);
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getcpu(2)`.
            unsafe { niji_sys_getcpu(m(&mut cpu), m(&mut node), ptr::null_mut()) }).map(|()| (cpu, node))
    }

    /// `clock_getres` through the system call.
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn clock_getres_syscall(&self, clock: i32) -> KResult<Timespec> {
        let mut ts = Timespec::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `clock_getres(2)`.
            unsafe { niji_sys_clock_getres(i64::from(clock), m(&mut ts)) }).map(|()| ts)
    }

    /// `fstatat` with the kernel writing the result straight into `dst` (the caller's object):
    /// no zeroed temporary and no two 144-byte copies (which would take ~290 of ~310 user
    /// instructions per call). `dst` is written only on success (the kernel copies the
    /// result out as its last step).
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn fstatat_into(&self, dir: Fd, path: KStr<'_>, flags: u32, dst: &mut Stat) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `newfstatat(2)`.
            unsafe { niji_sys_newfstatat(f(dir), s(path), m(dst), u(flags)) })
    }

    /// `fstat` into the caller's object (see [`fstatat_into`](Self::fstatat_into)).
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn fstat_into(&self, fd: Fd, dst: &mut Stat) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fstat(2)`.
            unsafe { niji_sys_fstat(f(fd), m(dst)) })
    }

    /// `statx` into the caller's object (see [`fstatat_into`](Self::fstatat_into); 256 bytes).
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn statx_into(&self, dir: Fd, path: KStr<'_>, flags: u32, mask: u32, dst: &mut Statx) -> KResult<()> {
        match unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `statx(2)`.
            unsafe { niji_sys_statx(f(dir), s(path), u(flags), u(mask), m(dst)) }) {
            Err(Errno::ENOSYS) => self.statx_from_fstatat(dir, path, flags, dst),
            other => other,
        }
    }

    /// `statx` emulated with `newfstatat` for a kernel (or seccomp policy) that answers the call
    /// with `ENOSYS`: only reached after that answer, so the normal path pays nothing. As the
    /// reference does, `mask` is ignored, only the flags `fstatat` can honour (`AT_SYMLINK_NOFOLLOW`,
    /// `AT_NO_AUTOMOUNT`, `AT_EMPTY_PATH`) are accepted (any other bit is `EINVAL`), and the result
    /// carries exactly the `stat` fields (`stx_mask` = `STATX_BASIC_STATS` minus `STATX_BTIME`
    /// minus `STATX_MNT_ID`, i.e. 0x7ff); the rest stays zero.
    #[cold]
    fn statx_from_fstatat(&self, dir: Fd, path: KStr<'_>, flags: u32, dst: &mut Statx) -> KResult<()> {
        const KEPT: u32 = 0x100 | 0x800 | 0x1000;
        if flags & !KEPT != 0 {
            return Err(Errno::EINVAL);
        }
        let mut st = Stat::default();
        self.fstatat_into(dir, path, flags, &mut st)?;
        *dst = statx_of_stat(&st);
        Ok(())
    }
}

/// The `statx` shape of a `stat` result (the `ENOSYS` emulation); `stx_mask` names exactly the
/// fields filled.
fn statx_of_stat(st: &Stat) -> Statx {
    const STATX_BASIC_NO_BTIME_MNT: u32 = 0x7ff;
    // The kernel's `new_decode_dev`: major in bits 8..20 and 32.., minor in bits 0..8 and 12..
    fn major(d: u64) -> u32 {
        u32::try_from(((d >> 8) & 0xfff) | ((d >> 32) & !0xfff)).unwrap_or(0)
    }
    fn minor(d: u64) -> u32 {
        u32::try_from((d & 0xff) | ((d >> 12) & !0xff)).unwrap_or(0)
    }
    fn ts(t: Timespec) -> StatxTimestamp {
        let mut x = StatxTimestamp::default();
        x.sec = t.sec;
        x.nsec = u32::try_from(t.nsec).unwrap_or(0);
        x
    }
    let mut x = Statx::default();
    x.mask = STATX_BASIC_NO_BTIME_MNT;
    x.blksize = u32::try_from(st.blksize).unwrap_or(0);
    x.nlink = u32::try_from(st.nlink).unwrap_or(u32::MAX);
    x.uid = st.uid;
    x.gid = st.gid;
    x.mode = u16::try_from(st.mode & 0xffff).unwrap_or(0);
    x.ino = st.ino;
    x.size = u64::try_from(st.size).unwrap_or(0);
    x.blocks = u64::try_from(st.blocks).unwrap_or(0);
    x.atime = ts(st.atime);
    x.ctime = ts(st.ctime);
    x.mtime = ts(st.mtime);
    x.rdev_major = major(st.rdev);
    x.rdev_minor = minor(st.rdev);
    x.dev_major = major(st.dev);
    x.dev_minor = minor(st.dev);
    x
}

// ---------------------------------------------------------------------------- Sys


impl<const CP: bool> Sys for CSysImpl<CP> {
    // ------------------------------------------------------------ process lifecycle
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn execve(&self, path: KStr<'_>, argv: &KPtrArray<'_>, envp: &KPtrArray<'_>) -> KResult<Infallible> {
        Err(r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `execve(2)`.
            unsafe { niji_sys_execve(s(path), addr_ptr(argv.addr()), addr_ptr(envp.addr())) }).err().unwrap_or(Errno::EINVAL))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn execveat(&self, dir: Fd, path: KStr<'_>, argv: &KPtrArray<'_>, envp: &KPtrArray<'_>, flags: u32) -> KResult<Infallible> {
        Err(r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `execveat(2)`.
            unsafe { niji_sys_execveat(f(dir), s(path), addr_ptr(argv.addr()), addr_ptr(envp.addr()), u(flags)) }).err().unwrap_or(Errno::EINVAL))
    }
    fn wait4(&self, pid: i32, options: u32, usage: Option<&mut Rusage>) -> KResult<(i32, i32)> {
        let mut status = 0i32;
        int(sc!(nr::WAIT4; i64::from(pid), m(&mut status), u(options), om(usage))).map(|p| (p, status))
    }
    fn waitid(&self, idtype: u32, id: i32, info: &mut SigInfo, options: u32, usage: Option<&mut Rusage>) -> KResult<()> {
        unit(sc!(nr::WAITID; u(idtype), i64::from(id), m(info), u(options), om(usage)))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn pidfd_open(&self, pid: i32, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pidfd_open(2)`.
            unsafe { niji_sys_pidfd_open(i64::from(pid), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn pidfd_getfd(&self, pidfd: Fd, target: i32, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pidfd_getfd(2)`.
            unsafe { niji_sys_pidfd_getfd(f(pidfd), i64::from(target), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn pidfd_send_signal(&self, pidfd: Fd, sig: i32, info: Option<&SigInfo>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pidfd_send_signal(2)`.
            unsafe { niji_sys_pidfd_send_signal(f(pidfd), i64::from(sig), oc(info), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn set_tid_address(&self, word: &'static AtomicU32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `set_tid_address(2)`.
            unsafe { niji_sys_set_tid_address(word.as_ptr().cast()) })
    }

    // ------------------------------------------------------------ credentials
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn getresuid(&self) -> KResult<(u32, u32, u32)> {
        let (mut a, mut b2, mut c2) = (0u32, 0u32, 0u32);
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getresuid(2)`.
            unsafe { niji_sys_getresuid(m(&mut a), m(&mut b2), m(&mut c2)) }).map(|()| (a, b2, c2))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn getresgid(&self) -> KResult<(u32, u32, u32)> {
        let (mut a, mut b2, mut c2) = (0u32, 0u32, 0u32);
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getresgid(2)`.
            unsafe { niji_sys_getresgid(m(&mut a), m(&mut b2), m(&mut c2)) }).map(|()| (a, b2, c2))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setuid(&self, uid: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setuid(2)`.
            unsafe { niji_sys_setuid(u(uid)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setgid(&self, gid: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setgid(2)`.
            unsafe { niji_sys_setgid(u(gid)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setreuid(&self, ruid: u32, euid: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setreuid(2)`.
            unsafe { niji_sys_setreuid(u(ruid), u(euid)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setregid(&self, rgid: u32, egid: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setregid(2)`.
            unsafe { niji_sys_setregid(u(rgid), u(egid)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setresuid(&self, r0: u32, e: u32, s0: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setresuid(2)`.
            unsafe { niji_sys_setresuid(u(r0), u(e), u(s0)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setresgid(&self, r0: u32, e: u32, s0: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setresgid(2)`.
            unsafe { niji_sys_setresgid(u(r0), u(e), u(s0)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn getgroups(&self, list: &mut [u32]) -> KResult<usize> {
        let n = i32::try_from(list.len()).unwrap_or(i32::MAX);
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getgroups(2)`.
            unsafe { niji_sys_getgroups(i64::from(n), list.as_mut_ptr().cast()) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setgroups(&self, list: &[u32]) -> KResult<()> {
        let n = i32::try_from(list.len()).map_err(|_| Errno::EINVAL)?;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setgroups(2)`.
            unsafe { niji_sys_setgroups(i64::from(n), list.as_ptr().cast()) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn capget(&self, hdr: &mut CapHeader, data: Option<&mut [CapData; 2]>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `capget(2)`.
            unsafe { niji_sys_capget(m(hdr), om(data)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn capset(&self, hdr: &mut CapHeader, data: &[CapData; 2]) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `capset(2)`.
            unsafe { niji_sys_capset(m(hdr), c(data)) })
    }

    // ------------------------------------------------------------ sessions
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setsid(&self) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setsid(2)`.
            unsafe { niji_sys_setsid() })
    }
    fn getsid(&self, pid: i32) -> KResult<i32> {
        int(niji_sys_getsid(i64::from(pid)))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setpgid(&self, pid: i32, pgid: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setpgid(2)`.
            unsafe { niji_sys_setpgid(i64::from(pid), i64::from(pgid)) })
    }
    fn getpgid(&self, pid: i32) -> KResult<i32> {
        int(niji_sys_getpgid(i64::from(pid)))
    }

    // ------------------------------------------------------------ signals
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sigaction_get(&self, sig: i32) -> KResult<KSigAction> {
        let mut old = KSigAction::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `rt_sigaction(2)`.
            unsafe { niji_sys_rt_sigaction(i64::from(sig), ptr::null(), m(&mut old), SIGSET_SIZE) }).map(|()| old)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sigaction_set(&self, sig: i32, disposition: Disposition, flags: u64, mask: SigSet) -> KResult<KSigAction> {
        let handler = match disposition {
            Disposition::Default => SIG_DFL,
            Disposition::Ignore => SIG_IGN,
        };
        let new = KSigAction { handler, flags: flags & !SA_RESTORER, restorer: 0, mask };
        let mut old = KSigAction::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `rt_sigaction(2)`.
            unsafe { niji_sys_rt_sigaction(i64::from(sig), c(&new), m(&mut old), SIGSET_SIZE) }).map(|()| old)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sigprocmask(&self, how: u32, set: Option<&SigSet>) -> KResult<SigSet> {
        let mut old = SigSet::empty();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `rt_sigprocmask(2)`.
            unsafe { niji_sys_rt_sigprocmask(u(how), oc(set), m(&mut old), SIGSET_SIZE) }).map(|()| old)
    }
    fn sigsuspend(&self, mask: &SigSet) -> KResult<()> {
        unit(sc!(nr::RT_SIGSUSPEND; c(mask), SIGSET_SIZE))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sigpending(&self) -> KResult<SigSet> {
        let mut set = SigSet::empty();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `rt_sigpending(2)`.
            unsafe { niji_sys_rt_sigpending(m(&mut set), SIGSET_SIZE) }).map(|()| set)
    }
    fn sigtimedwait(&self, set: &SigSet, info: Option<&mut SigInfo>, timeout: Option<&Timespec>) -> KResult<i32> {
        int(sc!(nr::RT_SIGTIMEDWAIT; c(set), om(info), oc(timeout), SIGSET_SIZE))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sigqueueinfo(&self, pid: i32, sig: i32, info: &SigInfo) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `rt_sigqueueinfo(2)`.
            unsafe { niji_sys_rt_sigqueueinfo(i64::from(pid), i64::from(sig), c(info)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn tgsigqueueinfo(&self, tgid: i32, tid: i32, sig: i32, info: &SigInfo) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `rt_tgsigqueueinfo(2)`.
            unsafe { niji_sys_rt_tgsigqueueinfo(i64::from(tgid), i64::from(tid), i64::from(sig), c(info)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn kill(&self, pid: i32, sig: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `kill(2)`.
            unsafe { niji_sys_kill(i64::from(pid), i64::from(sig)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn tgkill(&self, tgid: i32, tid: i32, sig: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `tgkill(2)`.
            unsafe { niji_sys_tgkill(i64::from(tgid), i64::from(tid), i64::from(sig)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sigaltstack_get(&self) -> KResult<StackT> {
        let mut old = StackT::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sigaltstack(2)`.
            unsafe { niji_sys_sigaltstack(ptr::null(), m(&mut old)) }).map(|()| old)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sigaltstack_disable(&self) -> KResult<StackT> {
        let mut new = StackT::default();
        new.flags = SS_DISABLE;
        let mut old = StackT::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sigaltstack(2)`.
            unsafe { niji_sys_sigaltstack(c(&new), m(&mut old)) }).map(|()| old)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn signalfd(&self, fd: Option<Fd>, mask: &SigSet, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `signalfd4(2)`.
            unsafe { niji_sys_signalfd4(fd.map_or(-1, f), c(mask), SIGSET_SIZE, u(flags)) })
    }
    fn pause(&self) -> KResult<()> {
        unit(sc!(nr::PAUSE; ))
    }

    // ------------------------------------------------------------ memory
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mmap(&self, hint: usize, len: usize, prot: u32, flags: u32, fd: Option<Fd>, offset: i64) -> KResult<Region> {
        if flags & MAP_FIXED != 0 || prot & !PROT_VALID != 0 {
            return Err(Errno::EINVAL);
        }
        let anon = fd.is_none() || flags & MAP_ANONYMOUS != 0;
        let flags = if anon { flags | MAP_ANONYMOUS } else { flags };
        let fdv = if anon { -1 } else { fd.map_or(-1, f) };
        let rounded = page_round(len)?;
        let addr = r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mmap(2)`.
            unsafe { niji_sys_mmap(z(hint), z(len), u(prot), u(flags), fdv, offset) })? as usize;
        let shared = flags & 0x3 != MAP_PRIVATE;
        let kind = if flags & (MAP_GROWSDOWN | MAP_HUGETLB) != 0 {
            RegionKind::Special
        } else if !anon {
            RegionKind::File
        } else if shared {
            RegionKind::AnonShared
        } else {
            RegionKind::AnonPrivate
        };
        Ok(Region::__from_kernel(addr, rounded, prot, kind))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn munmap(&self, region: Region) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `munmap(2)`.
            unsafe { niji_sys_munmap(z(region.addr()), z(region.len())) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mprotect(&self, region: &mut Region, prot: u32) -> KResult<()> {
        if prot & !PROT_VALID != 0 {
            return Err(Errno::EINVAL);
        }
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mprotect(2)`.
            unsafe { niji_sys_mprotect(z(region.addr()), z(region.len()), u(prot)) })?;
        let (a, l, k) = (region.addr(), region.len(), region.pkey());
        region.__kernel_update(a, l, prot, k);
        Ok(())
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mremap(&self, region: &mut Region, new_len: usize, may_move: bool) -> KResult<()> {
        let rounded = page_round(new_len)?;
        let flags = if may_move { MREMAP_MAYMOVE } else { 0 };
        let addr = r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mremap(2)`.
            unsafe { niji_sys_mremap(z(region.addr()), z(region.len()), z(new_len), u(flags), 0) })? as usize;
        let (p, k) = (region.prot(), region.pkey());
        region.__kernel_update(addr, rounded, p, k);
        Ok(())
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn madvise(&self, region: &mut Region, advice: Advice) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `madvise(2)`.
            unsafe { niji_sys_madvise(z(region.addr()), z(region.len()), u(advice.code())) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn msync(&self, region: &Region, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `msync(2)`.
            unsafe { niji_sys_msync(z(region.addr()), z(region.len()), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mincore(&self, region: &Region, vec: &mut [u8]) -> KResult<()> {
        if vec.len() < region.len().div_ceil(PAGE_SIZE) {
            return Err(Errno::EINVAL);
        }
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mincore(2)`.
            unsafe { niji_sys_mincore(z(region.addr()), z(region.len()), bm(vec)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mlock(&self, region: &Region) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mlock(2)`.
            unsafe { niji_sys_mlock(z(region.addr()), z(region.len())) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mlock2(&self, region: &Region, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mlock2(2)`.
            unsafe { niji_sys_mlock2(z(region.addr()), z(region.len()), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn munlock(&self, region: &Region) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `munlock(2)`.
            unsafe { niji_sys_munlock(z(region.addr()), z(region.len())) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mlockall(&self, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mlockall(2)`.
            unsafe { niji_sys_mlockall(u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn munlockall(&self) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `munlockall(2)`.
            unsafe { niji_sys_munlockall() })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn remap_file_pages(&self, region: &Region, pgoff: usize) -> KResult<()> {
        if region.kind() != RegionKind::File {
            return Err(Errno::EINVAL);
        }
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `remap_file_pages(2)`.
            unsafe { niji_sys_remap_file_pages(z(region.addr()), z(region.len()), 0, z(pgoff), 0) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn memfd_create(&self, name: KStr<'_>, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `memfd_create(2)`.
            unsafe { niji_sys_memfd_create(s(name), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn pkey_alloc(&self, flags: u32, access: u32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pkey_alloc(2)`.
            unsafe { niji_sys_pkey_alloc(u(flags), u(access)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn pkey_free(&self, key: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pkey_free(2)`.
            unsafe { niji_sys_pkey_free(i64::from(key)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn pkey_mprotect(&self, region: &mut Region, prot: u32, key: i32) -> KResult<()> {
        if prot & !PROT_VALID != 0 {
            return Err(Errno::EINVAL);
        }
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pkey_mprotect(2)`.
            unsafe { niji_sys_pkey_mprotect(z(region.addr()), z(region.len()), u(prot), i64::from(key)) })?;
        let (a, l) = (region.addr(), region.len());
        region.__kernel_update(a, l, prot, key.max(0));
        Ok(())
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn process_madvise(&self, pidfd: Fd, ranges: &[RemoteIoVec], advice: RemoteAdvice, flags: u32) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `process_madvise(2)`.
            unsafe { niji_sys_process_madvise(f(pidfd), ranges.as_ptr().cast(), z(ranges.len()), u(advice.code()), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn process_mrelease(&self, pidfd: Fd, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `process_mrelease(2)`.
            unsafe { niji_sys_process_mrelease(f(pidfd), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn process_vm_readv(&self, pid: i32, local: &mut [IoVecMut<'_>], remote: &[RemoteIoVec], flags: u32) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `process_vm_readv(2)`.
            unsafe { niji_sys_process_vm_readv(i64::from(pid), local.as_ptr().cast(), z(local.len()), remote.as_ptr().cast(), z(remote.len()), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn map_shadow_stack(&self, hint: usize, size_: usize, flags: u32) -> KResult<Region> {
        let rounded = page_round(size_)?;
        let addr = r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `map_shadow_stack(2)`.
            unsafe { niji_sys_map_shadow_stack(z(hint), z(size_), u(flags)) })? as usize;
        Ok(Region::__from_kernel(addr, rounded, PROT_READ, RegionKind::ShadowStack))
    }

    // ------------------------------------------------------------ futexes, threads
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn futex(&self, word: &AtomicU32, op: u32, val: u32, arg: FutexArg<'_>, word2: Option<&AtomicU32>, val3: u32) -> KResult<i64> {
        let a4: *const c_void = match arg {
            FutexArg::None => ptr::null(),
            FutexArg::Timeout(t) => c(t),
            FutexArg::Val2(v) => ptr::without_provenance(v as usize),
        };
        let w2 = word2.map_or(ptr::null_mut(), |w| w.as_ptr().cast());
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `futex(2)`.
            unsafe { niji_sys_futex(word.as_ptr().cast(), u(op), u(val), a4, w2, u(val3)) }).map(|v| v as i64)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn rseq(&self, area: &'static Rseq, flags: u32, sig: u32) -> KResult<()> {
        let p = ptr::from_ref(area).cast_mut().cast();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `rseq(2)`.
            unsafe { niji_sys_rseq(p, z(size_of::<Rseq>()), u(flags), u(sig)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn arch_prctl_get(&self, which: ArchGet) -> KResult<u64> {
        let mut v = 0u64;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `arch_prctl(2)`.
            unsafe { niji_sys_arch_prctl(u(which.code()), xm(&mut v)) }).map(|()| v)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn arch_prctl_get_cpuid(&self) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `arch_prctl(2)`.
            unsafe { niji_sys_arch_prctl(u(ARCH_GET_CPUID), 0) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn arch_prctl_set_cpuid(&self, enable: bool) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `arch_prctl(2)`.
            unsafe { niji_sys_arch_prctl(0x1012, i64::from(enable)) })
    }

    // ------------------------------------------------------------ descriptors
    fn openat(&self, dir: Fd, path: KStr<'_>, flags: u32, mode: u32) -> KResult<Fd> {
        fdr(sc!(nr::OPENAT; f(dir), s(path), u(flags), u(mode)))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn openat2(&self, dir: Fd, path: KStr<'_>, how: &OpenHow) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `openat2(2)`.
            unsafe { niji_sys_openat2(f(dir), s(path), c(how), z(size_of::<OpenHow>())) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn open_by_handle_at(&self, mount_fd: Fd, handle: &FileHandle, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `open_by_handle_at(2)`.
            unsafe { niji_sys_open_by_handle_at(f(mount_fd), c(handle), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn name_to_handle_at(&self, dir: Fd, path: KStr<'_>, handle: &mut FileHandle, flags: u32) -> KResult<i32> {
        let mut mount_id = 0i32;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `name_to_handle_at(2)`.
            unsafe { niji_sys_name_to_handle_at(f(dir), s(path), m(handle), m(&mut mount_id), u(flags)) }).map(|()| mount_id)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn close(&self, fd: Fd) -> KResult<()> {
        // A cancellation point whose descriptor is closed regardless (§22.3, ⚑ KERN): the call
        // is made outside the window, then a due request is acted on.
        let r =
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `close(2)`.
            unsafe { niji_sys_close(f(fd)) };
        if CP {
            crate::thread::with_current_desc(|d| {
                if niji_rt::thread::cancel_due(d.cancel.load(core::sync::atomic::Ordering::Acquire)) {
                    d.cancel.fetch_or(niji_rt::thread::CANCEL_HIT, core::sync::atomic::Ordering::AcqRel);
                }
            });
        }
        unit(r)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn close_range(&self, first: u32, last: u32, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `close_range(2)`.
            unsafe { niji_sys_close_range(u(first), u(last), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn dup(&self, fd: Fd) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `dup(2)`.
            unsafe { niji_sys_dup(f(fd)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn dup2(&self, old: Fd, new: Fd) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `dup2(2)`.
            unsafe { niji_sys_dup2(f(old), f(new)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn dup3(&self, old: Fd, new: Fd, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `dup3(2)`.
            unsafe { niji_sys_dup3(f(old), f(new), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fcntl_int(&self, fd: Fd, cmd: FcntlInt, arg: i64) -> KResult<i64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fcntl(2)`.
            unsafe { niji_sys_fcntl(f(fd), u(cmd.code()), arg) }).map(|v| v as i64)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fcntl_lock(&self, fd: Fd, cmd: FcntlLock, lock: &mut Flock) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fcntl(2)`.
            unsafe { niji_sys_fcntl(f(fd), u(cmd.code()), xm(lock)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fcntl_owner_ex(&self, fd: Fd, set: bool, owner: &mut FOwnerEx) -> KResult<()> {
        let cmd = if set { F_SETOWN_EX } else { F_GETOWN_EX };
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fcntl(2)`.
            unsafe { niji_sys_fcntl(f(fd), u(cmd), xm(owner)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fcntl_hint(&self, fd: Fd, cmd: FcntlHint, hint: &mut u64) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fcntl(2)`.
            unsafe { niji_sys_fcntl(f(fd), u(cmd.code()), xm(hint)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn ioctl_none(&self, fd: Fd, req: IoctlNone) -> KResult<i64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(req.code()), 0) }).map(|v| v as i64)
    }
    fn ioctl_int(&self, fd: Fd, req: IoctlIntArg, arg: i64) -> KResult<i64> {
        // `TCSBRK` waits for output to drain: a cancellation point in the `CP` kernel
        // (`tcdrain`, §19.1).
        r(sc!(nr::IOCTL; f(fd), u(req.code()), arg)).map(|v| v as i64)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn ioctl_get_int(&self, fd: Fd, req: IoctlIntOut) -> KResult<i32> {
        let mut v = 0i32;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(req.code()), xm(&mut v)) }).map(|()| v)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn ioctl_set_int(&self, fd: Fd, req: IoctlIntIn, value: i32) -> KResult<i64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(req.code()), xc(&value)) }).map(|v| v as i64)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn tcgets(&self, fd: Fd) -> KResult<KTermios> {
        let mut t = KTermios::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(TCGETS), xm(&mut t)) }).map(|()| t)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn tcsets(&self, fd: Fd, when: TcSet, t: &KTermios) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(when.code()), xc(t)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn tcgets2(&self, fd: Fd) -> KResult<KTermios2> {
        let mut t = KTermios2::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(TCGETS2), xm(&mut t)) }).map(|()| t)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn tcsets2(&self, fd: Fd, when: TcSet2, t: &KTermios2) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(when.code()), xc(t)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn tiocgwinsz(&self, fd: Fd) -> KResult<Winsize> {
        let mut w = Winsize::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(TIOCGWINSZ), xm(&mut w)) }).map(|()| w)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn tiocswinsz(&self, fd: Fd, ws: &Winsize) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), 0x5414, xc(ws)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fsverity_enable(&self, fd: Fd, hash_alg: u32, block_size: u32) -> KResult<()> {
        let arg =
            FsverityEnableArg { version: 1, hash_algorithm: hash_alg, block_size, ..FsverityEnableArg::default() };
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(FS_IOC_ENABLE_VERITY), xc(&arg)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn pipe2(&self, flags: u32) -> KResult<[Fd; 2]> {
        let mut p = [0i32; 2];
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pipe2(2)`.
            unsafe { niji_sys_pipe2(m(&mut p), u(flags)) }).map(|()| p.map(Fd::new))
    }

    // ------------------------------------------------------------ data transfer
    fn read(&self, fd: Fd, buf: &mut [u8]) -> KResult<usize> {
        size(sc!(nr::READ; f(fd), bm(buf), z(buf.len())))
    }
    fn write(&self, fd: Fd, buf: &[u8]) -> KResult<usize> {
        size(sc!(nr::WRITE; f(fd), b(buf), z(buf.len())))
    }
    fn pread(&self, fd: Fd, buf: &mut [u8], offset: i64) -> KResult<usize> {
        size(sc!(nr::PREAD64; f(fd), bm(buf), z(buf.len()), offset))
    }
    fn pwrite(&self, fd: Fd, buf: &[u8], offset: i64) -> KResult<usize> {
        size(sc!(nr::PWRITE64; f(fd), b(buf), z(buf.len()), offset))
    }
    fn readv(&self, fd: Fd, iov: &mut [IoVecMut<'_>]) -> KResult<usize> {
        size(sc!(nr::READV; f(fd), iov.as_ptr().cast(), z(iov.len())))
    }
    fn writev(&self, fd: Fd, iov: &[IoVec<'_>]) -> KResult<usize> {
        size(sc!(nr::WRITEV; f(fd), iov.as_ptr().cast(), z(iov.len())))
    }
    fn preadv(&self, fd: Fd, iov: &mut [IoVecMut<'_>], offset: i64) -> KResult<usize> {
        size(sc!(nr::PREADV; f(fd), iov.as_ptr().cast(), z(iov.len()), offset, 0))
    }
    fn pwritev(&self, fd: Fd, iov: &[IoVec<'_>], offset: i64) -> KResult<usize> {
        size(sc!(nr::PWRITEV; f(fd), iov.as_ptr().cast(), z(iov.len()), offset, 0))
    }
    fn preadv2(&self, fd: Fd, iov: &mut [IoVecMut<'_>], offset: i64, flags: u32) -> KResult<usize> {
        size(sc!(nr::PREADV2; f(fd), iov.as_ptr().cast(), z(iov.len()), offset, 0, u(flags)))
    }
    fn pwritev2(&self, fd: Fd, iov: &[IoVec<'_>], offset: i64, flags: u32) -> KResult<usize> {
        size(sc!(nr::PWRITEV2; f(fd), iov.as_ptr().cast(), z(iov.len()), offset, 0, u(flags)))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn lseek(&self, fd: Fd, offset: i64, whence: u32) -> KResult<u64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `lseek(2)`.
            unsafe { niji_sys_lseek(f(fd), offset, u(whence)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sendfile(&self, out: Fd, input: Fd, offset: Option<&mut i64>, count: usize) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sendfile(2)`.
            unsafe { niji_sys_sendfile(f(out), f(input), om(offset), z(count)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn copy_file_range(&self, input: Fd, in_off: Option<&mut i64>, out: Fd, out_off: Option<&mut i64>, len: usize, flags: u32) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `copy_file_range(2)`.
            unsafe { niji_sys_copy_file_range(f(input), om(in_off), f(out), om(out_off), z(len), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn splice(&self, input: Fd, in_off: Option<&mut i64>, out: Fd, out_off: Option<&mut i64>, len: usize, flags: u32) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `splice(2)`.
            unsafe { niji_sys_splice(f(input), om(in_off), f(out), om(out_off), z(len), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn tee(&self, input: Fd, out: Fd, len: usize, flags: u32) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `tee(2)`.
            unsafe { niji_sys_tee(f(input), f(out), z(len), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn vmsplice(&self, fd: Fd, iov: &mut [IoVecMut<'_>], flags: u32) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `vmsplice(2)`.
            unsafe { niji_sys_vmsplice(f(fd), iov.as_ptr().cast(), z(iov.len()), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn readahead(&self, fd: Fd, offset: i64, count: usize) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `readahead(2)`.
            unsafe { niji_sys_readahead(f(fd), offset, z(count)) })
    }

    // ------------------------------------------------------------ readiness, events
    fn pselect6(&self, nfds: u32, read: Option<&mut FdSet>, write: Option<&mut FdSet>, except: Option<&mut FdSet>, timeout: Option<&mut Timespec>, mask: Option<&SigSet>) -> KResult<usize> {
        if nfds > 1024 {
            return Err(Errno::EINVAL);
        }
        let sig = mask.map(|mk| [ptr::from_ref(mk).expose_provenance(), 8usize]);
        size(sc!(nr::PSELECT6; u(nfds), om(read), om(write), om(except), om(timeout), oc(sig.as_ref())))
    }
    fn ppoll(&self, fds: &mut [PollFd], timeout: Option<&mut Timespec>, mask: Option<&SigSet>) -> KResult<usize> {
        size(sc!(nr::PPOLL; fds.as_mut_ptr().cast(), z(fds.len()), om(timeout), oc(mask), SIGSET_SIZE))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn epoll_create1(&self, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `epoll_create1(2)`.
            unsafe { niji_sys_epoll_create1(u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn epoll_ctl(&self, ep: Fd, op: u32, fd: Fd, event: Option<&EpollEvent>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `epoll_ctl(2)`.
            unsafe { niji_sys_epoll_ctl(f(ep), u(op), f(fd), oc(event)) })
    }
    fn epoll_pwait(&self, ep: Fd, events: &mut [EpollEvent], timeout_ms: i32, mask: Option<&SigSet>) -> KResult<usize> {
        let n = i32::try_from(events.len()).unwrap_or(i32::MAX);
        size(sc!(nr::EPOLL_PWAIT; f(ep), events.as_mut_ptr().cast(), i64::from(n), i64::from(timeout_ms), oc(mask), SIGSET_SIZE))
    }
    fn epoll_pwait2(&self, ep: Fd, events: &mut [EpollEvent], timeout: Option<&Timespec>, mask: Option<&SigSet>) -> KResult<usize> {
        let n = i32::try_from(events.len()).unwrap_or(i32::MAX);
        size(sc!(nr::EPOLL_PWAIT2; f(ep), events.as_mut_ptr().cast(), i64::from(n), oc(timeout), oc(mask), SIGSET_SIZE))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn eventfd2(&self, initval: u32, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `eventfd2(2)`.
            unsafe { niji_sys_eventfd2(u(initval), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn inotify_init1(&self, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `inotify_init1(2)`.
            unsafe { niji_sys_inotify_init1(u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn inotify_add_watch(&self, fd: Fd, path: KStr<'_>, mask: u32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `inotify_add_watch(2)`.
            unsafe { niji_sys_inotify_add_watch(f(fd), s(path), u(mask)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn inotify_rm_watch(&self, fd: Fd, wd: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `inotify_rm_watch(2)`.
            unsafe { niji_sys_inotify_rm_watch(f(fd), i64::from(wd)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fanotify_init(&self, flags: u32, event_flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fanotify_init(2)`.
            unsafe { niji_sys_fanotify_init(u(flags), u(event_flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fanotify_mark(&self, fd: Fd, flags: u32, mask: u64, dir: Fd, path: Option<KStr<'_>>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fanotify_mark(2)`.
            unsafe { niji_sys_fanotify_mark(f(fd), u(flags), mask as i64, f(dir), os(path)) })
    }

    // ------------------------------------------------------------ durability, space
    fn fsync(&self, fd: Fd) -> KResult<()> {
        unit(sc!(nr::FSYNC; f(fd)))
    }
    fn fdatasync(&self, fd: Fd) -> KResult<()> {
        unit(sc!(nr::FDATASYNC; f(fd)))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn syncfs(&self, fd: Fd) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `syncfs(2)`.
            unsafe { niji_sys_syncfs(f(fd)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sync_file_range(&self, fd: Fd, offset: i64, len: i64, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sync_file_range(2)`.
            unsafe { niji_sys_sync_file_range(f(fd), offset, len, u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fadvise(&self, fd: Fd, offset: i64, len: i64, advice: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fadvise64(2)`.
            unsafe { niji_sys_fadvise64(f(fd), offset, len, u(advice)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fallocate(&self, fd: Fd, mode: u32, offset: i64, len: i64) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fallocate(2)`.
            unsafe { niji_sys_fallocate(f(fd), u(mode), offset, len) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn ftruncate(&self, fd: Fd, len: i64) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ftruncate(2)`.
            unsafe { niji_sys_ftruncate(f(fd), len) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn truncate(&self, path: KStr<'_>, len: i64) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `truncate(2)`.
            unsafe { niji_sys_truncate(s(path), len) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn flock(&self, fd: Fd, op: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `flock(2)`.
            unsafe { niji_sys_flock(f(fd), u(op)) })
    }

    // ------------------------------------------------------------ namespace and metadata
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fstatat(&self, dir: Fd, path: KStr<'_>, flags: u32) -> KResult<Stat> {
        let mut st = Stat::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `newfstatat(2)`.
            unsafe { niji_sys_newfstatat(f(dir), s(path), m(&mut st), u(flags)) }).map(|()| st)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fstatat_into(&self, dir: Fd, path: KStr<'_>, flags: u32, dst: &mut Stat) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `newfstatat(2)`.
            unsafe { niji_sys_newfstatat(f(dir), s(path), m(dst), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fstat(&self, fd: Fd) -> KResult<Stat> {
        let mut st = Stat::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fstat(2)`.
            unsafe { niji_sys_fstat(f(fd), m(&mut st)) }).map(|()| st)
    }
    fn statx(&self, dir: Fd, path: KStr<'_>, flags: u32, mask: u32) -> KResult<Statx> {
        let mut st = Statx::default();
        self.statx_into(dir, path, flags, mask, &mut st).map(|()| st)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn statfs(&self, path: KStr<'_>) -> KResult<Statfs> {
        let mut st = Statfs::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `statfs(2)`.
            unsafe { niji_sys_statfs(s(path), m(&mut st)) }).map(|()| st)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fstatfs(&self, fd: Fd) -> KResult<Statfs> {
        let mut st = Statfs::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fstatfs(2)`.
            unsafe { niji_sys_fstatfs(f(fd), m(&mut st)) }).map(|()| st)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn getdents64(&self, fd: Fd, buf: &mut [u8]) -> KResult<usize> {
        let n = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getdents64(2)`.
            unsafe { niji_sys_getdents64(f(fd), bm(buf), u(n)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn getcwd(&self, buf: &mut [u8]) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getcwd(2)`.
            unsafe { niji_sys_getcwd(bm(buf), z(buf.len())) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn chdir(&self, path: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `chdir(2)`.
            unsafe { niji_sys_chdir(s(path)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fchdir(&self, fd: Fd) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fchdir(2)`.
            unsafe { niji_sys_fchdir(f(fd)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn chroot(&self, path: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `chroot(2)`.
            unsafe { niji_sys_chroot(s(path)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mkdirat(&self, dir: Fd, path: KStr<'_>, mode: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mkdirat(2)`.
            unsafe { niji_sys_mkdirat(f(dir), s(path), u(mode)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mknodat(&self, dir: Fd, path: KStr<'_>, mode: u32, dev: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mknodat(2)`.
            unsafe { niji_sys_mknodat(f(dir), s(path), u(mode), u(dev)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn linkat(&self, old_dir: Fd, old: KStr<'_>, new_dir: Fd, new: KStr<'_>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `linkat(2)`.
            unsafe { niji_sys_linkat(f(old_dir), s(old), f(new_dir), s(new), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn symlinkat(&self, target: KStr<'_>, dir: Fd, path: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `symlinkat(2)`.
            unsafe { niji_sys_symlinkat(s(target), f(dir), s(path)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn readlinkat(&self, dir: Fd, path: KStr<'_>, buf: &mut [u8]) -> KResult<usize> {
        let n = i32::try_from(buf.len()).unwrap_or(i32::MAX);
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `readlinkat(2)`.
            unsafe { niji_sys_readlinkat(f(dir), s(path), bm(buf), i64::from(n)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn unlinkat(&self, dir: Fd, path: KStr<'_>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `unlinkat(2)`.
            unsafe { niji_sys_unlinkat(f(dir), s(path), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn renameat2(&self, old_dir: Fd, old: KStr<'_>, new_dir: Fd, new: KStr<'_>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `renameat2(2)`.
            unsafe { niji_sys_renameat2(f(old_dir), s(old), f(new_dir), s(new), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fchmodat(&self, dir: Fd, path: KStr<'_>, mode: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fchmodat(2)`.
            unsafe { niji_sys_fchmodat(f(dir), s(path), u(mode)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fchmodat2(&self, dir: Fd, path: KStr<'_>, mode: u32, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fchmodat2(2)`.
            unsafe { niji_sys_fchmodat2(f(dir), s(path), u(mode), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fchmod(&self, fd: Fd, mode: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fchmod(2)`.
            unsafe { niji_sys_fchmod(f(fd), u(mode)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fchownat(&self, dir: Fd, path: KStr<'_>, uid: u32, gid: u32, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fchownat(2)`.
            unsafe { niji_sys_fchownat(f(dir), s(path), u(uid), u(gid), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fchown(&self, fd: Fd, uid: u32, gid: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fchown(2)`.
            unsafe { niji_sys_fchown(f(fd), u(uid), u(gid)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn faccessat(&self, dir: Fd, path: KStr<'_>, mode: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `faccessat(2)`.
            unsafe { niji_sys_faccessat(f(dir), s(path), u(mode)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn faccessat2(&self, dir: Fd, path: KStr<'_>, mode: u32, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `faccessat2(2)`.
            unsafe { niji_sys_faccessat2(f(dir), s(path), u(mode), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn utimensat(&self, dir: Fd, path: Option<KStr<'_>>, times: Option<&[Timespec; 2]>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `utimensat(2)`.
            unsafe { niji_sys_utimensat(f(dir), os(path), oc(times), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setxattr(&self, path: KStr<'_>, nofollow: bool, name: KStr<'_>, value: &[u8], flags: u32) -> KResult<()> {
        unit(if nofollow {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `lsetxattr(2)`.
            unsafe { niji_sys_lsetxattr(s(path), s(name), b(value), z(value.len()), u(flags)) }
        } else {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setxattr(2)`.
            unsafe { niji_sys_setxattr(s(path), s(name), b(value), z(value.len()), u(flags)) }
        })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fsetxattr(&self, fd: Fd, name: KStr<'_>, value: &[u8], flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fsetxattr(2)`.
            unsafe { niji_sys_fsetxattr(f(fd), s(name), b(value), z(value.len()), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn getxattr(&self, path: KStr<'_>, nofollow: bool, name: KStr<'_>, buf: &mut [u8]) -> KResult<usize> {
        size(if nofollow {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `lgetxattr(2)`.
            unsafe { niji_sys_lgetxattr(s(path), s(name), bm(buf), z(buf.len())) }
        } else {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getxattr(2)`.
            unsafe { niji_sys_getxattr(s(path), s(name), bm(buf), z(buf.len())) }
        })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fgetxattr(&self, fd: Fd, name: KStr<'_>, buf: &mut [u8]) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fgetxattr(2)`.
            unsafe { niji_sys_fgetxattr(f(fd), s(name), bm(buf), z(buf.len())) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn listxattr(&self, path: KStr<'_>, nofollow: bool, buf: &mut [u8]) -> KResult<usize> {
        size(if nofollow {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `llistxattr(2)`.
            unsafe { niji_sys_llistxattr(s(path), bm(buf), z(buf.len())) }
        } else {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `listxattr(2)`.
            unsafe { niji_sys_listxattr(s(path), bm(buf), z(buf.len())) }
        })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn flistxattr(&self, fd: Fd, buf: &mut [u8]) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `flistxattr(2)`.
            unsafe { niji_sys_flistxattr(f(fd), bm(buf), z(buf.len())) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn removexattr(&self, path: KStr<'_>, nofollow: bool, name: KStr<'_>) -> KResult<()> {
        unit(if nofollow {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `lremovexattr(2)`.
            unsafe { niji_sys_lremovexattr(s(path), s(name)) }
        } else {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `removexattr(2)`.
            unsafe { niji_sys_removexattr(s(path), s(name)) }
        })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fremovexattr(&self, fd: Fd, name: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fremovexattr(2)`.
            unsafe { niji_sys_fremovexattr(f(fd), s(name)) })
    }

    // ------------------------------------------------------------ mounting
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mount(&self, source: Option<KStr<'_>>, target: KStr<'_>, fstype: Option<KStr<'_>>, flags: u64, data: Option<KStr<'_>>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mount(2)`.
            unsafe { niji_sys_mount(os(source), s(target), os(fstype), flags as i64, os(data)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn umount2(&self, target: KStr<'_>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `umount2(2)`.
            unsafe { niji_sys_umount2(s(target), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn pivot_root(&self, new_root: KStr<'_>, put_old: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pivot_root(2)`.
            unsafe { niji_sys_pivot_root(s(new_root), s(put_old)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fsopen(&self, fstype: KStr<'_>, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fsopen(2)`.
            unsafe { niji_sys_fsopen(s(fstype), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fsconfig(&self, fd: Fd, cmd: FsconfigCmd, key: Option<KStr<'_>>, value: FsValue<'_>, aux: i32) -> KResult<()> {
        let v = match value {
            FsValue::None => ptr::null(),
            FsValue::Str(k) => s(k),
            FsValue::Binary(bytes) => b(bytes),
        };
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fsconfig(2)`.
            unsafe { niji_sys_fsconfig(f(fd), u(cmd.code()), os(key), v, i64::from(aux)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fsmount(&self, fd: Fd, flags: u32, attrs: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fsmount(2)`.
            unsafe { niji_sys_fsmount(f(fd), u(flags), u(attrs)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn fspick(&self, dir: Fd, path: KStr<'_>, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fspick(2)`.
            unsafe { niji_sys_fspick(f(dir), s(path), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn move_mount(&self, from_dir: Fd, from: KStr<'_>, to_dir: Fd, to: KStr<'_>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `move_mount(2)`.
            unsafe { niji_sys_move_mount(f(from_dir), s(from), f(to_dir), s(to), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn open_tree(&self, dir: Fd, path: KStr<'_>, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `open_tree(2)`.
            unsafe { niji_sys_open_tree(f(dir), s(path), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mount_setattr(&self, dir: Fd, path: KStr<'_>, flags: u32, attr: &MountAttr) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mount_setattr(2)`.
            unsafe { niji_sys_mount_setattr(f(dir), s(path), u(flags), c(attr), z(size_of::<MountAttr>())) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn swapon(&self, path: KStr<'_>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `swapon(2)`.
            unsafe { niji_sys_swapon(s(path), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn swapoff(&self, path: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `swapoff(2)`.
            unsafe { niji_sys_swapoff(s(path)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn quotactl(&self, cmd: QuotaCmd, qtype: u32, special: Option<KStr<'_>>, id: i32, buf: &mut [u8]) -> KResult<()> {
        if buf.len() < cmd.buffer_len() {
            return Err(Errno::EINVAL);
        }
        let addr = if cmd.buffer_len() == 0 { ptr::null_mut() } else { bm(buf) };
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `quotactl(2)`.
            unsafe { niji_sys_quotactl(u((cmd.code() << 8) | (qtype & 0xff)), os(special), i64::from(id), addr) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn statmount(&self, req: &MntIdReq, buf: &mut [u8], flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `statmount(2)`.
            unsafe { niji_sys_statmount(c(req), bm(buf), z(buf.len()), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn listmount(&self, req: &MntIdReq, ids: &mut [u64], flags: u32) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `listmount(2)`.
            unsafe { niji_sys_listmount(c(req), ids.as_mut_ptr().cast(), z(ids.len()), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn quotactl_on(&self, qtype: u32, special: KStr<'_>, format: i32, quota_file: KStr<'_>) -> KResult<()> {
        // Q_QUOTAON reads the quota file name through `addr` (the table's `p` kind covers both
        // directions; this command only reads).
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `quotactl(2)`.
            unsafe { niji_sys_quotactl(u((0x80_0002 << 8) | (qtype & 0xff)), s(special), i64::from(format), s(quota_file).cast_mut()) })
    }

    // ------------------------------------------------------------ sockets
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn socket(&self, domain: u32, stype: u32, protocol: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `socket(2)`.
            unsafe { niji_sys_socket(u(domain), u(stype), u(protocol)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn socketpair(&self, domain: u32, stype: u32, protocol: u32) -> KResult<[Fd; 2]> {
        let mut sv = [0i32; 2];
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `socketpair(2)`.
            unsafe { niji_sys_socketpair(u(domain), u(stype), u(protocol), m(&mut sv)) }).map(|()| sv.map(Fd::new))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn bind(&self, fd: Fd, addr: &[u8]) -> KResult<()> {
        let n = u32::try_from(addr.len()).map_err(|_| Errno::EINVAL)?;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `bind(2)`.
            unsafe { niji_sys_bind(f(fd), b(addr), u(n)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn listen(&self, fd: Fd, backlog: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `listen(2)`.
            unsafe { niji_sys_listen(f(fd), i64::from(backlog)) })
    }
    fn accept(&self, fd: Fd, peer: Option<&mut SockAddrBuf>) -> KResult<Fd> {
        // ARCH(x86_64): the accept call, as the reference issues for accept() (D-15.9); aarch64
        // uses accept4 with no flags.
        #[cfg(target_arch = "x86_64")]
        return accept_peer(peer, |a, l| sc!(nr::ACCEPT; f(fd), a, l));
        // ARCH(x86_64): non-x86_64 uses accept4 with flags 0.
        #[cfg(not(target_arch = "x86_64"))]
        self.accept4(fd, peer, 0)
    }
    fn accept4(&self, fd: Fd, peer: Option<&mut SockAddrBuf>, flags: u32) -> KResult<Fd> {
        accept_peer(peer, |a, l| sc!(nr::ACCEPT4; f(fd), a, l, u(flags)))
    }
    fn connect(&self, fd: Fd, addr: &[u8]) -> KResult<()> {
        let n = u32::try_from(addr.len()).map_err(|_| Errno::EINVAL)?;
        unit(sc!(nr::CONNECT; f(fd), b(addr), u(n)))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn shutdown(&self, fd: Fd, how: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `shutdown(2)`.
            unsafe { niji_sys_shutdown(f(fd), u(how)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn getsockname(&self, fd: Fd, addr: &mut SockAddrBuf) -> KResult<()> {
        let mut len = addr.capacity();
        let a = ptr::with_exposed_provenance_mut(addr.storage_addr());
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getsockname(2)`.
            unsafe { niji_sys_getsockname(f(fd), a, m(&mut len)) })?;
        addr.__set_len(len);
        Ok(())
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn getpeername(&self, fd: Fd, addr: &mut SockAddrBuf) -> KResult<()> {
        let mut len = addr.capacity();
        let a = ptr::with_exposed_provenance_mut(addr.storage_addr());
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getpeername(2)`.
            unsafe { niji_sys_getpeername(f(fd), a, m(&mut len)) })?;
        addr.__set_len(len);
        Ok(())
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn getsockopt(&self, fd: Fd, level: u32, name: u32, value: &mut [u8]) -> KResult<usize> {
        let mut len = u32::try_from(value.len()).unwrap_or(u32::MAX);
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getsockopt(2)`.
            unsafe { niji_sys_getsockopt(f(fd), u(level), u(name), bm(value), m(&mut len)) })?;
        Ok(len as usize)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setsockopt(&self, fd: Fd, level: SockLevel, name: u32, value: &[u8]) -> KResult<()> {
        let n = u32::try_from(value.len()).map_err(|_| Errno::EINVAL)?;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setsockopt(2)`.
            unsafe { niji_sys_setsockopt(f(fd), u(level.code()), u(name), b(value), u(n)) })
    }
    fn sendto(&self, fd: Fd, buf: &[u8], flags: u32, addr: Option<&[u8]>) -> KResult<usize> {
        let (a, n) = match addr {
            Some(a) => (b(a), u32::try_from(a.len()).map_err(|_| Errno::EINVAL)?),
            None => (ptr::null(), 0),
        };
        size(sc!(nr::SENDTO; f(fd), b(buf), z(buf.len()), u(flags), a, u(n)))
    }
    fn recvfrom(&self, fd: Fd, buf: &mut [u8], flags: u32, from: Option<&mut SockAddrBuf>) -> KResult<usize> {
        match from {
            None => size(sc!(nr::RECVFROM; f(fd), bm(buf), z(buf.len()), u(flags), ptr::null_mut(), ptr::null_mut())),
            Some(p) => {
                let mut len = p.capacity();
                let a = ptr::with_exposed_provenance_mut(p.storage_addr());
                let n = size(sc!(nr::RECVFROM; f(fd), bm(buf), z(buf.len()), u(flags), a, m(&mut len)))?;
                p.__set_len(len);
                Ok(n)
            }
        }
    }
    fn sendmsg(&self, fd: Fd, msg: &MsgHdr<'_>, flags: u32) -> KResult<usize> {
        size(sc!(nr::SENDMSG; f(fd), c(msg), u(flags)))
    }
    fn recvmsg(&self, fd: Fd, msg: &mut MsgHdrMut<'_>, flags: u32) -> KResult<usize> {
        size(sc!(nr::RECVMSG; f(fd), m(msg), u(flags)))
    }
    fn sendmmsg(&self, fd: Fd, msgs: &mut [MMsgHdr<'_>], flags: u32) -> KResult<usize> {
        let n = u32::try_from(msgs.len()).unwrap_or(u32::MAX);
        size(sc!(nr::SENDMMSG; f(fd), msgs.as_mut_ptr().cast(), u(n), u(flags)))
    }
    fn recvmmsg(&self, fd: Fd, msgs: &mut [MMsgHdrMut<'_>], flags: u32, timeout: Option<&mut Timespec>) -> KResult<usize> {
        let n = u32::try_from(msgs.len()).unwrap_or(u32::MAX);
        size(sc!(nr::RECVMMSG; f(fd), msgs.as_mut_ptr().cast(), u(n), u(flags), om(timeout)))
    }

    // ------------------------------------------------------------ time
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn clock_gettime(&self, clock: i32) -> KResult<Timespec> {
        match vdso_fn(V_CLOCK_GETTIME) {
            Some(func) => {
                let mut ts = Timespec::default();
                unit(
                    // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
                    unsafe { ffi::niji_machine_vcall2(func, i64::from(clock), m(&mut ts)) }).map(|()| ts)
            }
            None => self.clock_gettime_syscall(clock),
        }
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn clock_getres(&self, clock: i32) -> KResult<Timespec> {
        match vdso_fn(V_CLOCK_GETRES) {
            Some(func) => {
                let mut ts = Timespec::default();
                unit(
                    // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
                    unsafe { ffi::niji_machine_vcall2(func, i64::from(clock), m(&mut ts)) }).map(|()| ts)
            }
            None => self.clock_getres_syscall(clock),
        }
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn clock_settime(&self, clock: i32, ts: &Timespec) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `clock_settime(2)`.
            unsafe { niji_sys_clock_settime(i64::from(clock), c(ts)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn clock_adjtime(&self, clock: i32, tx: &mut Timex) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `clock_adjtime(2)`.
            unsafe { niji_sys_clock_adjtime(i64::from(clock), m(tx)) })
    }
    fn clock_nanosleep(&self, clock: i32, flags: u32, req: &Timespec, rem: Option<&mut Timespec>) -> KResult<()> {
        unit(sc!(nr::CLOCK_NANOSLEEP; i64::from(clock), u(flags), c(req), om(rem)))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn gettimeofday(&self) -> KResult<(Timeval, Timezone)> {
        match vdso_fn(V_GETTIMEOFDAY) {
            Some(func) => {
                let (mut tv, mut tz) = (Timeval::default(), Timezone::default());
                unit(
                    // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
                    unsafe { ffi::niji_machine_vcall3(func, m(&mut tv), m(&mut tz), ptr::null_mut()) }).map(|()| (tv, tz))
            }
            None => self.gettimeofday_syscall(),
        }
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn settimeofday(&self, tv: Option<&Timeval>, tz: Option<&Timezone>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `settimeofday(2)`.
            unsafe { niji_sys_settimeofday(oc(tv), oc(tz)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn time(&self) -> KResult<i64> {
        match vdso_fn(V_TIME) {
            Some(func) => r(
                // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
                unsafe { ffi::niji_machine_vcall3(func, ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) }).map(|v| v as i64),
            None => self.time_syscall(),
        }
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn times(&self, buf: &mut Tms) -> KResult<u64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `times(2)`.
            unsafe { niji_sys_times(m(buf)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setitimer(&self, which: u32, new: &Itimerval) -> KResult<Itimerval> {
        let mut old = Itimerval::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setitimer(2)`.
            unsafe { niji_sys_setitimer(u(which), c(new), m(&mut old)) }).map(|()| old)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn getitimer(&self, which: u32) -> KResult<Itimerval> {
        let mut cur = Itimerval::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getitimer(2)`.
            unsafe { niji_sys_getitimer(u(which), m(&mut cur)) }).map(|()| cur)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn alarm(&self, seconds: u32) -> KResult<u32> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `alarm(2)`.
            unsafe { niji_sys_alarm(u(seconds)) }).map(|v| v as u32)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn timer_create(&self, clock: i32, event: Option<&SigEvent>) -> KResult<i32> {
        let mut id = 0i32;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timer_create(2)`.
            unsafe { niji_sys_timer_create(i64::from(clock), oc(event), m(&mut id)) }).map(|()| id)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn timer_settime(&self, id: i32, flags: u32, new: &Itimerspec) -> KResult<Itimerspec> {
        let mut old = Itimerspec::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timer_settime(2)`.
            unsafe { niji_sys_timer_settime(i64::from(id), u(flags), c(new), m(&mut old)) }).map(|()| old)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn timer_gettime(&self, id: i32) -> KResult<Itimerspec> {
        let mut cur = Itimerspec::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timer_gettime(2)`.
            unsafe { niji_sys_timer_gettime(i64::from(id), m(&mut cur)) }).map(|()| cur)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn timer_getoverrun(&self, id: i32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timer_getoverrun(2)`.
            unsafe { niji_sys_timer_getoverrun(i64::from(id)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn timer_delete(&self, id: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timer_delete(2)`.
            unsafe { niji_sys_timer_delete(i64::from(id)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn timerfd_create(&self, clock: i32, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timerfd_create(2)`.
            unsafe { niji_sys_timerfd_create(i64::from(clock), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn timerfd_settime(&self, fd: Fd, flags: u32, new: &Itimerspec) -> KResult<Itimerspec> {
        let mut old = Itimerspec::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timerfd_settime(2)`.
            unsafe { niji_sys_timerfd_settime(f(fd), u(flags), c(new), m(&mut old)) }).map(|()| old)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn timerfd_gettime(&self, fd: Fd) -> KResult<Itimerspec> {
        let mut cur = Itimerspec::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timerfd_gettime(2)`.
            unsafe { niji_sys_timerfd_gettime(f(fd), m(&mut cur)) }).map(|()| cur)
    }

    // ------------------------------------------------------------ scheduling, resources
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sched_setscheduler(&self, pid: i32, policy: u32, param: &SchedParam) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_setscheduler(2)`.
            unsafe { niji_sys_sched_setscheduler(i64::from(pid), u(policy), c(param)) })
    }
    fn sched_getscheduler(&self, pid: i32) -> KResult<u32> {
        r(niji_sys_sched_getscheduler(i64::from(pid))).map(|v| v as u32)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sched_setparam(&self, pid: i32, param: &SchedParam) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_setparam(2)`.
            unsafe { niji_sys_sched_setparam(i64::from(pid), c(param)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sched_getparam(&self, pid: i32) -> KResult<SchedParam> {
        let mut p = SchedParam::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_getparam(2)`.
            unsafe { niji_sys_sched_getparam(i64::from(pid), m(&mut p)) }).map(|()| p)
    }
    fn sched_get_priority_min(&self, policy: u32) -> KResult<i32> {
        int(niji_sys_sched_get_priority_min(u(policy)))
    }
    fn sched_get_priority_max(&self, policy: u32) -> KResult<i32> {
        int(niji_sys_sched_get_priority_max(u(policy)))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sched_rr_get_interval(&self, pid: i32) -> KResult<Timespec> {
        let mut ts = Timespec::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_rr_get_interval(2)`.
            unsafe { niji_sys_sched_rr_get_interval(i64::from(pid), m(&mut ts)) }).map(|()| ts)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sched_setaffinity(&self, pid: i32, mask: &[u8]) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_setaffinity(2)`.
            unsafe { niji_sys_sched_setaffinity(i64::from(pid), z(mask.len()), b(mask)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sched_getaffinity(&self, pid: i32, mask: &mut [u8]) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_getaffinity(2)`.
            unsafe { niji_sys_sched_getaffinity(i64::from(pid), z(mask.len()), bm(mask)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn getcpu(&self) -> KResult<(u32, u32)> {
        match vdso_fn(V_GETCPU) {
            Some(func) => {
                let (mut cpu, mut node) = (0u32, 0u32);
                unit(
                    // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
                    unsafe { ffi::niji_machine_vcall3(func, m(&mut cpu), m(&mut node), ptr::null_mut()) }).map(|()| (cpu, node))
            }
            None => self.getcpu_syscall(),
        }
    }
    fn getpriority(&self, which: u32, who: u32) -> KResult<i32> {
        int(niji_sys_getpriority(u(which), u(who)))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setpriority(&self, which: u32, who: u32, prio: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setpriority(2)`.
            unsafe { niji_sys_setpriority(u(which), u(who), i64::from(prio)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn prlimit(&self, pid: i32, resource: u32, new: Option<&Rlimit>) -> KResult<Rlimit> {
        let mut old = Rlimit::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `prlimit64(2)`.
            unsafe { niji_sys_prlimit64(i64::from(pid), u(resource), oc(new), m(&mut old)) }).map(|()| old)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn getrusage(&self, who: i32) -> KResult<Rusage> {
        let mut ru = Rusage::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getrusage(2)`.
            unsafe { niji_sys_getrusage(i64::from(who), m(&mut ru)) }).map(|()| ru)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sysinfo(&self) -> KResult<Sysinfo> {
        let mut si = Sysinfo::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sysinfo(2)`.
            unsafe { niji_sys_sysinfo(m(&mut si)) }).map(|()| si)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sched_setattr(&self, pid: i32, attr: &SchedAttr, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_setattr(2)`.
            unsafe { niji_sys_sched_setattr(i64::from(pid), c(attr), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sched_getattr(&self, pid: i32, flags: u32) -> KResult<SchedAttr> {
        let mut a = SchedAttr::default();
        let size = a.size();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_getattr(2)`.
            unsafe { niji_sys_sched_getattr(i64::from(pid), m(&mut a), u(size), u(flags)) }).map(|()| a)
    }

    // ------------------------------------------------------------ IPC
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn msgget(&self, key: i32, flags: u32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `msgget(2)`.
            unsafe { niji_sys_msgget(i64::from(key), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn msgsnd(&self, id: i32, msg: &[u8], flags: u32) -> KResult<()> {
        let text = msg.len().checked_sub(8).ok_or(Errno::EINVAL)?;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `msgsnd(2)`.
            unsafe { niji_sys_msgsnd(i64::from(id), b(msg), z(text), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn msgrcv(&self, id: i32, buf: &mut [u8], mtype: i64, flags: u32) -> KResult<usize> {
        let text = buf.len().checked_sub(8).ok_or(Errno::EINVAL)?;
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `msgrcv(2)`.
            unsafe { niji_sys_msgrcv(i64::from(id), bm(buf), z(text), mtype, u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn msgctl(&self, id: i32, cmd: MsgCtl, buf: &mut MsqidDs) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `msgctl(2)`.
            unsafe { niji_sys_msgctl(i64::from(id), u(cmd.code()), m(buf)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn semget(&self, key: i32, nsems: i32, flags: u32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `semget(2)`.
            unsafe { niji_sys_semget(i64::from(key), i64::from(nsems), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn semtimedop(&self, id: i32, ops: &[Sembuf], timeout: Option<&Timespec>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `semtimedop(2)`.
            unsafe { niji_sys_semtimedop(i64::from(id), ops.as_ptr().cast(), z(ops.len()), oc(timeout)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn semctl_int(&self, id: i32, num: i32, cmd: SemCtlInt, value: i32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `semctl(2)`.
            unsafe { niji_sys_semctl(i64::from(id), i64::from(num), u(cmd.code()), i64::from(value)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn semctl_ds(&self, id: i32, cmd: SemCtlDs, buf: &mut SemidDs) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `semctl(2)`.
            unsafe { niji_sys_semctl(i64::from(id), 0, u(cmd.code()), xm(buf)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn semctl_getall(&self, id: i32, values: &mut [u16]) -> KResult<()> {
        let mut ds = SemidDs::default();
        self.semctl_ds(id, SemCtlDs::Stat, &mut ds)?;
        if (values.len() as u64) < ds.nsems() {
            return Err(Errno::EINVAL);
        }
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `semctl(2)`.
            unsafe { niji_sys_semctl(i64::from(id), 0, u(GETALL), values.as_mut_ptr().expose_provenance() as i64) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn semctl_setall(&self, id: i32, values: &[u16]) -> KResult<()> {
        let mut ds = SemidDs::default();
        self.semctl_ds(id, SemCtlDs::Stat, &mut ds)?;
        if (values.len() as u64) < ds.nsems() {
            return Err(Errno::EINVAL);
        }
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `semctl(2)`.
            unsafe { niji_sys_semctl(i64::from(id), 0, u(SETALL), values.as_ptr().expose_provenance() as i64) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn shmget(&self, key: i32, size_: usize, flags: u32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `shmget(2)`.
            unsafe { niji_sys_shmget(i64::from(key), z(size_), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn shmat(&self, id: i32, flags: u32) -> KResult<Region> {
        if flags & SHM_REMAP != 0 {
            return Err(Errno::EINVAL);
        }
        let mut ds = ShmidDs::default();
        self.shmctl(id, ShmCtl::Stat, &mut ds)?;
        let len = page_round(ds.segsz() as usize)?;
        let addr = r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `shmat(2)`.
            unsafe { niji_sys_shmat(i64::from(id), 0, u(flags)) })? as usize;
        let mut prot = if flags & SHM_RDONLY != 0 { PROT_READ } else { PROT_READ | PROT_WRITE };
        if flags & SHM_EXEC != 0 {
            prot |= PROT_EXEC;
        }
        Ok(Region::__from_kernel(addr, len, prot, RegionKind::Shm))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn shmdt(&self, region: Region) -> KResult<()> {
        if region.kind() != RegionKind::Shm {
            return Err(Errno::EINVAL);
        }
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `shmdt(2)`.
            unsafe { niji_sys_shmdt(z(region.addr())) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn shmctl(&self, id: i32, cmd: ShmCtl, buf: &mut ShmidDs) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `shmctl(2)`.
            unsafe { niji_sys_shmctl(i64::from(id), u(cmd.code()), m(buf)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mq_open(&self, name: KStr<'_>, flags: u32, mode: u32, attr: Option<&MqAttr>) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mq_open(2)`.
            unsafe { niji_sys_mq_open(s(name), u(flags), u(mode), oc(attr)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mq_unlink(&self, name: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mq_unlink(2)`.
            unsafe { niji_sys_mq_unlink(s(name)) })
    }
    fn mq_timedsend(&self, fd: Fd, msg: &[u8], prio: u32, timeout: Option<&Timespec>) -> KResult<()> {
        // A cancellation point in the `CP` kernel (§25.3).
        unit(sc!(nr::MQ_TIMEDSEND; f(fd), b(msg), z(msg.len()), u(prio), oc(timeout)))
    }
    fn mq_timedreceive(&self, fd: Fd, buf: &mut [u8], prio: Option<&mut u32>, timeout: Option<&Timespec>) -> KResult<usize> {
        size(sc!(nr::MQ_TIMEDRECEIVE; f(fd), bm(buf), z(buf.len()), om(prio), oc(timeout)))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mq_notify(&self, fd: Fd, event: Option<&SigEvent>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mq_notify(2)`.
            unsafe { niji_sys_mq_notify(f(fd), oc(event)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn mq_getsetattr(&self, fd: Fd, new: Option<&MqAttr>) -> KResult<MqAttr> {
        let mut old = MqAttr::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mq_getsetattr(2)`.
            unsafe { niji_sys_mq_getsetattr(f(fd), oc(new), m(&mut old)) }).map(|()| old)
    }

    // ------------------------------------------------------------ randomness
    fn getrandom(&self, buf: &mut [u8], flags: u32) -> KResult<usize> {
        size(sc!(nr::GETRANDOM; bm(buf), z(buf.len()), u(flags)))
    }

    // ------------------------------------------------------------ system
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn uname(&self) -> KResult<Utsname> {
        let mut un = Utsname::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `uname(2)`.
            unsafe { niji_sys_uname(m(&mut un)) }).map(|()| un)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sethostname(&self, name: &[u8]) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sethostname(2)`.
            unsafe { niji_sys_sethostname(b(name), z(name.len())) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setdomainname(&self, name: &[u8]) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setdomainname(2)`.
            unsafe { niji_sys_setdomainname(b(name), z(name.len())) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn reboot(&self, magic1: u32, magic2: u32, cmd: u32, arg: Option<KStr<'_>>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `reboot(2)`.
            unsafe { niji_sys_reboot(u(magic1), u(magic2), u(cmd), os(arg)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn syslog(&self, action: i32, buf: &mut [u8]) -> KResult<usize> {
        let n = i32::try_from(buf.len()).unwrap_or(i32::MAX);
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `syslog(2)`.
            unsafe { niji_sys_syslog(i64::from(action), bm(buf), i64::from(n)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn acct(&self, path: Option<KStr<'_>>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `acct(2)`.
            unsafe { niji_sys_acct(os(path)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn ioperm(&self, from: u64, num: u64, on: bool) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioperm(2)`.
            unsafe { niji_sys_ioperm(from as i64, num as i64, i64::from(on)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn iopl(&self, level: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `iopl(2)`.
            unsafe { niji_sys_iopl(u(level)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn modify_ldt_read(&self, func: u32, buf: &mut [u8]) -> KResult<usize> {
        if func != 0 && func != 2 {
            return Err(Errno::EINVAL);
        }
        // The kernel's result is an `int` in the low half of the register (an error such as
        // -EFAULT arrives as 0xfffffff2): read it as an `int` before decoding.
        size(i64::from(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `modify_ldt(2)`.
            unsafe { niji_sys_modify_ldt(u(func), bm(buf), z(buf.len())) } as i32))
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn init_module(&self, image: &[u8], params: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `init_module(2)`.
            unsafe { niji_sys_init_module(b(image), z(image.len()), s(params)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn finit_module(&self, fd: Fd, params: KStr<'_>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `finit_module(2)`.
            unsafe { niji_sys_finit_module(f(fd), s(params), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn delete_module(&self, name: KStr<'_>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `delete_module(2)`.
            unsafe { niji_sys_delete_module(s(name), u(flags)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn vhangup(&self) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `vhangup(2)`.
            unsafe { niji_sys_vhangup() })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn personality(&self, persona: u32) -> KResult<u32> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `personality(2)`.
            unsafe { niji_sys_personality(u(persona)) }).map(|v| v as u32)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn prctl_int(&self, opt: PrctlInt, a2: u64, a3: u64) -> KResult<i64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `prctl(2)`.
            unsafe { niji_sys_prctl(u(opt.code()), a2 as i64, a3 as i64, 0, 0) }).map(|v| v as i64)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn prctl_get_int(&self, opt: PrctlIntOut) -> KResult<i32> {
        let mut v = 0i32;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `prctl(2)`.
            unsafe { niji_sys_prctl(u(opt.code()), xm(&mut v), 0, 0, 0) }).map(|()| v)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn prctl_set_name(&self, name: &[u8; 16]) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `prctl(2)`.
            unsafe { niji_sys_prctl(u(PR_SET_NAME), xc(name), 0, 0, 0) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn prctl_get_name(&self) -> KResult<[u8; 16]> {
        let mut name = [0u8; 16];
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `prctl(2)`.
            unsafe { niji_sys_prctl(u(PR_GET_NAME), xm(&mut name), 0, 0, 0) }).map(|()| name)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn unshare(&self, flags: u64) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `unshare(2)`.
            unsafe { niji_sys_unshare(flags as i64) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setns(&self, fd: Fd, nstype: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setns(2)`.
            unsafe { niji_sys_setns(f(fd), u(nstype)) })
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn ptrace(&self, op: PtraceOp, pid: i32, addr: u64, data: u64) -> KResult<i64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ptrace(2)`.
            unsafe { niji_sys_ptrace(u(op.code()), i64::from(pid), addr as i64, data as i64) }).map(|v| v as i64)
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn ptrace_peek(&self, op: PtracePeek, pid: i32, addr: u64) -> KResult<u64> {
        let mut word = 0u64;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ptrace(2)`.
            unsafe { niji_sys_ptrace(u(op.code()), i64::from(pid), addr as i64, xm(&mut word)) }).map(|()| word)
    }

    // ------------------------------------------------------------ infallible
    fn getpid(&self) -> i32 {
        niji_sys_getpid() as i32
    }
    fn getppid(&self) -> i32 {
        niji_sys_getppid() as i32
    }
    fn gettid(&self) -> i32 {
        niji_sys_gettid() as i32
    }
    fn getuid(&self) -> u32 {
        niji_sys_getuid() as u32
    }
    fn geteuid(&self) -> u32 {
        niji_sys_geteuid() as u32
    }
    fn getgid(&self) -> u32 {
        niji_sys_getgid() as u32
    }
    fn getegid(&self) -> u32 {
        niji_sys_getegid() as u32
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setfsuid(&self, uid: u32) -> u32 {
        // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setfsuid(2)`.
        let r = unsafe { niji_sys_setfsuid(u(uid)) };
        r as u32
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn setfsgid(&self, gid: u32) -> u32 {
        // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setfsgid(2)`.
        let r = unsafe { niji_sys_setfsgid(u(gid)) };
        r as u32
    }
    fn getpgrp(&self) -> i32 {
        niji_sys_getpgrp() as i32
    }
    fn sched_yield(&self) {
        let _ = niji_sys_sched_yield();
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn sync(&self) {
        let _ =
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sync(2)`.
            unsafe { niji_sys_sync() };
    }
    fn umask(&self, mask: u32) -> u32 {
        niji_sys_umask(u(mask)) as u32
    }
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn exit_group(&self, status: i32) -> ! {
        loop {
            let _ =
                // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `exit_group(2)`.
                unsafe { niji_sys_exit_group(i64::from(status)) };
        }
    }
    fn region_bytes<'a>(&self, region: &'a mut Region) -> Option<&'a mut [u8]> {
        conv::region_bytes(region)
    }
    fn region_words<'a>(&self, region: &'a Region) -> Option<&'a [AtomicU32]> {
        conv::region_words(region)
    }
}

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
        assert_eq!(resolve_vdso(0), [0; 5]);
    }
}
