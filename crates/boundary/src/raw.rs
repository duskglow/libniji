//! Kernel operations on addresses that safe code does not own (decision D-X.9).
//!
//! These are the operations `niji_kernel::Sys` deliberately leaves out: forking without
//! the runtime's cooperation, installing a handler function, exiting one thread. Their
//! soundness depends on a contract no type can express, so the module is **crate-private**:
//! only the POSIX layer (on behalf of a C caller, whose contract it is) and the fixed
//! sequences in `selftest` reach it. Safe library code cannot.

#![allow(dead_code)] // most callers arrive with the POSIX exports (phases 5, 18, 20)
#![allow(clippy::as_conversions)] // register-width reinterpretation is the kernel ABI (⚑ KERN)

use core::ptr;

use niji_kernel::errno::{Errno, KResult};
use niji_kernel::uapi::{CloneArgs, KSigAction, SigSet, CLONE_PIDFD, SA_RESTORER, SIGCHLD};

use crate::ffi;
use crate::ffi_sys::*;

/// A handler as the kernel calls it with `SA_SIGINFO` clear.
pub(crate) type Handler = extern "C" fn(i32);

/// `rt_sigaction` installing `handler` with the boundary's restorer; returns the previous
/// action. Contract: `handler` is async-signal-safe for the state it touches.
pub(crate) fn install_handler(sig: i32, handler: Handler, flags: u64, mask: SigSet) -> KResult<KSigAction> {
    let new = KSigAction { handler: handler as usize, flags: flags | SA_RESTORER, restorer: crate::sys::restorer_addr(), mask };
    restore_action(sig, &new)
}

/// `rt_sigaction` with a complete action (for example one saved earlier); returns the
/// previous action. Contract: `action.handler` is `SIG_DFL`, `SIG_IGN` or a valid handler.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn restore_action(sig: i32, action: &KSigAction) -> KResult<KSigAction> {
    let mut old = KSigAction::default();
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `rt_sigaction(2)`.
        unsafe { niji_sys_rt_sigaction(i64::from(sig), ptr::from_ref(action).cast(), ptr::from_mut(&mut old).cast(), 8) };
    Errno::decode(rc).map(|_| old)
}

/// `clone(SIGCHLD)`: fork without `atfork` handlers. Returns the child's PID in the parent
/// and 0 in the child. Contract: the child is single-threaded and must not take locks
/// another thread may have held (no allocation), and must end with `exit_group`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn fork() -> KResult<i32> {
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `clone(2)`.
        unsafe { niji_sys_clone(i64::from(SIGCHLD), 0, ptr::null_mut(), ptr::null_mut(), 0) };
    Errno::decode(rc).map(|v| v as i32)
}

/// `clone3(CLONE_PIDFD, exit_signal = SIGCHLD)`: like [`fork`], also returning a pidfd in
/// the parent (`(pid, pidfd)`; `(0, -1)` in the child). Same contract.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn fork_pidfd() -> KResult<(i32, i32)> {
    let mut pidfd = -1i32;
    let args = CloneArgs {
        flags: CLONE_PIDFD,
        pidfd: ptr::from_mut(&mut pidfd).expose_provenance() as u64,
        exit_signal: SIGCHLD as u64,
        ..CloneArgs::default()
    };
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `clone3(2)`.
        unsafe { niji_sys_clone3(ptr::from_ref(&args).cast_mut().cast(), size_of::<CloneArgs>() as i64) };
    Errno::decode(rc).map(|v| (v as i32, if v == 0 { -1 } else { pidfd }))
}

/// The two sides of [`spawn_clone`].
pub(crate) enum Spawned {
    /// In the parent: the child's PID and, when asked for, its pidfd (-1 otherwise).
    Parent(i32, i32),
    /// In the child; `true` when its caught signals are already at their default action.
    Child(bool),
}

/// Create a spawn child (spec §18.4, D-18.3): `clone3(CLONE_VFORK | CLONE_CLEAR_SIGHAND)` with
/// `SIGCHLD` as exit signal, `CLONE_PIDFD` with `pidfd`, `CLONE_INTO_CGROUP` with `cgroup`.
/// The child has its own copy-on-write memory (no `CLONE_VM`; the copy-on-write fallback of D-18.3); the caller
/// is suspended until the child executes a program or exits. Where `clone3` is refused
/// (`ENOSYS`, as some sandboxes do), `clone(CLONE_VFORK)`, which cannot place the child in a
/// cgroup (the `ENOSYS` stands then). Contract: as for [`fork`]; the child ends with `execve`
/// or `exit_group`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn spawn_clone(pidfd: bool, cgroup: Option<i32>) -> KResult<Spawned> {
    use niji_kernel::uapi::{CLONE_CLEAR_SIGHAND, CLONE_INTO_CGROUP, CLONE_VFORK};
    let mut fd = -1i32;
    let fd_addr = ptr::from_mut(&mut fd).expose_provenance() as u64;
    let mut flags = CLONE_VFORK | CLONE_CLEAR_SIGHAND;
    if pidfd {
        flags |= CLONE_PIDFD;
    }
    if cgroup.is_some() {
        flags |= CLONE_INTO_CGROUP;
    }
    let args = CloneArgs {
        flags,
        pidfd: if pidfd { fd_addr } else { 0 },
        exit_signal: SIGCHLD as u64,
        cgroup: cgroup.map_or(0, |c| u64::from(c as u32)),
        ..CloneArgs::default()
    };
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `clone3(2)`.
        unsafe { niji_sys_clone3(ptr::from_ref(&args).cast_mut().cast(), size_of::<CloneArgs>() as i64) };
    let (v, cleared) = match Errno::decode(rc) {
        Err(Errno::ENOSYS) if cgroup.is_none() => {
            let flags = (CLONE_VFORK | if pidfd { CLONE_PIDFD } else { 0 }) as i64 | i64::from(SIGCHLD);
            let ptid = if pidfd { fd_addr as *mut core::ffi::c_void } else { ptr::null_mut() };
            (Errno::decode(
                // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `clone(2)`.
                unsafe { niji_sys_clone(flags, 0, ptid, ptr::null_mut(), 0) })?, false)
        }
        r => (r?, true),
    };
    Ok(if v == 0 { Spawned::Child(cleared) } else { Spawned::Parent(v as i32, fd) })
}

