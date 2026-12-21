//! COMPAT-19, executable stacks (opt-in tunable `niji.compat.execstack`): whether the start
//! accepts an object that asks for one, the refusals, and making the main and thread
//! stacks executable before any constructor runs.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicU64};
use core::sync::atomic::Ordering::Relaxed;
use niji::config::Tunables;
use niji_kernel::uapi::{AT_EXECFN, AT_SYMLINK_NOFOLLOW, O_CLOEXEC, O_DIRECTORY, O_NOFOLLOW, O_NONBLOCK, O_RDONLY, Stat};
use niji_ld::arch::Native;
use niji_ld::exec_list::{self, EnvValue, LineMatch};
use niji_ld::trust;
use niji_ld::program;
use niji_ld::dlopen::Refusal;
use niji_ld::symbols::{Object, Request, Want};
use niji_ld::{map, start};
use crate::{conv, raw};
use super::dlopen;
use super::entry::{EXEC_STACK_LISTED, List, SHSTK_WANTED};
use super::image::{AT_FDCWD, MAP_ANONYMOUS_I32, MAP_PRIVATE_I32, StartMapper};
use super::io::{c_string, fail_loading, fail_with, stack_word, write_all};
use super::state::START_PAGE;

/// COMPAT-19: set once the tunable accepts an object asking for an executable stack at start (the
/// program or a start-up dependency). Read by `run_init` only for a start without libniji's C
/// library, whose early initialisation otherwise makes the stacks executable itself, reached only
/// when `GLIBC_TUNABLES` is set (D-27.66, ruling #6941: a normal start reads nothing for COMPAT-19).
/// An acceptance by the allowlist sets [`EXEC_STACK_LISTED`] instead (see [`listed_at_start`]).
pub(super) static EXEC_STACK: AtomicBool = AtomicBool::new(false);

/// COMPAT-19: whether the start accepts object `obj`, which asks for an executable stack: the
/// start's `GLIBC_TUNABLES` set `niji.compat.execstack=1` (never in a secure process:
/// `Tunables::parse` honours nothing there, as for COMPAT-12, ruling #2662), else the allowlist
/// lists it ([`listed`]). Reached only for an object asking for an executable stack; a yes is
/// remembered for `run_init` (the tunable) or for `link` (the allowlist).
#[cold]
#[inline(never)]
pub(super) fn exec_stack_accepted(ld: &start::LdEnv<'_>, secure: bool, obj: Mapped) -> bool {
    if ld.tunables.is_some_and(|t| Tunables::parse(t, secure).exec_stack == Some(true)) {
        EXEC_STACK.store(true, Relaxed);
        return true;
    }
    if !listed(obj, secure) {
        return false;
    }
    // On the byte `link` reads on every start already: no new check on a normal start.
    SHSTK_WANTED.fetch_or(EXEC_STACK_LISTED, Relaxed);
    true
}

/// COMPAT-19 under `ld.so PROGRAM`: whether the program open as `fd`, asking for an executable
/// stack, is accepted ([`exec_stack_accepted`]); a yes is kept for `run`'s second check.
#[cold]
#[inline(never)]
pub(super) fn program_accepted(ld: &start::LdEnv<'_>, secure: bool, fd: i32) -> bool {
    let yes = exec_stack_accepted(ld, secure, Mapped::Fd(fd));
    if yes {
        PROGRAM_ACCEPTED.store(true, Relaxed);
    }
    yes
}

/// COMPAT-19: the program asks for an executable stack and the tunable does not accept it: refused,
/// naming the program (its path under `ld.so PROGRAM`, else `argv[0]` above `sp`) and the ways in.
#[cold]
#[inline(never)]
pub(super) fn refuse_exec_stack_program(sp: usize, path: usize) -> ! {
    let at = if path != 0 { path } else { usize::try_from(stack_word(sp.wrapping_add(8))).unwrap_or(0) };
    let name: &[u8] = if at != 0 { c_string(at) } else { b"the program" };
    fail_with(&[name, b": the program asks for an executable stack (PT_GNU_STACK with PF_X); refused; ", niji_ld::dlopen::EXEC_STACK_WAYS, b"\n"], program::FAILURE)
}

