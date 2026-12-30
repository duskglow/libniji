//! Kernel POD arrays, fcntl, IPC, mount, socket, and descriptor conversions.

use core::ffi::{c_int, c_void};

use niji_kernel::errno::{Errno, KResult};
use niji_kernel::fd::Fd;

use super::{buf, buf_mut, fd};

/// Kernel structures a C array of which may be viewed in place: plain data whose every bit
/// pattern is a value, with the C layout (`niji_kernel::uapi`, Appendix C).
pub(crate) trait CPod {}
impl CPod for niji_kernel::uapi::PollFd {}
impl CPod for niji_kernel::uapi::EpollEvent {}
impl CPod for niji_kernel::mem::RemoteIoVec {}
impl CPod for niji_kernel::mem::IoVec<'_> {}
impl CPod for niji_kernel::mem::IoVecMut<'_> {}
impl CPod for niji_kernel::uapi::Sembuf {}
impl CPod for niji_kernel::uapi::MqAttr {}
impl CPod for u16 {}
impl CPod for u32 {}
impl CPod for niji_kernel::mem::MMsgHdr<'_> {}
impl CPod for niji_kernel::mem::MMsgHdrMut<'_> {}
impl CPod for niji_abi::layout::struct_passwd {}
impl CPod for niji_abi::layout::struct_group {}
impl CPod for niji_abi::layout::struct_spwd {}
impl CPod for niji_abi::layout::struct_sgrp {}
impl CPod for niji_abi::layout::struct_utmp {}
impl CPod for niji_abi::layout::struct_hostent {}
impl CPod for niji_abi::layout::struct_netent {}
impl CPod for niji_abi::layout::struct_servent {}
impl CPod for niji_abi::layout::struct_protoent {}
impl CPod for niji_abi::layout::struct_rpcent {}
impl CPod for niji_abi::layout::struct_aliasent {}
impl CPod for niji_abi::layout::struct_addrinfo {}
impl CPod for niji_abi::layout::struct_mntent {}
impl CPod for niji_abi::layout::struct_fstab {}
impl CPod for u8 {}

/// `n` elements of a C array of kernel structures (negative `n` is `EINVAL`).
///
/// # Safety
/// `p` is NULL with `n == 0`, or points to `n` readable elements not written for the returned
/// lifetime. For `IoVec`, each element describes memory readable for that lifetime.
// UNSAFE(slice): a C array of kernel structures becomes a slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn array<'a, T: CPod>(p: *const c_void, n: i64) -> KResult<&'a [T]> {
    let n = usize::try_from(n).map_err(|_| Errno::EINVAL)?;
    if n == 0 {
        return Ok(&[]);
    }
    if p.is_null() || n.checked_mul(size_of::<T>()).is_none_or(|b| isize::try_from(b).is_err()) || !p.cast::<T>().is_aligned() {
        return Err(Errno::EFAULT);
    }
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: non-NULL, aligned, size checked; validity is the caller's contract.
    unsafe {
        Ok(core::slice::from_raw_parts(p.cast::<T>(), n))
    }
}

/// As [`array`], writable (`poll`'s `revents`, `epoll_wait`'s events, `readv`'s buffers).
///
/// # Safety
/// As for [`array`], and the elements (and for `IoVecMut`, the memory each describes) are
/// writable and referenced by nothing else.
// UNSAFE(slice): a writable C array of kernel structures becomes a slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn array_mut<'a, T: CPod>(p: *mut c_void, n: i64) -> KResult<&'a mut [T]> {
    let n = usize::try_from(n).map_err(|_| Errno::EINVAL)?;
    if n == 0 {
        return Ok(&mut []);
    }
    if p.is_null() || n.checked_mul(size_of::<T>()).is_none_or(|b| isize::try_from(b).is_err()) || !p.cast::<T>().is_aligned() {
        return Err(Errno::EFAULT);
    }
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: as above, and exclusive per the contract.
    unsafe {
        Ok(core::slice::from_raw_parts_mut(p.cast::<T>(), n))
    }
}