/// Create a spawn child that shares the caller's memory (spec §18.4, D-18.3):
/// `clone3(CLONE_VM | CLONE_VFORK | CLONE_CLEAR_SIGHAND)` with `SIGCHLD` as exit signal,
/// `CLONE_PIDFD` with `pidfd`, `CLONE_INTO_CGROUP` with `cgroup`. The child runs `entry(arg)`
/// on the stack `stack..stack + size` and never returns to this call; the caller is suspended
/// until the child executes a program or exits, and gets the child's PID and its pidfd (-1
/// when not asked for). Contract: `stack + size` is 16-aligned, the stack is writable, private
/// to the child and not unmapped before the caller resumes; `arg` outlives the child; `entry`
/// never returns and touches nothing the suspended caller relies on (see `spawn`). `ENOSYS`
/// (a sandbox that refuses `clone3`) is the caller's cue to use [`spawn_clone`].
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn spawn_clone_vm(pidfd: bool, cgroup: Option<i32>, stack: usize, size: usize, entry: ffi::SpawnEntry, arg: usize) -> KResult<(i32, i32)> {
    use niji_kernel::uapi::{CLONE_CLEAR_SIGHAND, CLONE_INTO_CGROUP, CLONE_VFORK, CLONE_VM};
    let mut fd = -1i32;
    let fd_addr = ptr::from_mut(&mut fd).expose_provenance() as u64;
    let mut flags = CLONE_VM | CLONE_VFORK | CLONE_CLEAR_SIGHAND;
    if pidfd {
        flags |= CLONE_PIDFD;
    }
    if cgroup.is_some() {
        flags |= CLONE_INTO_CGROUP;
    }
    let args = CloneArgs {
        flags,
        pidfd: if pidfd { fd_addr } else { 0 },
        exit_signal: SIGCHLD as u64,
        stack: stack as u64,
        stack_size: size as u64,
        cgroup: cgroup.map_or(0, |c| u64::from(c as u32)),
        ..CloneArgs::default()
    };
    let rc =
        // UNSAFE(extern) SAFETY: child stack, TLS block, and clone arguments are initialized and outlive the clone transition.
        unsafe { ffi::niji_machine_clone3_run(ptr::from_ref(&args).cast(), size_of::<CloneArgs>() as i64, entry, arg) };
    Errno::decode(rc).map(|pid| (pid as i32, fd))
}

/// `execve(path, argv, envp)` with a C caller's argument and environment arrays; returns only
/// on failure, with the error. Contract: `argv` and `envp` are NULL or NULL-terminated arrays
/// of C strings (the exec and spawn contracts, spec §18.3–18.4), which the kernel reads.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn execve(path: niji_kernel::path::KStr<'_>, argv: usize, envp: usize) -> Errno {
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `execve(2)`.
        unsafe { niji_sys_execve(path.as_ptr().cast(), ptr::with_exposed_provenance(argv), ptr::with_exposed_provenance(envp)) };
    Errno::decode(rc).err().unwrap_or(Errno::EINVAL)
}

/// `execveat(dirfd, path, argv, envp, flags)`: as [`execve`].
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn execveat(dirfd: i32, path: niji_kernel::path::KStr<'_>, argv: usize, envp: usize, flags: i32) -> Errno {
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `execveat(2)`.
        unsafe { niji_sys_execveat(i64::from(dirfd), path.as_ptr().cast(), ptr::with_exposed_provenance(argv), ptr::with_exposed_provenance(envp), i64::from(flags)) };
    Errno::decode(rc).err().unwrap_or(Errno::EINVAL)
}

/// `prctl(option, a2, a3, a4, a5)` for a C caller (spec §18.9): the arguments are integers or
/// the caller's addresses, as the option says, and pass as given.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn prctl(option: i32, args: [u64; 4]) -> KResult<i64> {
    let [a, b, c, d] = args.map(|v| v as i64);
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `prctl(2)`.
        unsafe { niji_sys_prctl(i64::from(option), a, b, c, d) }).map(|v| v as i64)
}

/// `ptrace(request, pid, addr, data)` for a C caller (spec §18.9): passes as given (the
/// request decides whether `addr` and `data` are addresses, which the kernel may write).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn ptrace(request: i64, pid: i64, addr: u64, data: u64) -> KResult<i64> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `ptrace(2)`.
        unsafe { niji_sys_ptrace(request, pid, addr as i64, data as i64) }).map(|v| v as i64)
}

/// A `PTRACE_PEEK*` request: the kernel stores the word it read in the tracee at a local,
/// which is the result.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn ptrace_peek(request: i64, pid: i64, addr: u64) -> KResult<i64> {
    let mut word = 0i64;
    let at = ptr::from_mut(&mut word).expose_provenance() as i64;
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `ptrace(2)`.
        unsafe { niji_sys_ptrace(request, pid, addr as i64, at) }).map(|_| word)
}

/// `arch_prctl(code, addr)` for a C caller (spec §18.9): `addr` is an integer or the caller's
/// address, as `code` says. Contract: a C caller that moves the FS base owns the consequences
/// (the thread pointer names the library's thread block, D-22.9).
// ARCH(x86_64): the arch_prctl system call, x86_64 only (A-3)
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn arch_prctl(code: i32, addr: u64) -> KResult<i64> {
    // ARCH(x86_64): the arch_prctl system call, x86_64 only (A-3)
    // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `arch_prctl(2)`.
    let r = unsafe { niji_sys_arch_prctl(i64::from(code), addr as i64) };
    Errno::decode(r).map(|v| v as i64)
}

/// `exit`: end the calling thread only. Contract: no other thread holds references into this
/// thread's stack or thread-local storage.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn exit_thread(status: i32) -> ! {
    loop {
        let _ =
            // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `exit(2)`.
            unsafe { niji_sys_exit(i64::from(status)) };
    }
}