/// COMPAT-19: start-up object `name` (needed by `prog`, file `file` open as `fd`) asks for an
/// executable stack: mapped when the tunable accepts it (the search's candidate check let it
/// through only then), else refused as that check refuses it, naming both and the ways in.
#[cold]
#[inline(never)]
pub(super) fn exec_stack_dependency(fd: i32, file: &[u8], page: u64, name: &[u8], prog: &[u8], env: &List<'_>) -> Result<map::Loaded, map::MapError> {
    if !exec_stack_accepted(env.ld, env.secure, Mapped::Fd(fd)) {
        fail_loading(prog, name, Refusal::ExecutableStack.at_start().0);
    }
    map::load_accepting_exec_stack::<Native, _>(&mut StartMapper { fd }, file, page)
}

/// COMPAT-19: make the main stack executable. The kernel puts the `AT_EXECFN` string at the top of
/// the initial stack mapping, so its last byte's page is that mapping's last page; one protection
/// change on that page with `PROT_GROWSDOWN` reaches the whole mapping, and the stack's later growth
/// keeps it. Without `AT_EXECFN` the page of the auxiliary vector `auxv` is used (all below it).
#[cold]
#[inline(never)]
pub(crate) fn exec_main_stack(auxv: usize, page: u64) {
    let mut at = auxv;
    let mut top = auxv;
    while at != 0 {
        let t = stack_word(at);
        if t == 0 {
            break;
        }
        if t == AT_EXECFN {
            let s = usize::try_from(stack_word(at.wrapping_add(8))).unwrap_or(0);
            if s != 0 {
                top = s.wrapping_add(c_string(s).len());
            }
            break;
        }
        at = at.wrapping_add(16);
    }
    crate::thread::exec_main_stack(top, usize::try_from(page).unwrap_or(0));
}

/// COMPAT-19 at start without libniji's C library (`run_init`; with it, the library's early
/// initialisation does this), before any constructor: the main stack (its auxiliary vector follows
/// the environment `envp`) and the thread stacks of a start object defining `__niji_stack_exec`
/// become executable.
#[cold]
#[inline(never)]
pub(super) fn exec_stacks_at_start(envp: usize) {
    let mut auxv = envp;
    while stack_word(auxv) != 0 {
        auxv = auxv.wrapping_add(8);
    }
    exec_main_stack(auxv.wrapping_add(8), START_PAGE.load(Relaxed));
    dlopen::stacks_executable_at_start();
}

/// COMPAT-19: a start candidate (dependency or preload) asking for an executable stack passes the
/// remaining checks when the tunable or the allowlist accepts the file open as `fd`; refused
/// otherwise.
#[cold]
#[inline(never)]
pub(super) fn exec_stack_candidate(fd: i32, file: &[u8], page: u64, env: &List<'_>) -> Result<(), Refusal> {
    if !exec_stack_accepted(env.ld, env.secure, Mapped::Fd(fd)) {
        return Err(Refusal::ExecutableStack);
    }
    niji_ld::dlopen::check_accepting_exec_stack::<Native>(file, page).map(|_| ())
}

/// The object an allowlist check is for.
#[derive(Clone, Copy)]
pub(super) enum Mapped {
    /// The object open as this descriptor: the file being mapped.
    Fd(i32),
    /// The program: 0, the one the kernel mapped (`/proc/self/exe`); else the address of its path
    /// under `ld.so PROGRAM`, which `program_by_view` checked through its descriptor already.
    Program(usize),
}

/// `ld.so PROGRAM`: the program, which asks for an executable stack, was accepted when mapped
/// (`program_by_view`); `run`'s second check of its headers reads this.
pub(super) static PROGRAM_ACCEPTED: AtomicBool = AtomicBool::new(false);

/// The identity (`st_dev`, `st_ino`) of the last object the allowlist accepted, valid once
/// [`LISTED_ANY`] is set: a start checks a dependency as a candidate and again when it maps it,
/// and the second check (the same open file) is answered here, logged once.
static LISTED_ID: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static LISTED_ANY: AtomicBool = AtomicBool::new(false);

/// The scratch mapping of one allowlist check: the object's path (`PATH_MAX` and a NUL) up to
/// [`PATH_SPAN`], then the directory entries' buffer, then the fragment reads' buffer. Mapped
/// for the check, not on the stack: `dlopen` may run on a small thread stack.
const SCRATCH: usize = 8192;
const PATH_MAX: usize = 4096;
const PATH_SPAN: usize = 4352;
const DENTS: usize = 2048;

