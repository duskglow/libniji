//! The one way the loader (and, after TF-5/TF-6, the locale and zone code) gets a view of a system
//! file it acts on without being told (D-X.254, TRUSTED-FILES-DESIGN): open it, `fstat` the open
//! descriptor, ask the pure policy [`niji_ld::trust::verdict`], and map it only when the verdict
//! is `Use`. `cargo xtask static` forbids `open_whole` and a mapping of a constant system path
//! anywhere else (allow-list rows until the readers move here).

use core::ffi::c_void;
use niji_kernel::uapi::{O_CLOEXEC, O_RDONLY, Stat};
use niji_ld::trust::{self, Facts, Identity, Kind, Reason, Verdict, Who};
use crate::conv;
use super::image::{AT_FDCWD, map_view, unmap_view};

/// What [`open_trusted`] found.
// No caller yet: TF-3 (loader files), TF-5 (locale) and TF-6 (zone) switch the readers to it.
#[allow(dead_code)]
pub(super) enum Opened {
    /// No such file (normal; never reported).
    Absent,
    /// A file that is not used, and the version that was refused (for the report).
    Ignored(Reason, Identity),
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

/// Open the NUL-terminated `path` (a file of `kind`) and map the whole file read-only when the
/// policy trusts it for `who`: one `openat`, one `fstat`, one `mmap`, one `close` (no `lseek`).
/// A file that cannot be opened or mapped is `Absent`, as it is for every reader today; the
/// descriptor is closed before returning, and the mapping outlives it.
#[allow(dead_code)]
pub(super) fn open_trusted<F: FnOnce() -> Option<u32>>(kind: Kind, path: &[u8], who: Who<F>) -> Opened {
    let fd = crate::ffi_sys::niji_sys_openat(AT_FDCWD, path.as_ptr().cast(), i64::from(O_RDONLY | O_CLOEXEC), 0);
    if fd < 0 {
        return Opened::Absent;
    }
    let mut st = Stat::default();
    if crate::ffi_sys::niji_sys_fstat(fd, core::ptr::from_mut(&mut st).cast::<c_void>()) != 0 {
        let _ = crate::ffi_sys::niji_sys_close(fd);
        return Opened::Absent;
    }
    let id = identity(&st);
    let facts = Facts { mode: st.mode, uid: st.uid, size: st.size, id };
    if let Verdict::Ignored(why) = trust::verdict(kind, &facts, who) {
        let _ = crate::ffi_sys::niji_sys_close(fd);
        return Opened::Ignored(why, id);
    }
    let len = usize::try_from(st.size).ok().filter(|&n| n > 0);
    let at = len.and_then(|len| map_view(i32::try_from(fd).unwrap_or(-1), len).ok());
    let _ = crate::ffi_sys::niji_sys_close(fd);
    let (Some(len), Some(at)) = (len, at) else { return Opened::Absent };
    // UNSAFE(slice): a file mapped read-only above, never unmapped while the slice is in use.
    #[allow(unsafe_code)]
    // SAFETY: `len` bytes from `at` are a private read-only mapping of the file, which the caller
    // keeps until the process exits or unmaps after its last use of the slice.
    let file = unsafe { conv::bytes_at(at, len) };
    Opened::Mapped(file, id)
}

/// Give back a view [`open_trusted`] returned that its reader rejected after parsing it.
#[allow(dead_code)]
pub(super) fn discard(file: &'static [u8]) {
    unmap_view(file.as_ptr().expose_provenance(), file.len());
}