/// The `iovec` count of the vector calls: at most `IOV_MAX` (1024), else `EINVAL` (§11.3).
pub(crate) fn iovcnt(n: c_int) -> i64 {
    if (0..=1024).contains(&n) { i64::from(n) } else { -1 }
}

/// `p` as `&'a mut T` when non-NULL and aligned for `T`, else `None`.
///
/// # Safety
/// When non-NULL and aligned, `p` points to a writable `T` not otherwise referenced for `'a`.
// UNSAFE(slice): converts a validated C pointer into a mutable reference.
#[allow(unsafe_code)]
#[inline(always)]
unsafe fn aligned_mut<'a, T>(p: *mut u8) -> Option<&'a mut T> {
    let q = p.cast::<T>();
    if !q.is_aligned() {
        return None;
    }
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: aligned (checked); `as_mut` checks NULL; validity is the caller's contract.
    unsafe {
        q.as_mut()
    }
}

/// `fcntl`'s third argument, typed by the command (T7): an integer (the low 32 bits for the
/// commands that take an `int`), or a pointer to the command's structure.
///
/// # Safety
/// For a pointer command, `arg` is NULL or the address of that command's structure, writable
/// and referenced by nothing else (the contract of `fcntl`, §11.5).
// UNSAFE(slice): a pointer argument becomes a reference to its structure.
#[allow(unsafe_code)]
pub(crate) unsafe fn fcntl_arg<'a>(cmd: c_int, arg: usize) -> niji_legacy::io_compat::FcntlArg<'a> {
    use niji_legacy::io_compat::{FcntlArg, FcntlKind};
    let p = core::ptr::with_exposed_provenance_mut::<u8>(arg);
    match niji_legacy::io_compat::fcntl_kind(cmd) {
        // An `int` argument arrives in a 64-bit register whose upper half is unspecified.
        FcntlKind::Int(c) => FcntlArg::Int(c, i64::from(i32::from_ne_bytes(u32::try_from(arg & 0xffff_ffff).unwrap_or(0).to_ne_bytes()))),
        // UNSAFE(slice): the command's `struct flock`.
        #[allow(unsafe_code)]
        // SAFETY: the caller's contract; `aligned_mut` checks alignment and NULL.
        FcntlKind::Lock(c) => FcntlArg::Lock(c, unsafe { aligned_mut::<niji_kernel::uapi::Flock>(p) }),
        // UNSAFE(slice): the command's `struct f_owner_ex`.
        #[allow(unsafe_code)]
        // SAFETY: as above.
        FcntlKind::OwnerEx(set) => FcntlArg::OwnerEx(set, unsafe { aligned_mut::<niji_kernel::uapi::FOwnerEx>(p) }),
        // UNSAFE(slice): the command's `uint64_t`.
        #[allow(unsafe_code)]
        // SAFETY: as above.
        FcntlKind::Hint(c) => FcntlArg::Hint(c, unsafe { aligned_mut::<u64>(p) }),
        FcntlKind::Unknown => FcntlArg::Unknown,
    }
}

/// A `sigset_t` argument as the kernel's 64-bit mask (D-20.3: bits beyond 64 are ignored), with
/// the library's internal signal (32, D-20.1) never blocked.
pub(crate) fn sigmask(set: Option<&niji_abi::layout::sigset_t>) -> Option<niji_kernel::uapi::SigSet> {
    set.map(|s| niji_kernel::uapi::SigSet(s.__val[0] & !(1u64 << 31)))
}

/// `__open_2`/`__openat_2`: `O_CREAT` or `O_TMPFILE` without a mode is a program bug, which
/// glibc reports with a fortify message and an abort (§11.1).
pub(crate) fn open_without_mode(flags: c_int) -> c_int {
    if niji_legacy::io_compat::needs_mode(flags) {
        crate::process::fortify_fail(b"invalid open call: O_CREAT or O_TMPFILE without mode")
    }
    flags
}