/// The `-errno` of a missing file.
const NO_ENTRY: i64 = -2;

/// COMPAT-19's allowlist (owner ruling 2026-11-20; `niji_ld::exec_list`): whether a trusted
/// fragment lists the resolved path of `obj`. Never in a secure process. The object (the open
/// file itself, of any size) and its directory must be root-owned and not writable by group or others, its
/// path is the kernel's for the open file (`/proc/self/fd/N`, `/proc/self/exe`; no `/proc`, no
/// acceptance) and must still name that file; then the administrator's fragments are read, then
/// the vendor's that no administrator's entry of the same name replaces. Read only on the
/// `PT_GNU_STACK` executable branch.
#[cold]
#[inline(never)]
pub(super) fn listed(obj: Mapped, secure: bool) -> bool {
    if secure {
        return false;
    }
    let mut digits = [0u8; 32];
    let (link, st) = match obj {
        Mapped::Program(p) if p != 0 => return PROGRAM_ACCEPTED.load(Relaxed),
        Mapped::Program(_) => (&b"/proc/self/exe\0"[..], stat_at(AT_FDCWD, b"/proc/self/exe\0", 0)),
        Mapped::Fd(fd) => (fd_link(fd, &mut digits), fstat(i64::from(fd))),
    };
    let Some(st) = st.filter(|s| trust::object_trusted(s.mode, s.uid)) else { return false };
    if LISTED_ANY.load(Relaxed) && LISTED_ID[0].load(Relaxed) == st.dev && LISTED_ID[1].load(Relaxed) == st.ino {
        return true;
    }
    let Ok(at) = raw::mmap(0, SCRATCH, map::PROT_READ | map::PROT_WRITE, MAP_PRIVATE_I32 | MAP_ANONYMOUS_I32, -1, 0) else { return false };
    // UNSAFE(slice): the check's scratch mapping, mapped above.
    #[allow(unsafe_code)]
    // SAFETY: `at` is a fresh private read-write anonymous mapping of `SCRATCH` bytes that nothing
    // else refers to; it is unmapped below, after the last use of this slice.
    let scratch = unsafe { conv::bytes_at_mut(at, SCRATCH) };
    let yes = listed_in(link, &st, scratch);
    let _ = raw::munmap(at, SCRATCH);
    if yes {
        LISTED_ID[0].store(st.dev, Relaxed);
        LISTED_ID[1].store(st.ino, Relaxed);
        LISTED_ANY.store(true, Relaxed);
    }
    yes
}

/// [`listed`] once the open file `st` (reached by the NUL-terminated link `link`) is trusted.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn listed_in(link: &[u8], st: &Stat, scratch: &mut [u8]) -> bool {
    let (buf, rest) = scratch.split_at_mut(PATH_SPAN);
    let n =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `readlinkat(2)`.
        unsafe { crate::ffi_sys::niji_sys_readlinkat(AT_FDCWD, link.as_ptr().cast(), buf.as_mut_ptr().cast(), i64::try_from(PATH_MAX).unwrap_or(0)) };
    let Some(n) = usize::try_from(n).ok().filter(|&n| n > 0 && n < PATH_MAX) else { return false };
    let Some(end) = buf.get_mut(n) else { return false };
    *end = 0;
    if !path_trusted(buf, n, st) {
        return false;
    }
    let path = buf.get(..n).unwrap_or(&[]);
    search(path, rest)
}

