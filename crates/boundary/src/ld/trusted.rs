//! The one way the loader (and, after TF-5/TF-6, the locale and zone code) gets a view of a system
//! file it acts on without being told (D-X.254, TRUSTED-FILES-DESIGN): open it, `fstat` the open
//! descriptor, ask the pure policy [`niji_ld::trust::verdict`], and map it only when the verdict
//! is `Use`. `cargo xtask static` forbids `open_whole` and a mapping of a constant system path
//! anywhere else (allow-list rows until the readers move here).

use core::ffi::c_void;
use niji_kernel::uapi::{O_CLOEXEC, O_NOCTTY, O_NONBLOCK, O_RDONLY, Stat};
use niji_ld::trust::{self, Facts, Identity, Kind, Reason, Verdict, Who};
use crate::conv;
use super::image::{AT_FDCWD, map_view, unmap_view};

/// What [`open_trusted`] found.
// No caller yet: TF-3 (loader files), TF-5 (locale) and TF-6 (zone) switch the readers to it.
#[allow(dead_code)]
pub(super) enum Opened {
    /// No such file, one that could not be opened or mapped, or an empty one (never reported).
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
/// Opened without blocking (a FIFO or device is refused by its type, never waited for). A file
/// that cannot be opened or mapped, or is empty, is `Absent`, as it is for every reader today; the
/// descriptor is closed before returning, and the mapping outlives it.
#[allow(dead_code)]
pub(super) fn open_trusted<F: FnOnce() -> Option<u32>>(kind: Kind, path: &[u8], who: Who<F>) -> Opened {
    let fd = crate::ffi_sys::niji_sys_openat(AT_FDCWD, path.as_ptr().cast(), i64::from(O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC), 0);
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

/// Report that `file` (of `kind`, version `id`) was ignored for `reason`, as the loader does: the
/// datagram, the marker and the `LD_DEBUG=trust` line are `niji::trust_report`'s. `secure` is
/// `AT_SECURE`, `debug` whether `LD_DEBUG` names `trust`. Runs only after an `Ignored` verdict.
pub(super) fn report_ignored(kind: Kind, id: &Identity, why: Reason, file: &[u8], program: &[u8], secure: bool, debug: bool) {
    let r = niji::trust_report::Report { kind: kind.name().as_bytes(), key: id.key(kind), file, reason: why.name().as_bytes(), program };
    let _ = niji::trust_report::report(&crate::sys::CSys, &r, niji::trust_report::Setting { secure, debug });
}

/// Give back a view [`open_trusted`] returned that its reader rejected after parsing it.
#[allow(dead_code)]
pub(super) fn discard(file: &'static [u8]) {
    unmap_view(file.as_ptr().expose_provenance(), file.len());
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::{Opened, open_trusted};
    use niji_ld::trust::{Kind, Reason, Who};
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::Path;

    /// `open_trusted` of `p` as the current user (so only the type, mode and size clauses decide).
    fn open(kind: Kind, p: &Path) -> Opened {
        let mut z = p.as_os_str().as_encoded_bytes().to_vec();
        z.push(0);
        let uid = std::fs::metadata("/proc/self").unwrap().uid();
        open_trusted(kind, &z, Who { secure: false, real_uid: uid, loader_owner: || None, unmapped_owner: None })
    }

    fn refused(o: &Opened) -> Option<Reason> {
        match o {
            Opened::Ignored(r, _) => Some(*r),
            _ => None,
        }
    }

    /// no spec clause (D-X.254: the type clause is reached without waiting). A FIFO with no
    /// writer, a directory and a character device at the path are refused as not regular (the open
    /// of the FIFO does not block); an empty file is absent, a group-writable file is refused, and
    /// an ordinary file is mapped.
    #[test]
    fn open_refuses_without_waiting() {
        let d = std::env::temp_dir().join(format!("niji-trusted-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let fifo = d.join("fifo");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        assert_eq!(refused(&open(Kind::Cache, &fifo)), Some(Reason::NotRegular), "fifo");
        assert_eq!(refused(&open(Kind::Cache, &d)), Some(Reason::NotRegular), "directory");
        assert_eq!(refused(&open(Kind::Cache, Path::new("/dev/null"))), Some(Reason::NotRegular), "device");
        let empty = d.join("empty");
        std::fs::write(&empty, b"").unwrap();
        std::fs::set_permissions(&empty, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(open(Kind::Preload, &empty), Opened::Absent), "empty");
        let loose = d.join("loose");
        std::fs::write(&loose, b"x").unwrap();
        std::fs::set_permissions(&loose, std::fs::Permissions::from_mode(0o666)).unwrap();
        assert_eq!(refused(&open(Kind::Cache, &loose)), Some(Reason::Writable), "0666 file");
        std::fs::set_permissions(&loose, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(open(Kind::Cache, &loose), Opened::Mapped(b"x", _)), "ordinary file");
        let _ = std::fs::remove_dir_all(&d);
    }
}