/// A fortified element count: `n` elements of `size` bytes must fit in `bytes` (`__poll_chk`).
pub(crate) fn chk_elems(n: u64, bytes: usize, size: usize) -> u64 {
    match bytes.checked_div(size) {
        Some(room) if u64::try_from(room).is_ok_and(|r| n <= r) => n,
        _ => crate::ret::chk_fail(),
    }
}

/// The result vector of `mincore`: one byte per page of `len` bytes.
///
/// # Safety
/// `vec` holds `ceil(len / page)` writable bytes (the contract of `mincore`, §11.10).
// UNSAFE(slice): the caller's result vector becomes a slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn mincore_vec<'a>(vec: *mut u8, len: usize) -> KResult<&'a mut [u8]> {
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    unsafe { buf_mut(vec.cast(), len.div_ceil(4096)) }
}

/// A C `int` of flags or a command as the kernel's unsigned value (the same bits).
pub(crate) fn bits(n: c_int) -> u32 {
    u32::from_ne_bytes(n.to_ne_bytes())
}

/// A C `nfds_t`/`unsigned long` count for [`array`] (saturated; `array` rejects what cannot be
/// a size).
pub(crate) fn count_ul(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// The advice of `process_madvise`, typed (`EINVAL` for advice the call does not take).
pub(crate) fn remote_advice(advice: c_int) -> KResult<niji_kernel::ops::RemoteAdvice> {
    niji_kernel::ops::RemoteAdvice::from_code(bits(advice)).ok_or(Errno::EINVAL)
}

/// A `socklen_t` length as a byte count.
pub(crate) fn len32(n: u32) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// A `size_t` count for [`array`] (saturated, as [`count_ul`]).
pub(crate) fn count_sz(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// A C `unsigned long` of flags as the kernel's 32-bit value (`process_vm_readv`).
pub(crate) fn flags_ul(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

// ------------------------------------------------------------------------------ §13, §25

/// A C structure pointer as a reference, `EFAULT` for NULL or misaligned.
///
/// # Safety
/// `p` is NULL or points to a `T`, writable and referenced by nothing else for `'a`.
// UNSAFE(slice): the caller's structure becomes a reference.
#[allow(unsafe_code)]
unsafe fn object_mut<'a, T>(p: *mut c_void) -> KResult<&'a mut T> {
    if !p.cast::<T>().is_aligned() {
        return Err(Errno::EFAULT);
    }
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: aligned (checked); `as_mut` checks NULL; validity is the caller's contract.
    unsafe { p.cast::<T>().as_mut() }.ok_or(Errno::EFAULT)
}

/// A `msgctl`/`shmctl` argument in the shape its command uses (`ipc_compat::*_shape`; an
/// unknown command is `EINVAL`).
///
/// # Safety
/// `p` is what the command takes: ignored, NULL, or the caller's structure of the planned
/// type or size, writable and referenced by nothing else (the contract of `*ctl`, §25.2).
// UNSAFE(slice): a structure pointer becomes a reference or a byte slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn ipc_ctl_arg<'a, T>(shape: Option<niji_legacy::ipc_compat::CtlShape>, p: *mut c_void) -> KResult<niji_legacy::ipc_compat::CtlArg<'a, T>> {
    use niji_legacy::ipc_compat::{CtlArg, CtlShape};
    match shape.ok_or(Errno::EINVAL)? {
        // UNSAFE(slice): the command's structure.
        #[allow(unsafe_code)]
        // SAFETY: the caller's contract.
        CtlShape::Ds => unsafe { object_mut::<T>(p) }.map(CtlArg::Ds),
        // UNSAFE(slice): the command's smaller statistics structure.
        #[allow(unsafe_code)]
        // SAFETY: the caller's contract.
        CtlShape::Info(n) => unsafe { buf_mut(p, n) }.map(CtlArg::Info),
        CtlShape::None | CtlShape::Val | CtlShape::Values => Ok(CtlArg::None),
    }
}

/// `semctl`'s `union semun` in the shape its command uses (`ipc_compat::sem_shape`). The
/// `GETALL`/`SETALL` array has one entry per semaphore, counted by `nsems` when needed.
///
/// # Safety
/// `arg` is what the command takes: an `int`, or the address of the caller's `semid_ds`,
/// `seminfo` or `unsigned short` array, writable and referenced by nothing else (§25.2).
// UNSAFE(slice): the union's pointer members become references or slices.
#[allow(unsafe_code)]
pub(crate) unsafe fn semctl_arg<'a>(cmd: c_int, arg: usize, nsems: impl FnOnce() -> KResult<usize>) -> KResult<niji_legacy::ipc_compat::SemArg<'a>> {
    use niji_legacy::ipc_compat::{sem_shape, CtlShape, SemArg};
    let p = core::ptr::with_exposed_provenance_mut::<c_void>(arg);
    match sem_shape(cmd).ok_or(Errno::EINVAL)? {
        CtlShape::None => Ok(SemArg::None),
        // An `int` member arrives in a 64-bit register whose upper half is unspecified.
        CtlShape::Val => Ok(SemArg::Val(i32::from_ne_bytes(u32::try_from(arg & 0xffff_ffff).unwrap_or(0).to_ne_bytes()))),
        // UNSAFE(slice): `buf`.
        #[allow(unsafe_code)]
        // SAFETY: the caller's contract.
        CtlShape::Ds => unsafe { object_mut(p) }.map(SemArg::Ds),
        // UNSAFE(slice): `__buf`.
        #[allow(unsafe_code)]
        // SAFETY: the caller's contract.
        CtlShape::Info(n) => unsafe { buf_mut(p, n) }.map(SemArg::Info),
        // UNSAFE(slice): `array`, one entry per semaphore.
        #[allow(unsafe_code)]
        // SAFETY: the caller's contract.
        CtlShape::Values => unsafe { array_mut::<u16>(p, count_sz(nsems()?)) }.map(SemArg::Values),
    }
}

/// `fsconfig`'s value, typed by the command: a string (`SET_STRING`, `SET_PATH`,
/// `SET_PATH_EMPTY`), `aux` bytes (`SET_BINARY`), or none.
///
/// # Safety
/// `value` is what the command takes: NULL, a NUL-terminated string, or `aux` readable bytes.
// UNSAFE(slice): the value pointer becomes a string or a byte slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn fs_value<'a>(cmd: niji_kernel::ops::FsconfigCmd, value: *const c_void, aux: c_int) -> KResult<niji_kernel::sys::FsValue<'a>> {
    use niji_kernel::ops::FsconfigCmd as C;
    use niji_kernel::sys::FsValue;
    match cmd {
        // UNSAFE(slice): a string value.
        #[allow(unsafe_code)]
        // SAFETY: the caller's contract.
        C::SetString | C::SetPath | C::SetPathEmpty => unsafe { crate::strz::path(value.cast()) }.map(FsValue::Str),
        // UNSAFE(slice): a binary value of `aux` bytes.
        #[allow(unsafe_code)]
        // SAFETY: the caller's contract.
        C::SetBinary => unsafe { buf(value, usize::try_from(aux).map_err(|_| Errno::EINVAL)?) }.map(FsValue::Binary),
        _ => Ok(FsValue::None),
    }
}

/// `fsconfig`'s command, typed.
pub(crate) fn fsconfig_cmd(cmd: u32) -> KResult<niji_kernel::ops::FsconfigCmd> {
    niji_kernel::ops::FsconfigCmd::from_code(cmd).ok_or(Errno::EINVAL)
}

/// `mount_setattr`'s attribute structure of `size` bytes: at least the first version (32
/// bytes); a longer one is accepted when the bytes this ABI does not know are zero (`E2BIG`
/// otherwise), as the kernel's extensible-structure rule.
///
/// # Safety
/// `p` points to `size` readable bytes.
// UNSAFE(slice): the caller's structure becomes a reference.
#[allow(unsafe_code)]
pub(crate) unsafe fn mount_attr<'a>(p: *const c_void, size: usize) -> KResult<&'a niji_kernel::uapi::MountAttr> {
    const V0: usize = size_of::<niji_kernel::uapi::MountAttr>();
    if size < V0 {
        return Err(Errno::EINVAL);
    }
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    let bytes = unsafe { buf(p, size) }?;
    if bytes.get(V0..).is_some_and(|tail| tail.iter().any(|&b| b != 0)) {
        return Err(Errno::E2BIG);
    }
    if !p.cast::<niji_kernel::uapi::MountAttr>().is_aligned() {
        return Err(Errno::EFAULT);
    }
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: non-NULL (`buf` checked), aligned, at least V0 readable bytes.
    Ok(unsafe { &*p.cast::<niji_kernel::uapi::MountAttr>() })
}

/// A message buffer (`struct msgbuf`: `long mtype` then `n` text bytes), read-only.
///
/// # Safety
/// `p` points to `8 + n` readable bytes.
// UNSAFE(slice): the caller's message becomes a slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn msg<'a>(p: *const c_void, n: usize) -> KResult<&'a [u8]> {
    let len = niji_legacy::ipc_compat::msg_bytes(n)?;
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    unsafe { buf(p, len) }
}

