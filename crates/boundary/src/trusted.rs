//! The one way libniji gets a view of a system file it acts on without being told (D-X.254,
//! TRUSTED-FILES-DESIGN): open it, `fstat` the open descriptor, ask the pure policy
//! [`niji_trust::trust::verdict`], and map it only when the verdict is `Use`. The loader
//! (`ld::trusted`, which supplies its view mapper) and the locale reader share it, so the sequence,
//! the non-blocking open and the report exist once. `cargo xtask static` forbids `open_whole` and
//! a mapping of a constant system path anywhere else (allow-list rows until the readers move here).

use core::ffi::c_void;
use core::sync::atomic::{AtomicU8, Ordering::Relaxed};
use niji::error::Errno;
use niji_kernel::uapi::{O_CLOEXEC, O_NOCTTY, O_NONBLOCK, O_RDONLY, Stat};
use niji_trust::trust::{Facts, Identity, Kind, Reason, S_IFMT, S_IFREG, Verdict};
use crate::conv;

/// `AT_FDCWD` (kernel UAPI `linux/fcntl.h`): a relative path is taken from the current directory.
const AT_FDCWD: i64 = -100;

/// What [`open_judged`] found.
pub(crate) enum Opened {
    /// No such file, one that could not be opened, or an empty one (never reported).
    Absent,
    /// A file that is not used, and the version that was refused (for the report; the locale
    /// reader reports from its judge, so it ignores the fields).
    Ignored(Reason, Identity),
    /// A file the policy trusts that could not be mapped (for want of memory or address space).
    Unmapped,
    /// The whole file, mapped read-only, and its version.
    Mapped(&'static [u8], Identity),
}

/// The version of the file `st` describes.
fn identity(st: &Stat) -> Identity {
    Identity {
        dev: st.dev,
        ino: st.ino,
        size: u64::try_from(st.size).unwrap_or(0),
        mtime: (st.mtime.sec, st.mtime.nsec),
        ctime: (st.ctime.sec, st.ctime.nsec),
    }
}

/// Open the NUL-terminated `path` and map the whole file read-only (`map(fd, len)`: its address)
/// when `judge`, the policy's answer for the file's `Facts`, says `Use`: one `openat`, one `fstat`,
/// one `mmap`, one `close` (no `lseek`). Opened without blocking (a FIFO or device is refused by
/// its type, never waited for). A file that cannot be opened or is empty is `Absent` (one that
/// cannot be mapped, `Unmapped`), as it is for every reader today; the descriptor is closed before
/// returning, and the mapping outlives it.
pub(crate) fn open_judged(path: &[u8], judge: impl FnOnce(&Facts) -> Verdict, map: impl FnOnce(i32, usize) -> Option<usize>) -> Opened {
    let fd = crate::ffi_sys::niji_sys_openat(AT_FDCWD, path.as_ptr().cast(), i64::from(O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC), 0);
    if fd < 0 {
        return Opened::Absent;
    }
    let mut st = Stat::default();
    if crate::ffi_sys::niji_sys_fstat(fd, core::ptr::from_mut(&mut st).cast::<c_void>()) != 0 {
        let _ = crate::ffi_sys::niji_sys_close(fd);
        return Opened::Absent;
    }
    if st.size == 0 && st.mode & S_IFMT == S_IFREG {
        // An empty file is as good as none (never reported).
        let _ = crate::ffi_sys::niji_sys_close(fd);
        return Opened::Absent;
    }
    let id = identity(&st);
    let facts = Facts { mode: st.mode, uid: st.uid, size: st.size, id };
    if let Verdict::Ignored(why) = judge(&facts) {
        let _ = crate::ffi_sys::niji_sys_close(fd);
        return Opened::Ignored(why, id);
    }
    let len = usize::try_from(st.size).ok().filter(|&n| n > 0);
    let at = len.and_then(|len| map(i32::try_from(fd).unwrap_or(-1), len));
    let _ = crate::ffi_sys::niji_sys_close(fd);
    let Some(len) = len else { return Opened::Absent };
    let Some(at) = at else { return Opened::Unmapped };
    // UNSAFE(slice): a file mapped read-only above, never unmapped while the slice is in use.
    #[allow(unsafe_code)]
    // SAFETY: `len` bytes from `at` are a private read-only mapping of the file, which the caller
    // keeps until the process exits or unmaps after its last use of the slice.
    let file = unsafe { conv::bytes_at(at, len) };
    Opened::Mapped(file, id)
}

/// Report that `file` (of `kind`, version `id`) was ignored for `reason`, as the loader does: the
/// datagram, the marker and the `LD_DEBUG=trust` line are `niji::trust_report`'s. `secure` is
/// `AT_SECURE`, `debug` whether `LD_DEBUG` names `trust`. Runs only after an `Ignored` verdict.
pub(crate) fn report_ignored(kind: Kind, id: &Identity, why: Reason, file: &[u8], program: &[u8], secure: bool, debug: bool) {
    let r = niji::trust_report::Report { what: b"ignored", kind: kind.name().as_bytes(), key: id.key(kind), file, reason: why.name().as_bytes(), program };
    let _ = niji::trust_report::report(&crate::sys::CSys, &r, niji::trust_report::Setting { secure, debug });
}

/// [`SEAL`] before the first view is sealed: the seccomp check has not been made.
const SEAL_UNASKED: u8 = 0;
/// [`SEAL`] once the process was found unfiltered: views are sealed.
const SEAL_ON: u8 = 1;
/// [`SEAL`] for the rest of the process: a filter was seen, or `mseal` was refused.
const SEAL_OFF: u8 = 2;

niji_kernel::phase! { first_use(setlocale), zeroed;
    /// Whether this process seals ([`SEAL_UNASKED`], [`SEAL_ON`] or [`SEAL_OFF`]). The seccomp
    /// check is made once, at the first view (ruling #12737); `ENOSYS` (a kernel before 6.10) or
    /// `EPERM` (a filter that fails the call) turns sealing off. A `fork` child inherits it with
    /// the same kernel and filters.
    static SEAL: AtomicU8 = AtomicU8::new(SEAL_UNASKED);
}

/// Seal the read-only view `[addr, addr + len)` of the trusted file `path` the reader accepted and
/// keeps until exit (D-X.254, TRUSTED-FILES-THREAT-MODEL G2): exploit hardening, so no later
/// `mprotect`, `munmap` or `mremap` in the process changes it. Never a view libniji unmaps later
/// (the loader's cache and preload views, a `dlopen`'s cache view). Never an error to the program:
/// a kernel without `mseal` pays one failed call and nothing is reported; a process under a
/// seccomp filter seals nothing (a filter that does not list `mseal` may kill the process at the
/// call, before the kernel could answer), and that, or an `EPERM`, is reported once
/// ([`niji::trust_report::report_not_sealed`]). Any other failure leaves the view as it was.
#[inline(always)]
pub(crate) fn seal_kept(path: &[u8], addr: usize, len: usize) {
    if SEAL.load(Relaxed) != SEAL_OFF {
        seal_now(path, addr, len);
    }
}

/// [`seal_kept`]'s calls, out of line and cold: on a kernel without `mseal`, or in a filtered
/// process, it runs once.
#[cold]
#[inline(never)]
fn seal_now(path: &[u8], addr: usize, len: usize) {
    if SEAL.load(Relaxed) == SEAL_UNASKED {
        if niji::system::seccomp_filtered(&crate::sys::CSys) {
            seal_off(path, b"a seccomp filter is active");
            return;
        }
        SEAL.store(SEAL_ON, Relaxed);
    }
    match crate::raw::mseal(addr, len) {
        Err(Errno::ENOSYS) => SEAL.store(SEAL_OFF, Relaxed),
        Err(Errno::EPERM) => seal_off(path, b"mseal refused"),
        _ => {}
    }
}

/// Turns sealing off for the process; the thread that does reports it, once.
fn seal_off(path: &[u8], reason: &[u8]) {
    if SEAL.swap(SEAL_OFF, Relaxed) != SEAL_OFF {
        let _ = niji::trust_report::report_not_sealed(&crate::sys::CSys, path, reason, crate::process::secure());
    }
}