/// `brk`: move the program break; returns the new break (the old one if the request failed,
/// ⚑ KERN). Contract: nothing Rust references lies in the range being released.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn brk(addr: usize) -> usize {
    // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `brk(2)`.
    let r = unsafe { niji_sys_brk(addr as i64) };
    r as usize
}

/// `munmap` of `[addr, addr + len)`. Contract: the range is a mapping the caller made (the
/// heap's own segments and large blocks) and nothing Rust references lies in it.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn munmap(addr: usize, len: usize) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `munmap(2)`.
        unsafe { niji_sys_munmap(addr as i64, len as i64) }).map(|_| ())
}

/// `madvise(MADV_DONTNEED)`: the pages of the range read as zero afterwards. Contract: as for
/// [`munmap`]; the contents are no longer needed.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn madvise_dontneed(addr: usize, len: usize) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `madvise(2)`.
        unsafe { niji_sys_madvise(addr as i64, len as i64, i64::from(niji_kernel::uapi::MADV_DONTNEED)) }).map(|_| ())
}

/// `madvise(MADV_DONTDUMP)`: the pages of the range are left out of core dumps (a secure heap
/// block, D-X.11). Contract: as for [`munmap`]; the contents are unchanged.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn madvise_dontdump(addr: usize, len: usize) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `madvise(2)`.
        unsafe { niji_sys_madvise(addr as i64, len as i64, i64::from(niji_kernel::uapi::MADV_DONTDUMP)) }).map(|_| ())
}

/// `mremap` with `MREMAP_MAYMOVE`; returns the (possibly new) address. Contract: as for
/// [`munmap`]; references into the old range are not used afterwards.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn mremap(addr: usize, old_len: usize, new_len: usize) -> KResult<usize> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `mremap(2)`.
        unsafe { niji_sys_mremap(addr as i64, old_len as i64, new_len as i64, i64::from(niji_kernel::uapi::MREMAP_MAYMOVE), 0) }).map(|v| v as usize)
}

// ---- Memory operations on behalf of a C caller (spec §11.10). The C contract makes the caller
// answerable for the range: it is memory the caller mapped (or, for `MAP_FIXED`, chose to
// replace), never memory Rust references. These are called only from `crate::posix`.

/// `mmap(addr, len, prot, flags, fd, off)`: the new mapping's address.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn mmap(addr: usize, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> KResult<usize> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `mmap(2)`.
        unsafe { niji_sys_mmap(addr as i64, len as i64, i64::from(prot), i64::from(flags), i64::from(fd), off) }).map(|v| v as usize)
}

/// `mprotect(addr, len, prot)`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn mprotect(addr: usize, len: usize, prot: i32) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `mprotect(2)`.
        unsafe { niji_sys_mprotect(addr as i64, len as i64, i64::from(prot)) }).map(|_| ())
}

/// `pkey_mprotect(addr, len, prot, key)`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn pkey_mprotect(addr: usize, len: usize, prot: i32, key: i32) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `pkey_mprotect(2)`.
        unsafe { niji_sys_pkey_mprotect(addr as i64, len as i64, i64::from(prot), i64::from(key)) }).map(|_| ())
}

/// `madvise(addr, len, advice)`, any advice (the C caller owns the consequences).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn madvise(addr: usize, len: usize, advice: i32) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `madvise(2)`.
        unsafe { niji_sys_madvise(addr as i64, len as i64, i64::from(advice)) }).map(|_| ())
}

/// `msync(addr, len, flags)`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn msync(addr: usize, len: usize, flags: i32) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `msync(2)`.
        unsafe { niji_sys_msync(addr as i64, len as i64, i64::from(flags)) }).map(|_| ())
}

/// `mincore(addr, len, vec)`: `vec` receives one byte per page of the range.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn mincore(addr: usize, len: usize, vec: &mut [u8]) -> KResult<()> {
    if vec.len() < len.div_ceil(4096) {
        return Err(Errno::EFAULT);
    }
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `mincore(2)`.
        unsafe { niji_sys_mincore(addr as i64, len as i64, vec.as_mut_ptr().cast()) }).map(|_| ())
}

/// `mlock(addr, len)`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn mlock(addr: usize, len: usize) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `mlock(2)`.
        unsafe { niji_sys_mlock(addr as i64, len as i64) }).map(|_| ())
}

/// `mlock2(addr, len, flags)`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn mlock2(addr: usize, len: usize, flags: u32) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `mlock2(2)`.
        unsafe { niji_sys_mlock2(addr as i64, len as i64, i64::from(flags)) }).map(|_| ())
}

/// `munlock(addr, len)`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn munlock(addr: usize, len: usize) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `munlock(2)`.
        unsafe { niji_sys_munlock(addr as i64, len as i64) }).map(|_| ())
}

/// `remap_file_pages(addr, size, prot, pgoff, flags)`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn remap_file_pages(addr: usize, size: usize, prot: i32, pgoff: usize, flags: i32) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `remap_file_pages(2)`.
        unsafe { niji_sys_remap_file_pages(addr as i64, size as i64, i64::from(prot), pgoff as i64, i64::from(flags)) }).map(|_| ())
}

/// `mremap(old, old_len, new_len, flags, new_addr)`: the mapping's address afterwards.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn mremap_c(old: usize, old_len: usize, new_len: usize, flags: i32, new_addr: usize) -> KResult<usize> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `mremap(2)`.
        unsafe { niji_sys_mremap(old as i64, old_len as i64, new_len as i64, i64::from(flags), new_addr as i64) }).map(|v| v as usize)
}

/// `name_to_handle_at(dirfd, path, handle, mount_id, flags)`: the caller's `struct file_handle`
/// is variable-length (its `handle_bytes` gives the room), so it passes as given.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn name_to_handle_at(dirfd: i32, path: niji_kernel::path::KStr<'_>, handle: usize, mount_id: usize, flags: i32) -> KResult<()> {
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `name_to_handle_at(2)`.
        unsafe { niji_sys_name_to_handle_at(i64::from(dirfd), path.as_ptr().cast(), ptr::with_exposed_provenance_mut(handle), ptr::with_exposed_provenance_mut(mount_id), i64::from(flags)) };
    Errno::decode(rc).map(|_| ())
}