/// As [`msg`], writable (`msgrcv`).
///
/// # Safety
/// `p` points to `8 + n` writable bytes referenced by nothing else.
// UNSAFE(slice): the caller's message buffer becomes a slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn msg_mut<'a>(p: *mut c_void, n: usize) -> KResult<&'a mut [u8]> {
    let len = niji_legacy::ipc_compat::msg_bytes(n)?;
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    unsafe { buf_mut(p, len) }
}

// ------------------------------------------------------------------------------ §15

/// A `socklen_t` as a byte count. The kernel treats it as an `int`: beyond `INT_MAX` is
/// `EINVAL`.
fn socklen(n: u32) -> KResult<usize> {
    i32::try_from(n).ok().and_then(|v| usize::try_from(v).ok()).ok_or(Errno::EINVAL)
}

/// A socket address (or an option value) of `len` bytes.
///
/// # Safety
/// `p` points to `len` readable bytes (or is NULL with `len` 0).
// UNSAFE(slice): the caller's address becomes a slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn sockaddr<'a>(p: *const c_void, len: u32) -> KResult<&'a [u8]> {
    let n = socklen(len)?;
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    unsafe { buf(p, n) }
}

/// As [`sockaddr`], with NULL meaning none (`sendto` on a connected socket).
///
/// # Safety
/// As for [`sockaddr`] when `p` is not NULL.
// UNSAFE(slice): the caller's address becomes a slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn opt_sockaddr<'a>(p: *const c_void, len: u32) -> KResult<Option<&'a [u8]>> {
    if p.is_null() {
        return Ok(None);
    }
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    unsafe { sockaddr(p, len) }.map(Some)
}