/// Walk every ancestor directory of `buf[..n]` (NUL-terminated at `buf[n]`) from `/` with
/// `O_DIRECTORY | O_NOFOLLOW`, checking each via `fstat`. Returns the open immediate parent
/// directory descriptor and the start offset of the final leaf component, or `None` on failure.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn open_trusted_parent(buf: &mut [u8], n: usize) -> Option<(i64, usize)> {
    if n < 2 || buf.first() != Some(&b'/') {
        return None;
    }
    let mut dirfd =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `openat(2)`.
        unsafe { crate::ffi_sys::niji_sys_openat(
        AT_FDCWD,
        c"/".as_ptr().cast(),
        i64::from(O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC),
        0,
    ) };
    if dirfd < 0 {
        return None;
    }
    if !fstat(dirfd).is_some_and(|s| trust::dir_trusted(s.mode, s.uid)) {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(dirfd) };
        return None;
    }
    let mut start = 1usize;
    while let Some(rel) = buf.get(start..n).and_then(|s| s.iter().position(|&b| b == b'/')) {
        let slash = start.saturating_add(rel);
        let comp = buf.get(start..slash).unwrap_or(&[]);
        if comp.is_empty() || comp == b"." || comp == b".." {
            let _ =
                // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
                unsafe { crate::ffi_sys::niji_sys_close(dirfd) };
            return None;
        }
        let Some(sep) = buf.get_mut(slash) else {
            let _ =
                // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
                unsafe { crate::ffi_sys::niji_sys_close(dirfd) };
            return None;
        };
        *sep = 0;
        let next = match buf.get(start..=slash) {
            Some(c) =>
                // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `openat(2)`.
                unsafe { crate::ffi_sys::niji_sys_openat(
                dirfd,
                c.as_ptr().cast(),
                i64::from(O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC),
                0,
            ) },
            None => -1,
        };
        if let Some(sep) = buf.get_mut(slash) {
            *sep = b'/';
        }
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(dirfd) };
        if next < 0 {
            return None;
        }
        if !fstat(next).is_some_and(|s| trust::dir_trusted(s.mode, s.uid)) {
            let _ =
                // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
                unsafe { crate::ffi_sys::niji_sys_close(next) };
            return None;
        }
        dirfd = next;
        start = slash.saturating_add(1);
    }
    let leaf = buf.get(start..n).unwrap_or(&[]);
    if leaf.is_empty() || leaf == b"." || leaf == b".." {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(dirfd) };
        return None;
    }
    Some((dirfd, start))
}

/// Walk `buf[..n]` (NUL-terminated at `buf[n]`) from `/` component-by-component with
/// `O_DIRECTORY | O_NOFOLLOW`, checking every ancestor directory via `fstat` and verifying on the
/// open parent directory descriptor that the final non-symlink entry still identifies `st`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn path_trusted(buf: &mut [u8], n: usize, st: &Stat) -> bool {
    let Some((dirfd, start)) = open_trusted_parent(buf, n) else { return false };
    let ok = buf.get(start..=n).and_then(|p| stat_at(dirfd, p, AT_SYMLINK_NOFOLLOW)).is_some_and(|p| {
        p.dev == st.dev && p.ino == st.ino && trust::object_trusted(p.mode, p.uid)
    });
    let _ =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
        unsafe { crate::ffi_sys::niji_sys_close(dirfd) };
    ok
}

/// The fragments: the administrator's directory, then the vendor's, each only when trusted. A
/// vendor fragment is passed over when the administrator's directory has an entry of its name,
/// whatever that entry is (a mask needs no trust: it can only refuse).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn search(path: &[u8], bufs: &mut [u8]) -> bool {
    let admin = open_dir(exec_list::ADMIN_DIR, path);
    let mut yes = admin.is_some_and(|(fd, ok)| ok && scan(fd, exec_list::ADMIN_DIR, path, None, bufs));
    if !yes
        && let Some((fd, ok)) = open_dir(exec_list::VENDOR_DIR, path) {
            yes = ok && scan(fd, exec_list::VENDOR_DIR, path, admin.map(|a| a.0), bufs);
            let _ =
                // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
                unsafe { crate::ffi_sys::niji_sys_close(fd) };
        }
    if let Some((fd, _)) = admin {
        let _ =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
            unsafe { crate::ffi_sys::niji_sys_close(fd) };
    }
    yes
}

/// The directory `dir` (NUL-terminated) opened, and whether it is trusted; `None` when it cannot
/// be opened as a directory.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn open_dir(dir: &[u8], program: &[u8]) -> Option<(i64, bool)> {
    let fd =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `openat(2)`.
        unsafe { crate::ffi_sys::niji_sys_openat(AT_FDCWD, dir.as_ptr().cast(), i64::from(O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC), 0) };
    if fd < 0 {
        return None;
    }
    let st = fstat(fd);
    let ok = st.is_some_and(|s| trust::dir_trusted(s.mode, s.uid));
    if let Some((s, why)) = st.and_then(|s| trust::dir_refusal(s.mode, s.uid).map(|w| (s, w))) {
        // An ignored directory refuses the object, as before; the report is the new part.
        report(&s, why, dir.strip_suffix(b"\0").unwrap_or(dir), program);
    }
    Some((fd, ok))
}