/// `open_by_handle_at(mount_fd, handle, flags)`, with the caller's `struct file_handle`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn open_by_handle_at(mount_fd: i32, handle: usize, flags: i32) -> KResult<niji_kernel::fd::Fd> {
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `open_by_handle_at(2)`.
        unsafe { niji_sys_open_by_handle_at(i64::from(mount_fd), ptr::with_exposed_provenance(handle), i64::from(flags)) };
    Errno::decode(rc).map(|v| niji_kernel::fd::Fd::new(v as i32))
}

/// `ioctl(fd, request, arg)` for a C caller: the request space is unstructured and the
/// argument's meaning is the request's (§11.6), so it passes as given.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn ioctl(fd: i32, request: u64, arg: usize) -> KResult<i64> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `ioctl(2)`.
        unsafe { niji_sys_ioctl(i64::from(fd), request as i64, arg as i64) }).map(|v| v as i64)
}

/// `arch_prctl(ARCH_SET_FS, tp)`: make `tp` this thread's thread pointer. Contract: `tp` is the
/// address of a thread block that lives as long as the thread (`crate::runtime`).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn set_fs(tp: usize) -> KResult<()> {
    // ARCH(x86_64): sets the thread pointer with ARCH_SET_FS; aarch64 writes TPIDR_EL0 (A-4)
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `arch_prctl(2)`.
        unsafe { niji_sys_arch_prctl(i64::from(niji_kernel::uapi::ARCH_SET_FS), tp as i64) }).map(|_| ())
}

/// A private anonymous mapping whose `MAP_PRIVATE | MAP_ANONYMOUS | optional | extra` form failed
/// with `err`: on `EINVAL`, the same mapping as `MAP_PRIVATE | MAP_ANONYMOUS | extra` (D-3.27).
/// The optional flags (`MAP_NORESERVE` for the heap and the name-service cache, `MAP_NORESERVE |
/// MAP_STACK` for thread stacks) change the commit charge or a placement hint, never the memory,
/// and the kernel takes them in every mode: `EINVAL` for them is a policy's, a seccomp filter
/// that allows `mmap` only with listed flags, as OpenSSH's preauth sandbox does. Any other error
/// is a real refusal and stands. Nothing is remembered: each mapping tries its optional flags
/// first (one refused call per new mapping inside such a sandbox, none elsewhere). Off every hot
/// path: reached only when a mapping failed.
#[cold]
#[inline(never)]
pub(crate) fn map_plain(err: Errno, hint: usize, len: usize, prot: i32, extra: i32) -> KResult<usize> {
    if err != Errno::EINVAL {
        return Err(err);
    }
    let plain = i32::try_from(niji_kernel::uapi::MAP_PRIVATE | niji_kernel::uapi::MAP_ANONYMOUS).unwrap_or(0x22);
    mmap(hint, len, prot, plain | extra, -1, 0)
}

/// A NUMA node mask of 1024 bits (the x86-64 `MAX_NUMNODES` of distribution kernels).
const NODE_MASK_WORDS: usize = 16;

/// Whether the calling process may allocate on more than one NUMA node
/// (`get_mempolicy(MPOL_F_MEMS_ALLOWED)`, its cpuset's memory nodes): 1 for one node (or an empty
/// mask), 2 for more than one. The heap asks only that (D-3.28), and this runs in every process's
/// start code (D-3.27), so the mask is not counted: words 1 to 15 are or-ed together, and when they
/// are all zero (every node below 64) word 0 alone answers. `EINVAL` when a node lies beyond the
/// 1024-bit mask (more nodes than the mask holds); `ENOSYS` without `CONFIG_NUMA`.
///
/// Through the generic entry (`niji_sys_syscall`), not the `get_mempolicy` stub: this runs once
/// per process, on the first heap slow path of start-up, and the build's traced text order puts a
/// function where start-up first runs it. The generic entry is also where every fork child returns
/// from `clone` and every exit issues `exit_group`; first run here, it sits in the first 64 KiB
/// text window with `set_robust_list`, so a fork child faults that window once (HEAP-FIRST-USE-7:
/// first run only at the first stdout write, it fell one window later, fork child 6 > bound 5).
pub(crate) fn allowed_node_count() -> KResult<u32> {
    let mut mask = [0u64; NODE_MASK_WORDS];
    let maxnode = (NODE_MASK_WORDS * 64 + 1) as i64;
    let flags = i64::from(niji_kernel::uapi::MPOL_F_MEMS_ALLOWED);
    let at = mask.as_mut_ptr().expose_provenance() as i64;
    syscall(crate::nr::GET_MEMPOLICY, [0, at, maxnode, 0, flags, 0])?;
    Ok(one_or_more_nodes(&mask))
}

/// [`allowed_node_count`]'s answer from the node mask: 1 for at most one set bit, 2 for more.
#[inline(always)]
fn one_or_more_nodes(mask: &[u64; NODE_MASK_WORDS]) -> u32 {
    let [first, high @ ..] = mask;
    if high.iter().fold(0, |a, &w| a | w) != 0 {
        return one_or_more_high_nodes(mask);
    }
    if first & first.wrapping_sub(1) == 0 { 1 } else { 2 }
}

/// [`one_or_more_nodes`] for a mask with a node at 64 or above: 2 at the second set bit.
#[cold]
#[inline(never)]
fn one_or_more_high_nodes(mask: &[u64]) -> u32 {
    let mut seen = false;
    for &w in mask {
        if w != 0 {
            if seen || w & w.wrapping_sub(1) != 0 {
                return 2;
            }
            seen = true;
        }
    }
    1
}

/// The NUMA node holding the page at `addr` (`get_mempolicy(MPOL_F_NODE | MPOL_F_ADDR)`); the
/// page is faulted in if it was not. Contract: `addr` is mapped.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn node_of(addr: usize) -> KResult<u32> {
    let mut node: i32 = -1;
    let flags = niji_kernel::uapi::MPOL_F_NODE | niji_kernel::uapi::MPOL_F_ADDR;
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `get_mempolicy(2)`.
        unsafe { niji_sys_get_mempolicy(ptr::from_mut(&mut node).cast(), ptr::null_mut(), 0, addr as i64, i64::from(flags)) };
    Errno::decode(rc).and_then(|_| u32::try_from(node).map_err(|_| Errno::EINVAL))
}