/// A result buffer with its in-out `socklen_t` (`accept`, `recvfrom`): `*len` bytes at `p`.
/// NULL `p` means no result wanted; a buffer without a length cell is `EFAULT`.
///
/// # Safety
/// `p` is NULL or points to `*len` writable bytes referenced by nothing else.
// UNSAFE(slice): the caller's result buffer becomes a slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn addr_out<'a>(p: *mut c_void, len: Option<&'a mut u32>) -> KResult<Option<niji_legacy::net_compat::AddrOut<'a>>> {
    if p.is_null() {
        return Ok(None);
    }
    let len = len.ok_or(Errno::EFAULT)?;
    let n = socklen(*len)?;
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    let b = unsafe { buf_mut(p, n) }?;
    Ok(Some(niji_legacy::net_compat::AddrOut { buf: b, len }))
}

/// The result buffer of `getsockname`/`getpeername`: `*len` bytes at `p`, where NULL with
/// `*len` 0 is an empty buffer (a length query), as the kernel treats it. A missing length cell
/// or NULL with room claimed is `EFAULT`, a length beyond `INT_MAX` `EINVAL`.
///
/// # Safety
/// `p` is NULL or points to `*len` writable bytes referenced by nothing else.
// UNSAFE(slice): the caller's result buffer becomes a slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn name_out<'a>(p: *mut c_void, len: Option<&'a mut u32>) -> KResult<niji_legacy::net_compat::AddrOut<'a>> {
    let len = len.ok_or(Errno::EFAULT)?;
    let n = socklen(*len)?;
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract; `buf_mut` refuses NULL with n > 0.
    let b = unsafe { buf_mut(p, n) }?;
    Ok(niji_legacy::net_compat::AddrOut { buf: b, len })
}

