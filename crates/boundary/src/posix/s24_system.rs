//! Translation for spec §24: the system (§24.1 limits, §24.2 usage, §24.3 priorities and
//! scheduling, §24.4 configuration queries, §24.5–§24.6 system identity and `syscall`, plus
//! compat-only entries for removed kernel calls).
//!
//! `sysconf`'s three meanings share one return channel (D-24.1): the value, -1 without `errno`
//! for "no limit", -1 with `errno` for an unknown name. The fixed answers are the reference
//! glibc's (`niji_legacy::sysconf_table`, generated from `spec/abi/sysconf.tsv`), the computed
//! ones `niji::system`'s. `ulimit` and `syscall` are variadic: their C entry points are
//! adapters (`csys/src/adapter/variadic.c`) forwarding to `niji_ulimit2` and
//! `niji_syscall7`.

use niji::system;
use niji_abi::ctypes::{c_char, c_int, c_long, c_uint, c_ulong, c_void, size_t};
use niji_kernel::errno::Errno;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{Rlimit, Rusage, SchedParam, Sysinfo, Timespec, Utsname};
use niji_legacy::sys_compat;

use crate::conv;
use crate::export;
use crate::ffi;
use crate::nr;
use crate::posix::{cptr, s03_memory};
use crate::process;
use crate::raw;
use crate::ret;
use crate::strz;
use crate::sys::CSys;

/// `prlimit64` for the setters: forwards raw pointers so `new == old` and kernel `EFAULT` work
/// without UB. When the process sets its own `RLIMIT_AS`, the heap's cached limit follows.
fn set_limit(pid: c_int, resource: c_int, new: *const Rlimit, old: *mut Rlimit) -> Result<(), Errno> {
    raw::prlimit64(pid, conv::bits(resource), new, old)?;
    if !new.is_null()
        && conv::bits(resource) == niji_kernel::uapi::RLIMIT_AS
        && (pid == 0 || pid == CSys.getpid())
        && let Ok(cur) = CSys.prlimit(0, niji_kernel::uapi::RLIMIT_AS, None)
    {
        crate::heap::note_address_limit(cur.cur);
    }
    Ok(())
}

fn get_limit(resource: c_int, rl: *mut Rlimit) -> Result<(), Errno> {
    if rl.is_null() {
        return Err(Errno::EFAULT);
    }
    raw::prlimit64(0, conv::bits(resource), core::ptr::null(), rl)
}

fn set_limit_req(resource: c_int, rl: *const Rlimit) -> Result<(), Errno> {
    if rl.is_null() {
        return Err(Errno::EFAULT);
    }
    set_limit(0, resource, rl, core::ptr::null_mut())
}