/// The memory policy in force at `addr` (`get_mempolicy(MPOL_F_ADDR)`): the mode and the first
/// word of the node mask. Contract: `addr` is mapped.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn policy_of(addr: usize) -> KResult<(i32, u64)> {
    let mut mode: i32 = -1;
    let mut mask = [0u64; NODE_MASK_WORDS];
    let maxnode = (NODE_MASK_WORDS * 64 + 1) as i64;
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `get_mempolicy(2)`.
        unsafe { niji_sys_get_mempolicy(ptr::from_mut(&mut mode).cast(), mask.as_mut_ptr().cast(), maxnode, addr as i64, i64::from(niji_kernel::uapi::MPOL_F_ADDR)) };
    Errno::decode(rc).map(|_| (mode, mask[0]))
}

/// `set_robust_list`: register this thread's robust-futex list head. Contract: `head` is the
/// address of a `struct robust_list_head` that lives until the thread exits or re-registers,
/// and every entry it links names a futex word the kernel may write at exit.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn set_robust_list(head: usize, len: usize) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `set_robust_list(2)`.
        unsafe { niji_sys_set_robust_list(ptr::with_exposed_provenance_mut(head), len as i64) }).map(|_| ())
}

/// `rseq`: register this thread's restartable-sequences area at `addr`. Contract: `addr` is the
/// 32-aligned address of a live `Rseq` area that stays mapped while this thread runs (its thread
/// descriptor's `rseq` field).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn rseq(addr: usize, flags: u32, sig: u32) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `rseq(2)`.
        unsafe { niji_sys_rseq(ptr::with_exposed_provenance_mut(addr), size_of::<niji_kernel::uapi::Rseq>() as i64, i64::from(flags), i64::from(sig)) }).map(|_| ())
}

/// `process_vm_writev`: copy local buffers into another process. Contract: the remote ranges
/// are not memory this process's Rust code references (a target sharing this address space
/// would make this an arbitrary write).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn process_vm_writev(pid: i32, local: &[niji_kernel::mem::IoVec<'_>], remote: &[niji_kernel::mem::RemoteIoVec], flags: u32) -> KResult<usize> {
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `process_vm_writev(2)`.
        unsafe { niji_sys_process_vm_writev(i64::from(pid), local.as_ptr().cast(), local.len() as i64, remote.as_ptr().cast(), remote.len() as i64, i64::from(flags)) };
    Errno::decode(rc).map(|v| v as usize)
}

/// `sigaltstack` installing `[addr, addr + size)`; returns the previous stack. Contract: the
/// range is memory the kernel may write at any signal delivery, referenced by nothing else,
/// until the stack is disabled.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn sigaltstack_set(addr: usize, size: usize) -> KResult<niji_kernel::uapi::StackT> {
    let mut new = niji_kernel::uapi::StackT::default();
    new.sp = addr;
    new.size = size;
    let mut old = niji_kernel::uapi::StackT::default();
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `sigaltstack(2)`.
        unsafe { niji_sys_sigaltstack(ptr::from_ref(&new).cast(), ptr::from_mut(&mut old).cast()) };
    Errno::decode(rc).map(|_| old)
}

/// `shmat(id, addr, flags)`: the attached segment's address. The caller names the address
/// (`SHM_RND`, `SHM_REMAP`) and owns the attachment, which `Sys::shmat`'s `Region` cannot
/// express (D-11.7, as `mmap`).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn shmat(id: i32, addr: usize, flags: i32) -> KResult<usize> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `shmat(2)`.
        unsafe { niji_sys_shmat(i64::from(id), addr as i64, i64::from(flags)) }).map(|v| v as usize)
}

/// `shmdt(addr)`: detaches the caller's attachment at `addr`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn shmdt(addr: usize) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `shmdt(2)`.
        unsafe { niji_sys_shmdt(addr as i64) }).map(|_| ())
}

/// `ustat(dev)` (compat, §13.10): the kernel's 32-byte `struct ustat` for the file system on
/// device `dev` (the kernel's 32-bit encoding).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn ustat(dev: u32) -> KResult<[u8; 32]> {
    let mut buf = [0u8; 32];
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `ustat(2)`.
        unsafe { niji_sys_ustat(i64::from(dev), buf.as_mut_ptr().cast()) }).map(|_| buf)
}

/// `setsockopt(fd, level, name, value, len)` for a level whose options may register the
/// caller's memory with the kernel for later writes (`SOL_XDP`, `SOL_RDS`, ...; §15.1), which
/// `Sys::setsockopt` does not type: the caller's address passes as given.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn setsockopt(fd: i32, level: i32, name: i32, value: usize, len: u32) -> KResult<()> {
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `setsockopt(2)`.
        unsafe { niji_sys_setsockopt(i64::from(fd), i64::from(level), i64::from(name), ptr::with_exposed_provenance(value), i64::from(len)) };
    Errno::decode(rc).map(|_| ())
}

/// `getsockopt(fd, level, name, value, len)` (§15.1) with the caller's `value` and `len`
/// addresses as given: the kernel reads `*len`, writes at most that many bytes at `value` and
/// stores the option's length in `*len`, also for a NULL `value` (a size query such as
/// `NETLINK_LIST_MEMBERSHIPS`) and on a failure that reports the length needed (`ERANGE` from
/// `SO_PEERGROUPS`). It keeps neither address after the call. The kernel decides which
/// addresses are bad and in what order the errors come.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn getsockopt(fd: i32, level: i32, name: i32, value: usize, len: usize) -> KResult<()> {
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `getsockopt(2)`.
        unsafe { niji_sys_getsockopt(i64::from(fd), i64::from(level), i64::from(name), ptr::with_exposed_provenance_mut(value), ptr::with_exposed_provenance_mut(len)) };
    Errno::decode(rc).map(|_| ())
}