/// Report that the allowlist's file `file` (a fragment or a directory), version `st`, was ignored
/// for `why`, for the object `program` (D-X.254, D-X.271). The loader's `LD_DEBUG=trust` line is
/// not read here (TF-3's); this runs only in a process that is not secure.
#[cold]
#[inline(never)]
fn report(st: &Stat, why: trust::Reason, file: &[u8], program: &[u8]) {
    let id = trust::Identity {
        dev: st.dev,
        ino: st.ino,
        size: u64::try_from(st.size).unwrap_or(0),
        mtime: (st.mtime.sec, st.mtime.nsec),
        ctime: (st.ctime.sec, st.ctime.nsec),
    };
    super::trusted::report_ignored(trust::Kind::ExecList, &id, why, file, program, false, false);
}

/// [`report`] for the refused fragment `name` of `dir`; its path is built in the read buffer,
/// which a refused fragment does not need.
#[cold]
#[inline(never)]
fn report_fragment(st: &Stat, why: trust::Reason, dir: &[u8], name: &[u8], program: &[u8], chunk: &mut [u8]) {
    let (dir, mut n) = (dir.strip_suffix(b"\0").unwrap_or(dir), 0usize);
    for part in [dir, b"/", name] {
        for &b in part {
            if let Some(slot) = chunk.get_mut(n) {
                *slot = b;
                n = n.saturating_add(1);
            }
        }
    }
    report(st, why, chunk.get(..n).unwrap_or(&[]), program);
}

/// Whether a fragment `*.conf` of the open directory `dirfd` (`dir`, for the log) lists `path`,
/// those named in `shadow` (the administrator's directory) passed over.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn scan(dirfd: i64, dir: &[u8], path: &[u8], shadow: Option<i64>, bufs: &mut [u8]) -> bool {
    let (dents, chunk) = bufs.split_at_mut(DENTS);
    loop {
        let n =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `getdents64(2)`.
            unsafe { crate::ffi_sys::niji_sys_getdents64(dirfd, dents.as_mut_ptr().cast(), i64::try_from(dents.len()).unwrap_or(0)) };
        let Some(n) = usize::try_from(n).ok().filter(|&n| n > 0) else { return false };
        let mut off = 0usize;
        while off < n {
            // `linux_dirent64`: d_ino (8), d_off (8), d_reclen (2), d_type (1), d_name.
            let Some(rec) = dents.get(off..n) else { return false };
            let reclen = usize::from(u16::from_ne_bytes([rec.get(16).copied().unwrap_or(0), rec.get(17).copied().unwrap_or(0)]));
            let Some(name_z) = rec.get(19..reclen) else { return false };
            let Some(len) = name_z.iter().position(|&b| b == 0) else { return false };
            off = off.saturating_add(reclen);
            let (name, name_z) = (name_z.get(..len).unwrap_or(&[]), name_z.get(..=len).unwrap_or(&[]));
            if !exec_list::is_fragment_name(name) || shadow.is_some_and(|s| present(s, name_z)) {
                continue;
            }
            if fragment_lists(dirfd, dir, name, name_z, path, chunk) {
                log_acceptance(path, dir, name, chunk);
                return true;
            }
        }
    }
}

/// Whether the open directory `dirfd` has an entry `name_z` (NUL-terminated) of any kind; only a
/// missing entry is absent.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn present(dirfd: i64, name_z: &[u8]) -> bool {
    let mut st = Stat::default();
    // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `newfstatat(2)`.
    let rc = unsafe { crate::ffi_sys::niji_sys_newfstatat(dirfd, name_z.as_ptr().cast(), core::ptr::from_mut(&mut st).cast::<c_void>(), i64::from(AT_SYMLINK_NOFOLLOW)) };
    rc != NO_ENTRY
}

