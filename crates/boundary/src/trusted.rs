//! The one way libniji gets a view of a system file it acts on without being told (D-X.254,
//! TRUSTED-FILES-DESIGN): open it, `fstat` the open descriptor, ask the pure policy
//! [`niji_trust::trust::verdict`], and map it only when the verdict is `Use`. The loader
//! (`ld::trusted`, which supplies its view mapper) and the locale reader share it, so the sequence,
//! the non-blocking open and the report exist once. `cargo xtask static` forbids `open_whole` and
//! a mapping of a constant system path anywhere else (allow-list rows until the readers move here).

use core::ffi::c_void;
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
    let r = niji::trust_report::Report { kind: kind.name().as_bytes(), key: id.key(kind), file, reason: why.name().as_bytes(), program };
    let _ = niji::trust_report::report(&crate::sys::CSys, &r, niji::trust_report::Setting { secure, debug });
}