/// A C `struct msghdr` for sending, viewed in place: its layout is the kernel's, and the
/// kernel reads the buffers it names (validating their addresses itself).
///
/// # Safety
/// `p` points to a `struct msghdr` whose name, iovec array, buffers and control data are
/// readable for `'a` (the contract of `sendmsg`, §15.2).
// UNSAFE(slice): the caller's message header becomes a reference.
#[allow(unsafe_code)]
pub(crate) unsafe fn msghdr<'a>(p: *const c_void) -> KResult<&'a niji_kernel::mem::MsgHdr<'a>> {
    if !p.cast::<niji_kernel::mem::MsgHdr<'_>>().is_aligned() {
        return Err(Errno::EFAULT);
    }
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: aligned (checked); `as_ref` checks NULL; the contents are the caller's contract.
    unsafe { p.cast::<niji_kernel::mem::MsgHdr<'a>>().as_ref() }.ok_or(Errno::EFAULT)
}

/// A C `struct msghdr` for receiving, viewed in place: the kernel writes the buffers it names
/// and the length and flag fields.
///
/// # Safety
/// `p` points to a writable `struct msghdr` whose name, buffers and control data are
/// writable and referenced by nothing else for `'a` (the contract of `recvmsg`, §15.2).
// UNSAFE(slice): the caller's message header becomes a reference.
#[allow(unsafe_code)]
pub(crate) unsafe fn msghdr_mut<'a>(p: *mut c_void) -> KResult<&'a mut niji_kernel::mem::MsgHdrMut<'a>> {
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    unsafe { object_mut(p) }
}

/// `__cmsg_nxthdr`'s operands: the message's control buffer and the offset of `cmsg` in it
/// (`None` when `cmsg` is not inside it; the walk then ends).
///
/// # Safety
/// `mhdr` points to a `struct msghdr` whose control buffer is readable, and `cmsg` is a
/// header obtained from it (the contract of `CMSG_NXTHDR`, §15.2).
// UNSAFE(slice): the caller's control buffer becomes a slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn cmsg_area<'a>(mhdr: *const c_void, cmsg: *const c_void) -> Option<(&'a [u8], usize)> {
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    let (control, len) = unsafe { msghdr(mhdr) }.ok()?.control_area();
    let off = cmsg.addr().checked_sub(control).filter(|&o| o < len)?;
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract: `len` readable bytes at `control`.
    let area = unsafe { buf(core::ptr::with_exposed_provenance(control), len) }.ok()?;
    Some((area, off))
}

// ------------------------------------------------------------------------------ §17

/// `__getgroups_chk`'s count: `size` entries of `gid_t` must fit in `listlen` bytes, else the
/// fortify failure (a negative size too: glibc multiplies it as a `size_t`).
pub(crate) fn groups_chk(size: c_int, listlen: usize) -> i64 {
    // A negative size names no array: it is `getgroups`' `EINVAL`, not an overflow (matches
    // glibc: -1 -> `EINVAL`).
    let Ok(n) = u64::try_from(size) else { return i64::from(size) };
    i64::try_from(chk_elems(n, listlen, 4)).unwrap_or(-1)
}

/// A descriptor argument that must name an open file (`futimens`, `futimes`): a negative number
/// is `EBADF` (POSIX), never `AT_FDCWD`'s meaning in the system call beneath.
pub(crate) fn file_fd(fd: c_int) -> KResult<Fd> {
    if fd < 0 { Err(Errno::EBADF) } else { Ok(Fd::new(fd)) }
}

// ------------------------------------------------------------------------------ §20

/// A descriptor argument where -1 asks for a new one (`signalfd`).
pub(crate) fn opt_fd(n: c_int) -> Option<Fd> {
    (n != -1).then(|| Fd::new(n))
}