/// Whether fragment `name_z` of `dirfd` is a trusted regular file (not a symlink: its directory
/// is the one checked) with a line equal to `path`. Opened without blocking (a FIFO is no fragment).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn fragment_lists(dirfd: i64, dir: &[u8], name: &[u8], name_z: &[u8], path: &[u8], chunk: &mut [u8]) -> bool {
    let fd =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `openat(2)`.
        unsafe { crate::ffi_sys::niji_sys_openat(dirfd, name_z.as_ptr().cast(), i64::from(O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC), 0) };
    if fd < 0 {
        return false;
    }
    let st = fstat(fd);
    let mut found = st.is_some_and(|s| file_trusted(&s));
    if let Some((s, why)) = st.and_then(|s| refusal(&s).map(|w| (s, w))) {
        report_fragment(&s, why, dir, name, path, chunk);
    }
    if found {
        let mut m = LineMatch::new(path);
        found = loop {
            let r =
                // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `read(2)`.
                unsafe { crate::ffi_sys::niji_sys_read(fd, chunk.as_mut_ptr().cast(), i64::try_from(chunk.len()).unwrap_or(0)) };
            match usize::try_from(r) {
                Ok(0) => break m.finish(),
                Ok(k) if m.feed(chunk.get(..k).unwrap_or(&[])) => break true,
                Ok(_) => {}
                Err(_) => break false,
            }
        };
    }
    let _ =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
        unsafe { crate::ffi_sys::niji_sys_close(fd) };
    found
}

/// `LD_DEBUG=execstack` (or `all`) in the environment the process started with
/// (`/proc/self/environ`): one line on standard error for an acceptance by the allowlist.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn log_acceptance(path: &[u8], dir: &[u8], name: &[u8], chunk: &mut [u8]) {
    let fd =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `openat(2)`.
        unsafe { crate::ffi_sys::niji_sys_openat(AT_FDCWD, c"/proc/self/environ".as_ptr().cast(), i64::from(O_RDONLY | O_CLOEXEC), 0) };
    if fd < 0 {
        return;
    }
    let mut v = EnvValue::<256>::new(b"LD_DEBUG");
    loop {
        let r =
            // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `read(2)`.
            unsafe { crate::ffi_sys::niji_sys_read(fd, chunk.as_mut_ptr().cast(), i64::try_from(chunk.len()).unwrap_or(0)) };
        match usize::try_from(r) {
            Ok(k) if k > 0 => v.feed(chunk.get(..k).unwrap_or(&[])),
            _ => break,
        }
    }
    let _ =
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
        unsafe { crate::ffi_sys::niji_sys_close(fd) };
    if v.value().is_some_and(exec_list::debug_asks) {
        let dir = dir.strip_suffix(b"\0").unwrap_or(dir);
        for part in [&b"ld.so: execstack: "[..], path, b": accepted, listed in ", dir, b"/", name, b"\n"] {
            write_all(2, part);
        }
    }
}

/// `/proc/self/fd/<fd>`, NUL-terminated, in `out`.
fn fd_link(fd: i32, out: &mut [u8; 32]) -> &[u8] {
    let head = b"/proc/self/fd/";
    let mut digits = [0u8; 10];
    let mut v = u32::try_from(fd).unwrap_or(0);
    let mut k = digits.len();
    loop {
        k = k.saturating_sub(1);
        if let Some(d) = digits.get_mut(k) {
            *d = b'0'.wrapping_add(u8::try_from(v % 10).unwrap_or(0));
        }
        v /= 10;
        if v == 0 || k == 0 {
            break;
        }
    }
    let parts = [&head[..], digits.get(k..).unwrap_or(&[]), b"\0"];
    let mut n = 0usize;
    for b in parts.iter().flat_map(|p| p.iter()) {
        if let Some(slot) = out.get_mut(n) {
            *slot = *b;
            n = n.saturating_add(1);
        }
    }
    out.get(..n).unwrap_or(&[])
}

/// Whether the open file `st` is a trusted file of the allowlist's kind: this check never runs in a
/// secure process, and only root counts (the real user and the loader's owner are not asked).
fn file_trusted(st: &Stat) -> bool {
    refusal(st).is_none()
}

/// What the verdict is given of a fragment.
fn fragment_facts(st: &Stat) -> trust::Facts {
    trust::Facts { mode: st.mode, uid: st.uid, size: st.size, id: trust::Identity::default() }
}

/// Root only: the real user is never admitted (`secure`), and no loader owner is known.
fn root_only() -> trust::RootOnly {
    trust::RootOnly::root_only()
}