/// `ioctl(fd, SIOCATMARK, &v)` (§15.1 `sockatmark`): 1 at the out-of-band mark, else 0.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn sockatmark(fd: i32) -> KResult<i64> {
    let mut v: i32 = 0;
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `ioctl(2)`.
        unsafe { niji_sys_ioctl(i64::from(fd), 0x8905, ptr::from_mut(&mut v).expose_provenance() as i64) };
    Errno::decode(rc).map(|_| i64::from(v))
}

/// `syscall(number, ...)` (§24.6, D-24.5): the caller names the call and passes six
/// register-sized arguments as given (addresses included), as glibc's `syscall` does.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn syscall(nr: i64, args: [i64; 6]) -> KResult<i64> {
    let [a, b, c, d, e, f] = args;
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `syscall(2)`.
        unsafe { niji_sys_syscall(nr, a, b, c, d, e, f) }).map(|v| v as i64)
}

/// `rt_sigaction(sig, new, &old)` for a C caller's action (§20.2): `new` names the caller's
/// handler and the library's restorer (`signal_compat` builds it); `None` only reads.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn sigaction(sig: i32, new: Option<&KSigAction>) -> KResult<KSigAction> {
    let mut old = KSigAction::default();
    let p = new.map_or(ptr::null(), |n| ptr::from_ref(n).cast());
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `rt_sigaction(2)`.
        unsafe { niji_sys_rt_sigaction(i64::from(sig), p, ptr::from_mut(&mut old).cast(), 8) };
    Errno::decode(rc).map(|_| old)
}

/// `sigaltstack(ss, &old)` for a C caller's stack (§20.7): `ss` names memory the caller owns
/// and the kernel may write at any signal delivery; `None` only reads.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn sigaltstack(ss: Option<&niji_kernel::uapi::StackT>) -> KResult<niji_kernel::uapi::StackT> {
    let mut old = niji_kernel::uapi::StackT::default();
    let p = ss.map_or(ptr::null(), |s| ptr::from_ref(s).cast());
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `sigaltstack(2)`.
        unsafe { niji_sys_sigaltstack(p, ptr::from_mut(&mut old).cast()) };
    Errno::decode(rc).map(|_| old)
}

/// `sigaltstack(ss, oss)` forwarding raw caller pointers (supports `ss == oss` and kernel `EFAULT`).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn sigaltstack_raw(ss: *const niji_kernel::uapi::StackT, oss: *mut niji_kernel::uapi::StackT) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `sigaltstack(2)`.
        unsafe { niji_sys_sigaltstack(ss.cast(), oss.cast()) }).map(|_| ())
}

/// `clock_settime(clock, ts)` forwarding the raw caller pointer.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn clock_settime(clock: i32, ts: *const niji_kernel::uapi::Timespec) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `clock_settime(2)`.
        unsafe { niji_sys_clock_settime(i64::from(clock), ts.cast()) }).map(|_| ())
}

/// `clock_adjtime(clock, tx)` forwarding the raw caller pointer.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn clock_adjtime(clock: i32, tx: *mut niji_kernel::uapi::Timex) -> KResult<i32> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `clock_adjtime(2)`.
        unsafe { niji_sys_clock_adjtime(i64::from(clock), tx.cast()) }).map(|v| v as i32)
}

/// `clock_nanosleep(clock, flags, req, rem)` (non-cancellable) forwarding raw caller pointers.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn clock_nanosleep(clock: i32, flags: u32, req: *const niji_kernel::uapi::Timespec, rem: *mut niji_kernel::uapi::Timespec) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `clock_nanosleep(2)`.
        unsafe { niji_sys_clock_nanosleep(i64::from(clock), i64::from(flags), req.cast(), rem.cast()) }).map(|_| ())
}

/// `setitimer(which, new, old)` forwarding raw caller pointers; NULL `new` is `EFAULT`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn setitimer(which: u32, new: *const niji_kernel::uapi::Itimerval, old: *mut niji_kernel::uapi::Itimerval) -> KResult<()> {
    if new.is_null() {
        return Err(Errno::EFAULT);
    }
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `setitimer(2)`.
        unsafe { niji_sys_setitimer(i64::from(which), new.cast(), old.cast()) }).map(|_| ())
}

/// `getitimer(which, cur)` forwarding the raw caller pointer.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn getitimer(which: u32, cur: *mut niji_kernel::uapi::Itimerval) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `getitimer(2)`.
        unsafe { niji_sys_getitimer(i64::from(which), cur.cast()) }).map(|_| ())
}

/// `timer_settime(id, flags, new, old)` forwarding raw caller pointers.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn timer_settime(id: i32, flags: u32, new: *const niji_kernel::uapi::Itimerspec, old: *mut niji_kernel::uapi::Itimerspec) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `timer_settime(2)`.
        unsafe { niji_sys_timer_settime(i64::from(id), i64::from(flags), new.cast(), old.cast()) }).map(|_| ())
}

/// `timer_gettime(id, cur)` forwarding the raw caller pointer.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn timer_gettime(id: i32, cur: *mut niji_kernel::uapi::Itimerspec) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `timer_gettime(2)`.
        unsafe { niji_sys_timer_gettime(i64::from(id), cur.cast()) }).map(|_| ())
}

/// `timerfd_settime(fd, flags, new, old)` forwarding raw caller pointers; NULL `new` is `EFAULT`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn timerfd_settime(fd: niji_kernel::fd::Fd, flags: u32, new: *const niji_kernel::uapi::Itimerspec, old: *mut niji_kernel::uapi::Itimerspec) -> KResult<()> {
    if new.is_null() {
        return Err(Errno::EFAULT);
    }
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `timerfd_settime(2)`.
        unsafe { niji_sys_timerfd_settime(i64::from(fd.raw()), i64::from(flags), new.cast(), old.cast()) }).map(|_| ())
}

/// `timerfd_gettime(fd, cur)` forwarding the raw caller pointer.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn timerfd_gettime(fd: niji_kernel::fd::Fd, cur: *mut niji_kernel::uapi::Itimerspec) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `timerfd_gettime(2)`.
        unsafe { niji_sys_timerfd_gettime(i64::from(fd.raw()), cur.cast()) }).map(|_| ())
}