export! { "GLIBC_2.2.5";
pub extern "C" fn getrlimit(resource: c_int, rl: *mut Rlimit) -> c_int {
    ret::zero(get_limit(resource, rl))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn getrlimit64(resource: c_int, rl: *mut Rlimit) -> c_int {
    ret::zero(get_limit(resource, rl))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn setrlimit(resource: c_int, rl: *const Rlimit) -> c_int {
    ret::zero(set_limit_req(resource, rl))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn setrlimit64(resource: c_int, rl: *const Rlimit) -> c_int {
    ret::zero(set_limit_req(resource, rl))
}}

export! { "GLIBC_2.13";
pub extern "C" fn prlimit(pid: c_int, resource: c_int, new: *const Rlimit, old: *mut Rlimit) -> c_int {
    ret::zero(set_limit(pid, resource, new, old))
}}

export! { "GLIBC_2.13";
pub extern "C" fn prlimit64(pid: c_int, resource: c_int, new: *const Rlimit, old: *mut Rlimit) -> c_int {
    ret::zero(set_limit(pid, resource, new, old))
}}

export! { "NIJI_PRIVATE";
pub extern "C" fn niji_ulimit2(cmd: c_int, newlimit: c_long) -> c_long {
    ret::long(sys_compat::ulimit(&CSys, &CSys, &process::ProcessAux, cmd, newlimit))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn vlimit(resource: c_int, value: c_int) -> c_int {
    ret::zero(sys_compat::vlimit(&CSys, resource, value))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn getrusage(who: c_int, usage: *mut Rusage) -> c_int {
    ret::zero(raw::getrusage(who, usage))
}}

crate::internal_entry! {
/// `vtimes@GLIBC_2.2.5`.
pub extern "C" fn niji_compat_vtimes(current: *mut sys_compat::Vtimes, child: *mut sys_compat::Vtimes) -> c_int {
    ret::zero(vtimes_raw(current, child))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn vtimes(current: *mut sys_compat::Vtimes, child: *mut sys_compat::Vtimes) -> c_int {
    niji_compat_vtimes(current, child)
}}

fn vtimes_raw(current: *mut sys_compat::Vtimes, child: *mut sys_compat::Vtimes) -> Result<(), Errno> {
    cptr::check_opt_mut(current)?;
    cptr::check_opt_mut(child)?;
    let (a, b) = sys_compat::vtimes(&CSys)?;
    cptr::write_opt(current, a)?;
    cptr::write_opt(child, b)
}

export! { "GLIBC_2.2.5";
pub extern "C" fn nice(inc: c_int) -> c_int {
    ret::signed(sys_compat::nice(&CSys, inc))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn getpriority(which: c_int, who: c_uint) -> c_int {
    ret::signed(sys_compat::getpriority(&CSys, conv::bits(which), who))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn setpriority(which: c_int, who: c_uint, prio: c_int) -> c_int {
    ret::zero(CSys.setpriority(conv::bits(which), who, prio))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sched_setscheduler(pid: c_int, policy: c_int, param: *const SchedParam) -> c_int {
    ret::zero(raw::sched_setscheduler(pid, conv::bits(policy), param))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __sched_setscheduler(pid: c_int, policy: c_int, param: *const SchedParam) -> c_int {
    ret::zero(raw::sched_setscheduler(pid, conv::bits(policy), param))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sched_getscheduler(pid: c_int) -> c_int {
    ret::int(CSys.sched_getscheduler(pid).map(i64::from))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __sched_getscheduler(pid: c_int) -> c_int {
    ret::int(CSys.sched_getscheduler(pid).map(i64::from))
}}

// `sched_setattr` and `sched_getattr` (§24.3, glibc 2.41): thin wrappers. The
// caller's `struct sched_attr` (kernel UAPI) goes to the kernel unchanged, whatever its size: the
// kernel runs the size protocol (it reads `attr->size`, answers E2BIG and writes its own size
// back), so a typed copy here would lose the write-back and refuse sizes the kernel accepts. A
// null or bad pointer is the kernel's EINVAL or EFAULT; nothing here dereferences it.
export! { "GLIBC_2.41";
pub extern "C" fn sched_setattr(pid: c_int, attr: *mut c_void, flags: c_uint) -> c_int {
    ret::zero(raw::syscall(nr::SCHED_SETATTR, [i64::from(pid), addr_word(attr.cast_const()), i64::from(flags), 0, 0, 0]).map(drop))
}}

export! { "GLIBC_2.41";
pub extern "C" fn sched_getattr(pid: c_int, attr: *mut c_void, size: c_uint, flags: c_uint) -> c_int {
    ret::zero(raw::syscall(nr::SCHED_GETATTR, [i64::from(pid), addr_word(attr.cast_const()), i64::from(size), i64::from(flags), 0, 0]).map(drop))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sched_setparam(pid: c_int, param: *const SchedParam) -> c_int {
    ret::zero(raw::sched_setparam(pid, param))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sched_getparam(pid: c_int, param: *mut SchedParam) -> c_int {
    ret::zero(raw::sched_getparam(pid, param))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __sched_getparam(pid: c_int, param: *mut SchedParam) -> c_int {
    ret::zero(raw::sched_getparam(pid, param))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sched_get_priority_min(policy: c_int) -> c_int {
    ret::int32(CSys.sched_get_priority_min(conv::bits(policy)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __sched_get_priority_min(policy: c_int) -> c_int {
    ret::int32(CSys.sched_get_priority_min(conv::bits(policy)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sched_get_priority_max(policy: c_int) -> c_int {
    ret::int32(CSys.sched_get_priority_max(conv::bits(policy)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __sched_get_priority_max(policy: c_int) -> c_int {
    ret::int32(CSys.sched_get_priority_max(conv::bits(policy)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sched_rr_get_interval(pid: c_int, ts: *mut Timespec) -> c_int {
    ret::zero(raw::sched_rr_get_interval(pid, ts))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sched_yield() -> c_int {
    ret::zero(sys_compat::sched_yield(&CSys))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __sched_yield() -> c_int {
    ret::zero(sys_compat::sched_yield(&CSys))
}}

export! { "GLIBC_2.3.4";
pub extern "C" fn sched_setaffinity(pid: c_int, size: size_t, mask: *const c_void) -> c_int {
    // UNSAFE(slice) SAFETY: mask holds size bytes (§24.3).
    ret::zero(unsafe { conv::buf(mask, size) }.and_then(|m| CSys.sched_setaffinity(pid, m)))
}}

export! { "GLIBC_2.3.4";
pub extern "C" fn sched_getaffinity(pid: c_int, size: size_t, mask: *mut c_void) -> c_int {
    // UNSAFE(slice) SAFETY: mask holds size bytes (§24.3).
    ret::zero(unsafe { conv::buf_mut(mask, size) }.and_then(|m| sys_compat::getaffinity(&CSys, pid, m)))
}}

crate::internal_entry! {
/// `sched_setaffinity@GLIBC_2.3.3`: old two-argument ABI (`sizeof(cpu_set_t)` = 128 bytes).
pub extern "C" fn niji_compat_sched_setaffinity(pid: c_int, mask: *const c_void) -> c_int {
    sched_setaffinity(pid, 128, mask)
}}

crate::internal_entry! {
/// `sched_getaffinity@GLIBC_2.3.3`: old two-argument ABI (`sizeof(cpu_set_t)` = 128 bytes).
pub extern "C" fn niji_compat_sched_getaffinity(pid: c_int, mask: *mut c_void) -> c_int {
    sched_getaffinity(pid, 128, mask)
}}

export! { "GLIBC_2.29";
pub extern "C" fn getcpu(cpu: *mut c_uint, node: *mut c_uint) -> c_int {
    ret::zero(getcpu_raw(cpu, node))
}}

fn getcpu_raw(cpu: *mut c_uint, node: *mut c_uint) -> Result<(), Errno> {
    cptr::check_opt_mut(cpu)?;
    cptr::check_opt_mut(node)?;
    let (c, n) = CSys.getcpu()?;
    cptr::write_opt(cpu, c)?;
    cptr::write_opt(node, n)
}

export! { "GLIBC_2.6";
pub extern "C" fn sched_getcpu() -> c_int {
    ret::int(CSys.getcpu().map(|(cpu, _)| i64::from(cpu)))
}}

export! { "GLIBC_2.6";
pub extern "C" fn __sched_cpucount(size: size_t, set: *const c_void) -> c_int {
    // UNSAFE(slice) SAFETY: set holds size bytes (§24.3).
    ret::int(unsafe { conv::buf(set, size) }.map(sys_compat::cpu_count))
}}

export! { "GLIBC_2.7";
pub extern "C" fn __sched_cpualloc(count: size_t) -> *mut c_void {
    s03_memory::malloc(sys_compat::cpu_alloc_size(count))
}}

export! { "GLIBC_2.7";
pub extern "C" fn __sched_cpufree(set: *mut c_void) {
    s03_memory::free(set)
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sysconf(name: c_int) -> c_long {
    ret::sysconf(sys_compat::sysconf(&CSys, &CSys, &process::ProcessAux, name))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __sysconf(name: c_int) -> c_long {
    ret::sysconf(sys_compat::sysconf(&CSys, &CSys, &process::ProcessAux, name))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn pathconf(path: *const c_char, name: c_int) -> c_long {
    // UNSAFE(slice) SAFETY: path is a NUL-terminated string (§24.4).
    ret::sysconf(unsafe { strz::path(path) }.and_then(|p| sys_compat::pathconf(&CSys, sys_compat::Target::Path(p), name)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn fpathconf(fd: c_int, name: c_int) -> c_long {
    ret::sysconf(sys_compat::pathconf(&CSys, sys_compat::Target::Fd(conv::fd(fd)), name))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn confstr(name: c_int, buf: *mut c_char, len: size_t) -> size_t {
    // UNSAFE(slice) SAFETY: buf is NULL or holds len bytes (§24.4).
    ret::size0(unsafe { conv::opt_buf_mut(buf, len) }.and_then(|b| sys_compat::confstr_into(name, b.unwrap_or_default())))
}}

export! { "GLIBC_2.4";
pub extern "C" fn __confstr_chk(name: c_int, buf: *mut c_char, len: size_t, buflen: size_t) -> size_t {
    // UNSAFE(slice) SAFETY: as confstr, after the fortify check.
    ret::size0(unsafe { conv::opt_buf_mut(buf, conv::chk(len, buflen)) }.and_then(|b| sys_compat::confstr_into(name, b.unwrap_or_default())))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn getpagesize() -> c_int {
    ret::int(sys_compat::sysconf(&CSys, &CSys, &process::ProcessAux, 30).map(|v| v.unwrap_or(4096)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __getpagesize() -> c_int {
    ret::int(sys_compat::sysconf(&CSys, &CSys, &process::ProcessAux, 30).map(|v| v.unwrap_or(4096)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn get_nprocs() -> c_int {
    ret::int(Ok(system::nprocs(&CSys)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn get_nprocs_conf() -> c_int {
    ret::int(Ok(system::nprocs_conf(&CSys)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn get_phys_pages() -> c_long {
    ret::sysconf(sys_compat::sysconf(&CSys, &CSys, &process::ProcessAux, 85))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn get_avphys_pages() -> c_long {
    ret::sysconf(sys_compat::sysconf(&CSys, &CSys, &process::ProcessAux, 86))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn getdtablesize() -> c_int {
    ret::int(sys_compat::sysconf(&CSys, &CSys, &process::ProcessAux, 4).map(|v| v.unwrap_or(2_147_483_647)))
}}

/// Whether x86-64 Linux system call `nr` (with second argument `a2`) consumes a sixth kernel
/// argument (the seventh C argument of `syscall(2)`, passed on the caller's stack).
fn syscall_needs_arg6(nr: c_long, a2: c_long) -> bool {
    if nr == 202 {
        // futex(uaddr, op, val, timeout/val2, uaddr2, val3): kernel narrows op to 32-bit int;
        // only ops using val3 take arg6.
        return matches!((a2 & 0xffff_ffff) & !(128 | 256), 4 | 5 | 9 | 10 | 12);
    }
    // mmap, sendto, recvfrom, mbind, pselect6, splice, move_pages, epoll_pwait,
    // process_vm_readv, process_vm_writev, copy_file_range, preadv2, pwritev2,
    // io_pgetevents, io_uring_enter, epoll_pwait2, futex_wait, setxattrat, getxattrat.
    matches!(nr, 9 | 44 | 45 | 237 | 270 | 275 | 279 | 281 | 310 | 311 | 326 | 327 | 328 | 333 | 426 | 441 | 455 | 463 | 464)
}

export! { "NIJI_PRIVATE";
pub extern "C" fn niji_syscall7(nr: c_long, a: c_long, b: c_long, c: c_long, d: c_long, e: c_long, f: c_long) -> c_long {
    ret::long(raw::syscall(nr, [a, b, c, d, e, f]))
}}

// UNSAFE(extern): reads variadic `syscall(2)` arguments from the C adapter's `va_list`.
#[allow(unsafe_code)]
fn syscall_va(nr: c_long, ap: usize) -> Result<c_long, Errno> {
    let ap_ptr = core::ptr::with_exposed_provenance_mut(ap);
    // The first five variadic arguments live in the register save area (%rsi..%r9); only the
    // sixth reads the caller's stack (8(%rsp)), so fetch it only when `nr` uses it.
    // UNSAFE(extern) SAFETY: `ap_ptr` is the live `va_list *` from the C `syscall` adapter; slot 0 is in the register save area.
    let a = unsafe { ffi::niji_va_long(ap_ptr) };
    // UNSAFE(extern) SAFETY: `ap_ptr` is the live `va_list *`; slot 1 is in the register save area.
    let b = unsafe { ffi::niji_va_long(ap_ptr) };
    // UNSAFE(extern) SAFETY: `ap_ptr` is the live `va_list *`; slot 2 is in the register save area.
    let c = unsafe { ffi::niji_va_long(ap_ptr) };
    // UNSAFE(extern) SAFETY: `ap_ptr` is the live `va_list *`; slot 3 is in the register save area.
    let d = unsafe { ffi::niji_va_long(ap_ptr) };
    // UNSAFE(extern) SAFETY: `ap_ptr` is the live `va_list *`; slot 4 is in the register save area.
    let e = unsafe { ffi::niji_va_long(ap_ptr) };
    let f = if syscall_needs_arg6(nr, b) {
        // UNSAFE(extern) SAFETY: `ap_ptr` is the live `va_list *` and `syscall_needs_arg6` verified `nr` takes a 6th argument.
        unsafe { ffi::niji_va_long(ap_ptr) }
    } else {
        0
    };
    raw::syscall(nr, [a, b, c, d, e, f])
}

export! { "NIJI_PRIVATE";
pub extern "C" fn niji_syscall_va(nr: c_long, ap: *mut c_void) -> c_long {
    ret::long(syscall_va(nr, conv::addr(ap)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn gethostid() -> c_long {
    crate::netaddr::gethostid()
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sethostid(id: c_long) -> c_int {
    ret::zero(crate::netaddr::sethostid(id))
}}

/// A register-wide argument of a thin system-call wrapper (an address or an unsigned long, as
/// the kernel reads it).
fn word<T: Into<u64>>(v: T) -> i64 {
    i64::from_ne_bytes(v.into().to_ne_bytes())
}

/// An address argument of a thin system-call wrapper.
fn addr_word<T>(p: *const T) -> i64 {
    i64::from_ne_bytes(conv::addr(p).to_ne_bytes())
}

// ------------------------------------------------------------------------------ §24.5 identity

export! { "GLIBC_2.2.5";
pub extern "C" fn uname(u: *mut Utsname) -> c_int {
    ret::zero(raw::uname(u))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn gethostname(name: *mut c_char, len: size_t) -> c_int {
    // UNSAFE(slice) SAFETY: name holds len writable bytes (§24.5).
    ret::zero(unsafe { conv::buf_mut(name.cast(), len) }.and_then(|b| system::hostname(&CSys, b)))
}}

export! { "GLIBC_2.4";
pub extern "C" fn __gethostname_chk(name: *mut c_char, len: size_t, buflen: size_t) -> c_int {
    // UNSAFE(slice) SAFETY: as gethostname, after the fortify check.
    ret::zero(unsafe { conv::buf_mut(name.cast(), conv::chk(len, buflen)) }.and_then(|b| system::hostname(&CSys, b)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn getdomainname(name: *mut c_char, len: size_t) -> c_int {
    // UNSAFE(slice) SAFETY: name holds len writable bytes (§24.5).
    ret::zero(unsafe { conv::buf_mut(name.cast(), len) }.and_then(|b| system::domainname(&CSys, b)))
}}

export! { "GLIBC_2.4";
pub extern "C" fn __getdomainname_chk(name: *mut c_char, len: size_t, buflen: size_t) -> c_int {
    // UNSAFE(slice) SAFETY: as getdomainname, after the fortify check.
    ret::zero(unsafe { conv::buf_mut(name.cast(), conv::chk(len, buflen)) }.and_then(|b| system::domainname(&CSys, b)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sethostname(name: *const c_char, len: size_t) -> c_int {
    // UNSAFE(slice) SAFETY: name holds len bytes (§24.5).
    ret::zero(unsafe { conv::buf(name.cast(), len) }.and_then(|b| CSys.sethostname(b)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn setdomainname(name: *const c_char, len: size_t) -> c_int {
    // UNSAFE(slice) SAFETY: name holds len bytes (§24.5).
    ret::zero(unsafe { conv::buf(name.cast(), len) }.and_then(|b| CSys.setdomainname(b)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn gnu_get_libc_version() -> *const c_char {
    ret::ptr(sys_compat::LIBC_VERSION.as_ptr().expose_provenance())
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn gnu_get_libc_release() -> *const c_char {
    ret::ptr(sys_compat::LIBC_RELEASE.as_ptr().expose_provenance())
}}

// ------------------------------------------------------------------------------ §24.6 status and control

export! { "GLIBC_2.2.5";
pub extern "C" fn sysinfo(info: *mut Sysinfo) -> c_int {
    // A thin wrapper (§24.6): the kernel writes into the caller's structure and answers a NULL
    // or bad pointer with EFAULT itself, so a tracer sees the call as the caller made it.
    ret::zero(raw::syscall(nr::SYSINFO, [addr_word(info.cast_const()), 0, 0, 0, 0, 0]).map(drop))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn getloadavg(loadavg: *mut f64, nelem: c_int) -> c_int {
    // At most three; none for a count of 0 or less (the reference returns 0 for a negative one).
    let n = usize::try_from(nelem).unwrap_or(0).min(3);
    // UNSAFE(slice) SAFETY: loadavg holds nelem doubles (§24.6); only the first n are written.
    ret::int(unsafe { conv::buf_mut(loadavg.cast(), n.saturating_mul(8)) }.and_then(|out| {
        let mut v = [0f64; 3];
        let got = system::loadavg(&CSys, v.get_mut(..n).unwrap_or(&mut []))?;
        for (d, x) in out.as_chunks_mut::<8>().0.iter_mut().zip(v.iter()).take(got) {
            d.copy_from_slice(&x.to_ne_bytes());
        }
        Ok(i64::try_from(got).unwrap_or(0))
    }))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn reboot(howto: c_int) -> c_int {
    // The kernel's magic numbers (⚑ KERN, reboot(2)).
    ret::zero(CSys.reboot(0xfee1_dead, 672_274_793, conv::bits(howto), None))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn klogctl(kind: c_int, buf: *mut c_char, len: c_int) -> c_int {
    // A thin wrapper (§24.6): the kernel checks the buffer for the actions that use it.
    ret::int(raw::syscall(nr::SYSLOG, [i64::from(kind), addr_word(buf.cast_const()), i64::from(len), 0, 0, 0]))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn acct(path: *const c_char) -> c_int {
    // UNSAFE(slice) SAFETY: path is NULL or a NUL-terminated string (§24.6).
    ret::zero(unsafe { strz::opt_path(path) }.and_then(|p| CSys.acct(p)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn quotactl(cmd: c_int, special: *const c_char, id: c_int, addr: *mut c_char) -> c_int {
    // A thin wrapper (§24.6): what `addr` names depends on the command; the kernel checks it.
    ret::zero(raw::syscall(nr::QUOTACTL, [i64::from(cmd), addr_word(special), i64::from(id), addr_word(addr.cast_const()), 0, 0]).map(drop))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn ioperm(from: c_ulong, num: c_ulong, turn_on: c_int) -> c_int {
    ret::zero(CSys.ioperm(from, num, turn_on != 0))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn iopl(level: c_int) -> c_int {
    ret::zero(CSys.iopl(conv::bits(level)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn vhangup() -> c_int {
    ret::zero(CSys.vhangup())
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn capget(hdr: *mut c_void, data: *mut c_void) -> c_int {
    // A thin wrapper (§24.6): the header's version says how much data the kernel uses.
    ret::zero(raw::syscall(nr::CAPGET, [addr_word(hdr.cast_const()), addr_word(data.cast_const()), 0, 0, 0, 0]).map(drop))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn capset(hdr: *mut c_void, data: *const c_void) -> c_int {
    ret::zero(raw::syscall(nr::CAPSET, [addr_word(hdr.cast_const()), addr_word(data), 0, 0, 0, 0]).map(drop))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn init_module(image: *mut c_void, len: c_ulong, params: *const c_char) -> c_int {
    ret::zero(raw::syscall(nr::INIT_MODULE, [addr_word(image.cast_const()), word(len), addr_word(params), 0, 0, 0]).map(drop))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn delete_module(name: *const c_char, flags: c_uint) -> c_int {
    ret::zero(raw::syscall(nr::DELETE_MODULE, [addr_word(name), i64::from(flags), 0, 0, 0, 0]).map(drop))
}}

// The removed module and NFS-server calls and `uselib` (§24.6): compat-only names
// (`name@GLIBC_2.2.5`, exported as `niji_compat_<name>` behind the generated `.symver` stubs of
// `csys/src/machine/compat_aliases.S`). Each still makes its system call, as the
// reference's do (a probe that made those numbers fail with a marker errno saw the marker); a
// current kernel answers `ENOSYS` (spec/behaviour/compat.md). `uselib` works where the kernel keeps
// CONFIG_USELIB.
crate::internal_entry! {
/// `create_module@GLIBC_2.2.5`: the kernel's address, or `(caddr_t)-1` with `errno`.
pub extern "C" fn niji_compat_create_module(name: *const c_char, size: size_t) -> *mut c_char {
    ret::addr_or_neg1(raw::syscall(nr::CREATE_MODULE, [addr_word(name), i64::from_ne_bytes(size.to_ne_bytes()), 0, 0, 0, 0]).map(|a| usize::from_ne_bytes(a.to_ne_bytes())))
}}

crate::internal_entry! {
/// Removed Linux 2.4 module-table syscall stub returning ENOSYS.
pub extern "C" fn niji_compat_get_kernel_syms(table: *mut c_void) -> c_int {
    ret::int(raw::syscall(nr::GET_KERNEL_SYMS, [addr_word(table.cast_const()), 0, 0, 0, 0, 0]))
}}

crate::internal_entry! {
/// `query_module@GLIBC_2.2.5`.
pub extern "C" fn niji_compat_query_module(name: *const c_char, which: c_int, buf: *mut c_void, bufsize: size_t, out: *mut size_t) -> c_int {
    ret::int(raw::syscall(nr::QUERY_MODULE, [addr_word(name), i64::from(which), addr_word(buf.cast_const()), i64::from_ne_bytes(bufsize.to_ne_bytes()), addr_word(out.cast_const()), 0]))
}}

crate::internal_entry! {
/// `nfsservctl@GLIBC_2.2.5` (a `long` result: the reference returns all 64 bits of -1).
pub extern "C" fn niji_compat_nfsservctl(cmd: c_int, arg: *mut c_void, res: *mut c_void) -> c_long {
    ret::off(raw::syscall(nr::NFSSERVCTL, [i64::from(cmd), addr_word(arg.cast_const()), addr_word(res.cast_const()), 0, 0, 0]).map(|v| u64::from_ne_bytes(v.to_ne_bytes())))
}}

crate::internal_entry! {
/// `uselib@GLIBC_2.2.5`.
pub extern "C" fn niji_compat_uselib(library: *const c_char) -> c_int {
    ret::zero(raw::syscall(nr::USELIB, [addr_word(library), 0, 0, 0, 0, 0]).map(drop))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn modify_ldt(func: c_int, ptr: *mut c_void, bytecount: c_ulong) -> c_int {
    // A thin wrapper (§24.6): reads fill `ptr`, writes read one descriptor from it. The kernel
    // returns a 32-bit `int` zero-extended to the register (observed on 6.8 and 5.10: -ENOSYS
    // arrives as 4294967258), so the low 32 bits are the result: a negative one is -1 with
    // `errno` (modify_ldt(2)), where the reference returns it as is with `errno` untouched.
    ret::int(raw::syscall(nr::MODIFY_LDT, [i64::from(func), addr_word(ptr.cast_const()), word(bytecount), 0, 0, 0]).and_then(|v| {
        let v = i32::from_ne_bytes(u32::try_from(v & 0xffff_ffff).unwrap_or(0).to_ne_bytes());
        match v {
            -4095..=-1 => Err(Errno::new(v.saturating_neg()).unwrap_or(Errno::EINVAL)),
            v => Ok(i64::from(v)),
        }
    }))
}}

#[cfg(test)]
mod tests {
    use super::syscall_needs_arg6;

    // s24_6_c_5 (no spec clause for stack-frame boundary): only 6-argument x86-64 Linux syscalls
    // request the seventh C argument from the caller's stack.
    #[test]
    fn syscall_arg6_classification() {
        assert!(!syscall_needs_arg6(39, 0)); // getpid
        assert!(!syscall_needs_arg6(3, 0)); // close
        assert!(!syscall_needs_arg6(202, 0)); // futex FUTEX_WAIT
        assert!(!syscall_needs_arg6(202, 1 | 128)); // futex FUTEX_WAKE_PRIVATE
        assert!(!syscall_needs_arg6(100_000, 0)); // unknown -> ENOSYS
        assert!(syscall_needs_arg6(9, 0)); // mmap
        assert!(syscall_needs_arg6(44, 0)); // sendto
        assert!(syscall_needs_arg6(45, 0)); // recvfrom
        assert!(syscall_needs_arg6(202, 9 | 128)); // futex FUTEX_WAIT_BITSET_PRIVATE
        assert!(syscall_needs_arg6(202, i64::from_ne_bytes(0xdead_beef_0000_0009u64.to_ne_bytes()))); // futex FUTEX_WAIT_BITSET with non-zero upper 32 bits
        assert!(syscall_needs_arg6(202, i64::from_ne_bytes(0xdead_beef_0000_0089u64.to_ne_bytes()))); // futex FUTEX_WAIT_BITSET_PRIVATE with non-zero upper 32 bits
        assert!(!syscall_needs_arg6(202, i64::from_ne_bytes(0xdead_beef_0000_0000u64.to_ne_bytes()))); // futex FUTEX_WAIT with non-zero upper 32 bits
        assert!(syscall_needs_arg6(281, 0)); // epoll_pwait
        assert!(syscall_needs_arg6(426, 0)); // io_uring_enter
    }
}