/// Why the verdict ignores the fragment `st`, if it does.
fn refusal(st: &Stat) -> Option<trust::Reason> {
    match trust::verdict(trust::Kind::ExecList, &fragment_facts(st), root_only()) {
        trust::Verdict::Use => None,
        trust::Verdict::Ignored(why) => Some(why),
    }
}

/// `fstat(fd)`.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn fstat(fd: i64) -> Option<Stat> {
    let mut st = Stat::default();
    (
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `fstat(2)`.
        unsafe { crate::ffi_sys::niji_sys_fstat(fd, core::ptr::from_mut(&mut st).cast::<c_void>()) } == 0).then_some(st)
}

/// `fstatat(dirfd, path, flags)`, `path` NUL-terminated.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn stat_at(dirfd: i64, path: &[u8], flags: u32) -> Option<Stat> {
    let mut st = Stat::default();
    (
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `newfstatat(2)`.
        unsafe { crate::ffi_sys::niji_sys_newfstatat(dirfd, path.as_ptr().cast(), core::ptr::from_mut(&mut st).cast::<c_void>(), i64::from(flags)) } == 0).then_some(st)
}

/// COMPAT-19 at start, the allowlist accepted the program or a start-up dependency (`link`, on its
/// shadow-stack branch, after relocation and before any initialiser): the main stack becomes
/// executable, and the C library's thread stacks through a start object's `__niji_stack_exec`
/// (`objs` and their symbol tables `syms`; `sp` the initial stack, `page` the page size). The C
/// library's function only takes its thread-list lock, sets its flag and walks the list, which is
/// empty before its start.
#[cold]
#[inline(never)]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(super) fn listed_at_start(objs: &[niji_ld::reloc::Obj<'static>], syms: &[Object<'_>], sp: usize, page: u64) {
    let argc = usize::try_from(stack_word(sp)).unwrap_or(0);
    let mut auxv = sp.wrapping_add(argc.wrapping_add(2).wrapping_mul(8));
    while stack_word(auxv) != 0 {
        auxv = auxv.wrapping_add(8);
    }
    exec_main_stack(auxv.wrapping_add(8), page);
    let req = Request::new(start::private::STACK_EXEC, Want::Version(start::private::NODE));
    let found = objs.iter().zip(syms).find_map(|(o, s)| s.lookup(&req).ok().flatten().map(|d| o.bias.wrapping_add(d.st.value)));
    if let Some(f) = found.and_then(|a| usize::try_from(a).ok()) {
        let _ =
            // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
            unsafe { crate::ffi::niji_machine_call3(f, 0, 0, 0) };
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects)]
mod tests {
    use super::open_trusted_parent;

    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn check_parent(path: &[u8]) -> bool {
        let mut buf = vec![0u8; path.len().saturating_add(1)];
        buf[..path.len()].copy_from_slice(path);
        if let Some((fd, _)) = open_trusted_parent(&mut buf, path.len()) {
            let _ =
                // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `close(2)`.
                unsafe { crate::ffi_sys::niji_sys_close(fd) };
            true
        } else {
            false
        }
    }

    /// no spec clause (COMPAT-19 allowlist ancestor validation): malformed, relative, traversal,
    /// and world-writable-ancestor paths are rejected cleanly without TOCTOU; a path whose
    /// ancestors are all root-owned and non-writable (`/usr/lib/...`) is accepted.
    #[test]
    fn path_trusted_rejects_bad_and_untrusted_ancestors() {
        for bad in [&b""[..], b"/", b"rel/path", b"//usr/lib/x", b"/usr/../lib/x", b"/usr/./lib/x", b"/usr/lib/"] {
            assert!(!check_parent(bad), "must reject {:?}", String::from_utf8_lossy(bad));
        }
        assert!(check_parent(b"/usr/lib/x"), "trusted system ancestors must be accepted");
        // A path under /tmp (mode 01777, world-writable ancestor) is rejected at the ancestor check.
        let d = std::env::temp_dir().join(format!("niji-exec-anc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("obj.so");
        std::fs::write(&f, b"x").unwrap();
        assert!(!check_parent(f.as_os_str().as_encoded_bytes()), "path under writable temp dir must be rejected");
        let _ = std::fs::remove_dir_all(&d);
    }
}