/// `sendfile(out, in, off, count)` forwarding the raw offset pointer.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn sendfile(out: niji_kernel::fd::Fd, input: niji_kernel::fd::Fd, off: *mut i64, count: usize) -> KResult<usize> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `sendfile(2)`.
        unsafe { niji_sys_sendfile(i64::from(out.raw()), i64::from(input.raw()), off.cast(), count as i64) }).map(|v| v as usize)
}

/// `copy_file_range(in, in_off, out, out_off, len, flags)` forwarding raw offset pointers.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn copy_file_range(
    input: niji_kernel::fd::Fd,
    in_off: *mut i64,
    out: niji_kernel::fd::Fd,
    out_off: *mut i64,
    len: usize,
    flags: u32,
) -> KResult<usize> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `copy_file_range(2)`.
        unsafe { niji_sys_copy_file_range(i64::from(input.raw()), in_off.cast(), i64::from(out.raw()), out_off.cast(), len as i64, i64::from(flags)) })
        .map(|v| v as usize)
}

/// `splice(in, in_off, out, out_off, len, flags)` forwarding raw offset pointers.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn splice(
    input: niji_kernel::fd::Fd,
    in_off: *mut i64,
    out: niji_kernel::fd::Fd,
    out_off: *mut i64,
    len: usize,
    flags: u32,
) -> KResult<usize> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `splice(2)`.
        unsafe { niji_sys_splice(i64::from(input.raw()), in_off.cast(), i64::from(out.raw()), out_off.cast(), len as i64, i64::from(flags)) })
        .map(|v| v as usize)
}

/// `prlimit64(pid, resource, new, old)` forwarding raw caller pointers.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn prlimit64(pid: i32, resource: u32, new: *const niji_kernel::uapi::Rlimit, old: *mut niji_kernel::uapi::Rlimit) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `prlimit64(2)`.
        unsafe { niji_sys_prlimit64(i64::from(pid), i64::from(resource), new.cast(), old.cast()) }).map(|_| ())
}

/// `getrusage(who, usage)` forwarding the raw caller pointer.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn getrusage(who: i32, usage: *mut niji_kernel::uapi::Rusage) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `getrusage(2)`.
        unsafe { niji_sys_getrusage(i64::from(who), usage.cast()) }).map(|_| ())
}

/// `sched_setscheduler(pid, policy, param)` forwarding the raw pointer; NULL `param` is `EFAULT`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn sched_setscheduler(pid: i32, policy: u32, param: *const niji_kernel::uapi::SchedParam) -> KResult<()> {
    if param.is_null() {
        return Err(Errno::EFAULT);
    }
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `sched_setscheduler(2)`.
        unsafe { niji_sys_sched_setscheduler(i64::from(pid), i64::from(policy), param.cast()) }).map(|_| ())
}

/// `sched_setparam(pid, param)` forwarding the raw pointer; NULL `param` is `EFAULT`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn sched_setparam(pid: i32, param: *const niji_kernel::uapi::SchedParam) -> KResult<()> {
    if param.is_null() {
        return Err(Errno::EFAULT);
    }
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `sched_setparam(2)`.
        unsafe { niji_sys_sched_setparam(i64::from(pid), param.cast()) }).map(|_| ())
}

/// `sched_getparam(pid, param)` forwarding the raw pointer; NULL `param` is `EFAULT`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn sched_getparam(pid: i32, param: *mut niji_kernel::uapi::SchedParam) -> KResult<()> {
    if param.is_null() {
        return Err(Errno::EFAULT);
    }
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `sched_getparam(2)`.
        unsafe { niji_sys_sched_getparam(i64::from(pid), param.cast()) }).map(|_| ())
}

/// `sched_rr_get_interval(pid, ts)` forwarding the raw pointer; NULL `ts` is `EFAULT`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn sched_rr_get_interval(pid: i32, ts: *mut niji_kernel::uapi::Timespec) -> KResult<()> {
    if ts.is_null() {
        return Err(Errno::EFAULT);
    }
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `sched_rr_get_interval(2)`.
        unsafe { niji_sys_sched_rr_get_interval(i64::from(pid), ts.cast()) }).map(|_| ())
}

/// `uname(u)` forwarding the raw caller pointer.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn uname(u: *mut niji_kernel::uapi::Utsname) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `uname(2)`.
        unsafe { niji_sys_uname(u.cast()) }).map(|_| ())
}

/// `pipe2(fds, flags)` forwarding the raw caller pointer.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn pipe2(fds: *mut [i32; 2], flags: u32) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `pipe2(2)`.
        unsafe { niji_sys_pipe2(fds.cast(), i64::from(flags)) }).map(|_| ())
}

/// `semtimedop(id, ops, timeout)` forwarding the raw timeout pointer.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn semtimedop(id: i32, ops: &[niji_kernel::uapi::Sembuf], timeout: *const niji_kernel::uapi::Timespec) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `semtimedop(2)`.
        unsafe { niji_sys_semtimedop(i64::from(id), ops.as_ptr().cast(), ops.len() as i64, timeout.cast()) }).map(|_| ())
}

/// `mq_getsetattr(fd, new, old)` forwarding raw caller pointers.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn mq_getsetattr(fd: niji_kernel::fd::Fd, new: *const niji_kernel::uapi::MqAttr, old: *mut niji_kernel::uapi::MqAttr) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `mq_getsetattr(2)`.
        unsafe { niji_sys_mq_getsetattr(i64::from(fd.raw()), new.cast(), old.cast()) }).map(|_| ())
}

/// `getresuid(r, e, s)` forwarding raw caller pointers.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn getresuid(r: *mut u32, e: *mut u32, s: *mut u32) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `getresuid(2)`.
        unsafe { niji_sys_getresuid(r.cast(), e.cast(), s.cast()) }).map(|_| ())
}

/// `getresgid(r, e, s)` forwarding raw caller pointers.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn getresgid(r: *mut u32, e: *mut u32, s: *mut u32) -> KResult<()> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `getresgid(2)`.
        unsafe { niji_sys_getresgid(r.cast(), e.cast(), s.cast()) }).map(|_| ())
}

