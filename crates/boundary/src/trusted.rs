//! The one way libniji gets a view of a system file it acts on without being told (D-X.254,
//! TRUSTED-FILES-DESIGN): open it, `fstat` the open descriptor, ask the pure policy
//! [`niji_trust::trust::verdict`], and map it only when the verdict is `Use`. The loader
//! (`ld::trusted`, which supplies its view mapper) and the locale reader share it, so the sequence,
//! the non-blocking open and the report exist once. `cargo xtask static` forbids `open_whole` and
//! a mapping of a constant system path anywhere else (allow-list rows until the readers move here).

use core::cell::Cell;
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
pub(crate) fn identity(st: &Stat) -> Identity {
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
    // Every way out closes `fd` at the one place below, so the start path holds one `close`.
    let found = 'judged: {
        if crate::ffi_sys::niji_sys_fstat(fd, core::ptr::from_mut(&mut st).cast::<c_void>()) != 0 {
            break 'judged Err(Opened::Absent);
        }
        if st.size == 0 && st.mode & S_IFMT == S_IFREG {
            // An empty file is as good as none (never reported).
            break 'judged Err(Opened::Absent);
        }
        let facts = Facts { mode: st.mode, uid: st.uid, size: st.size, id: identity(&st) };
        if let Verdict::Ignored(why) = judge(&facts) {
            break 'judged Err(Opened::Ignored(why, facts.id));
        }
        let len = usize::try_from(st.size).ok().filter(|&n| n > 0);
        match len {
            None => Err(Opened::Absent),
            Some(len) => match map(i32::try_from(fd).unwrap_or(-1), len) {
                None => Err(Opened::Unmapped),
                Some(at) => Ok((at, len)),
            },
        }
    };
    let _ = crate::ffi_sys::niji_sys_close(fd);
    let (at, len) = match found {
        Ok(f) => f,
        Err(o) => return o,
    };
    // UNSAFE(slice): a file mapped read-only above, never unmapped while the slice is in use.
    #[allow(unsafe_code)]
    // SAFETY: `len` bytes from `at` are a private read-only mapping of the file, which the caller
    // keeps until the process exits or unmaps after its last use of the slice.
    let file = unsafe { conv::bytes_at(at, len) };
    // Read from the `Stat` in memory, not kept in registers across the calls above: that spilled a second copy.
    Opened::Mapped(file, identity(core::hint::black_box(&st)))
}

/// Report that `file` (of `kind`, version `id`) was ignored for `reason`, as the loader does: the
/// datagram, the marker and the `LD_DEBUG=trust` line are `niji::trust_report`'s. `secure` is
/// `AT_SECURE`, `debug` whether `LD_DEBUG` names `trust`. Runs only after an `Ignored` verdict.
pub(crate) fn report_ignored(kind: Kind, id: &Identity, why: Reason, file: &[u8], program: &[u8], secure: bool, debug: bool) {
    let r = niji::trust_report::Report { what: b"ignored", kind: kind.name().as_bytes(), key: id.key(kind), file, reason: why.name().as_bytes(), program };
    let _ = niji::trust_report::report(&crate::sys::CSys, &r, niji::trust_report::Setting { secure, debug });
}

/// [`SEAL`]: the kernel version has not been read yet.
const SEAL_UNASKED: u8 = 0;
/// [`SEAL`]: the kernel is 6.10 or later; every seal asks the seccomp check first.
const SEAL_ON: u8 = 1;
/// [`SEAL`]: this process seals nothing more.
const SEAL_OFF: u8 = 2;

/// The first kernel version with `mseal`, 6.10 (`KERNEL_VERSION(6, 10, 0)`).
const MSEAL_KERNEL: u32 = 0x060a00;

niji_kernel::phase! { first_use(setlocale), zeroed;
    /// Whether this process seals. Off for good once the vDSO names a kernel before 6.10 (or no
    /// version), a seccomp filter was seen (a filter is never removed), or `mseal` failed with
    /// `ENOSYS` or `EPERM`. Only off is final: a filter can be installed after a seal, so each
    /// locale call that maps a file asks again, once (D-X.286). A `fork` child inherits it with the
    /// same kernel and filters.
    static SEAL: AtomicU8 = AtomicU8::new(SEAL_UNASKED);
}

/// Seal the read-only view `[addr, addr + len)` of the trusted file `path` the reader accepted and
/// keeps until exit (D-X.254, TRUSTED-FILES-THREAT-MODEL G2): exploit hardening, so no later
/// `mprotect`, `munmap` or `mremap` in the process changes it. Never a view libniji unmaps later
/// (the loader's cache and preload views, a `dlopen`'s cache view). Never an error to the program:
/// below Linux 6.10 (read from the vDSO, no system call) nothing is asked or called and nothing is
/// reported; a process under a seccomp filter seals nothing (a filter that does not list `mseal`
/// may kill the process at the call, before the kernel could answer), and that, or an `EPERM`, is
/// reported once ([`niji::trust_report::report_not_sealed`]); `ENOSYS` turns sealing off
/// silently. Any other failure leaves the view as it was. `unfiltered` is the calling locale
/// call's note (a filter belongs to a thread): set once this call found no filter, so the call's
/// other files are sealed without asking again.
#[inline(always)]
pub(crate) fn seal_kept(path: &[u8], addr: usize, len: usize, unfiltered: &Cell<bool>) {
    if SEAL.load(Relaxed) != SEAL_OFF {
        seal_now(path, addr, len, unfiltered);
    }
}

/// [`seal_kept`]'s calls, out of line and cold: once per process below Linux 6.10 (the version
/// read only), else once per newly mapped file until sealing is off.
#[cold]
#[inline(never)]
fn seal_now(path: &[u8], addr: usize, len: usize, unfiltered: &Cell<bool>) {
    if SEAL.load(Relaxed) == SEAL_UNASKED {
        if !crate::sys::kernel_version().is_some_and(|v| v >= MSEAL_KERNEL) {
            SEAL.store(SEAL_OFF, Relaxed);
            return;
        }
        let _ = SEAL.compare_exchange(SEAL_UNASKED, SEAL_ON, Relaxed, Relaxed);
    }
    seal_checked(path, addr, len, unfiltered);
}

/// The seccomp check and the `mseal` call, apart from [`seal_now`]'s version read so that a
/// kernel before 6.10 never runs (and the start-up layout never places) this code.
#[cold]
#[inline(never)]
fn seal_checked(path: &[u8], addr: usize, len: usize, unfiltered: &Cell<bool>) {
    if !unfiltered.get() {
        if niji::system::seccomp_filtered(&crate::sys::CSys) {
            seal_off(path, b"a seccomp filter is active");
            return;
        }
        unfiltered.set(true);
    }
    match crate::raw::mseal(addr, len) {
        Err(Errno::ENOSYS) => SEAL.store(SEAL_OFF, Relaxed),
        Err(Errno::EPERM) => seal_off(path, b"mseal refused"),
        _ => {}
    }
}

/// Turns sealing off for the process; the thread that does reports it, once.
#[cold]
#[inline(never)]
fn seal_off(path: &[u8], reason: &[u8]) {
    if SEAL.swap(SEAL_OFF, Relaxed) != SEAL_OFF {
        let _ = niji::trust_report::report_not_sealed(&crate::sys::CSys, path, reason, crate::process::secure());
    }
}