/// `rt_sigaction` installing the three-argument handler at `handler` (`SA_SIGINFO`) with the
/// library's restorer. Contract: `handler` is an `extern "C" fn(i32, *mut SigInfo, *mut c_void)`
/// that is async-signal-safe for what it touches (the library's internal signal, D-20.1).
pub(crate) fn install_action(sig: i32, handler: usize, flags: u64, mask: SigSet) -> KResult<KSigAction> {
    let new = KSigAction { handler, flags: flags | SA_RESTORER | niji_kernel::uapi::SA_SIGINFO, restorer: crate::sys::restorer_addr(), mask };
    restore_action(sig, &new)
}

// ---- POSIX asynchronous I/O (spec §11.11, D-11.8). The transfers name the buffer of a C
// caller's `aiocb` (`aio_buf`, `aio_nbytes`), which the AIO contract keeps valid and untouched
// until the request completes; these are called only from `crate::aio`.

/// `pread64(fd, buf, n, off)` into an AIO request's buffer. Contract: `buf` names `n` bytes the
/// caller handed over for the request (the kernel checks the range itself: `EFAULT`).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn aio_pread(fd: i32, buf: usize, n: usize, off: i64) -> KResult<usize> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `pread64(2)`.
        unsafe { niji_sys_pread64(i64::from(fd), ptr::with_exposed_provenance_mut(buf), n as i64, off) }).map(|v| v as usize)
}

/// `pwrite64(fd, buf, n, off)` from an AIO request's buffer. Contract: as [`aio_pread`].
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn aio_pwrite(fd: i32, buf: usize, n: usize, off: i64) -> KResult<usize> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `pwrite64(2)`.
        unsafe { niji_sys_pwrite64(i64::from(fd), ptr::with_exposed_provenance(buf), n as i64, off) }).map(|v| v as usize)
}

/// `read(fd, buf, n)` into an AIO request's buffer (a descriptor without positions: the offset is
/// ignored). Contract: as [`aio_pread`].
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn aio_read(fd: i32, buf: usize, n: usize) -> KResult<usize> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `read(2)`.
        unsafe { niji_sys_read(i64::from(fd), ptr::with_exposed_provenance_mut(buf), n as i64) }).map(|v| v as usize)
}

/// `write(fd, buf, n)` from an AIO request's buffer. Contract: as [`aio_pread`].
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn aio_write(fd: i32, buf: usize, n: usize) -> KResult<usize> {
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `write(2)`.
        unsafe { niji_sys_write(i64::from(fd), ptr::with_exposed_provenance(buf), n as i64) }).map(|v| v as usize)
}

// The io_uring system calls (io_uring_setup(2), io_uring_enter(2), io_uring_register(2)), through
// their C-layer wrappers (D-11.11).

/// `io_uring_setup(entries, params)`: the new instance's descriptor. `params` is the 120-byte
/// `struct io_uring_params` as 30 words, which the kernel reads and fills in.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn io_uring_setup(entries: u32, params: &mut [u32; 30]) -> KResult<i32> {
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `io_uring_setup(2)`.
        unsafe { niji_sys_io_uring_setup(i64::from(entries), ptr::from_mut(params).cast()) };
    Errno::decode(rc).map(|v| v as i32)
}

/// `io_uring_enter(fd, to_submit, min_complete, flags, NULL, 0)`: submit the entries the
/// submission ring holds and/or wait for completions. Contract: every submission entry in the
/// ring names only memory the operation may use until it completes: an AIO request's buffer
/// (the C caller's, kept valid by the AIO contract) or none (`crate::aio` writes the entries).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn io_uring_enter(fd: i32, to_submit: u32, min_complete: u32, flags: u32) -> KResult<u32> {
    let rc =
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `io_uring_enter(2)`.
        unsafe { niji_sys_io_uring_enter(i64::from(fd), i64::from(to_submit), i64::from(min_complete), i64::from(flags), ptr::null(), 0) };
    Errno::decode(rc).map(|v| v as u32)
}

/// `io_uring_register(fd, IORING_REGISTER_PROBE, buf, nr)`: the kernel fills `buf` with a
/// `struct io_uring_probe` of `nr` operation entries (16 bytes, then 8 per entry); `EINVAL`
/// without room for them.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn io_uring_probe(fd: i32, buf: &mut [u8], nr: u32) -> KResult<()> {
    if buf.len() < (nr as usize).saturating_mul(8).saturating_add(16) {
        return Err(Errno::EINVAL);
    }
    Errno::decode(
        // UNSAFE(extern) SAFETY: C caller contract or boundary wrapper supplies valid arguments for `io_uring_register(2)`.
        unsafe { niji_sys_io_uring_register(i64::from(fd), 8, buf.as_mut_ptr().cast(), i64::from(nr)) }).map(|_| ())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// A node mask with the given nodes set.
    fn mask_of(nodes: &[usize]) -> [u64; NODE_MASK_WORDS] {
        let mut m = [0u64; NODE_MASK_WORDS];
        for &n in nodes {
            m[n / 64] |= 1 << (n % 64);
        }
        m
    }

    #[test]
    fn the_node_answer_is_one_or_more_than_one() {
        // Trace: D-3.27, D-3.28 (no spec clause: the heap asks only whether more than one node is
        // allowed). Word 0 alone (nodes below 64, every host here), then nodes at 64 or above (the
        // cold walk): a second set bit anywhere, in the same word or another, means more than one.
        let cases: [(&[usize], u32); 12] = [
            (&[], 1),
            (&[0], 1),
            (&[5], 1),
            (&[63], 1),
            (&[0, 1], 2),
            (&[2, 63], 2),
            (&[64], 1),
            (&[1023], 1),
            (&[0, 64], 2),
            (&[63, 1023], 2),
            (&[700, 701], 2),
            (&[130, 900], 2),
        ];
        for (nodes, want) in cases {
            assert_eq!(one_or_more_nodes(&mask_of(nodes)), want, "allowed nodes {nodes:?}");
        }
    }
}
