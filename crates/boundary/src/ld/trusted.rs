//! The one way the loader (and, after TF-5/TF-6, the locale and zone code) gets a view of a system
//! file it acts on without being told (D-X.254, TRUSTED-FILES-DESIGN): open it, `fstat` the open
//! descriptor, ask the pure policy [`niji_ld::trust::verdict`], and map it only when the verdict
//! is `Use`. `cargo xtask static` forbids `open_whole` and a mapping of a constant system path
//! anywhere else (allow-list rows until the readers move here).

use core::ffi::c_void;
use niji_kernel::uapi::{O_CLOEXEC, O_NOCTTY, O_NONBLOCK, O_RDONLY, Stat};
pub(super) use niji_ld::trust::Reason;
use niji_ld::trust::{self, Facts, Identity, Kind, Unmapped, Verdict, Who};
use crate::conv;
use super::image::{AT_FDCWD, map_view, unmap_view};

/// What [`open_trusted`] found.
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
///
/// The owner clause asks `unmapped` (D-X.281: the overflow ID, proven outside every `uid_map`
/// range) and `loader_owner` only when root and the real user did not match, each at most once.
pub(super) fn open_trusted(kind: Kind, path: &[u8], secure: bool, real_uid: u32, loader_owner: impl FnOnce() -> Option<u32>, unmapped: impl FnOnce(u32) -> Option<Unmapped>) -> Opened {
    let fd = crate::ffi_sys::niji_sys_openat(AT_FDCWD, path.as_ptr().cast(), i64::from(O_RDONLY | O_NONBLOCK | O_NOCTTY | O_CLOEXEC), 0);
    if fd < 0 {
        return Opened::Absent;
    }
    let mut st = Stat::default();
    if crate::ffi_sys::niji_sys_fstat(fd, core::ptr::from_mut(&mut st).cast::<c_void>()) != 0 {
        let _ = crate::ffi_sys::niji_sys_close(fd);
        return Opened::Absent;
    }
    if st.size == 0 && st.mode & trust::S_IFMT == trust::S_IFREG {
        // An empty file is as good as none (never reported).
        let _ = crate::ffi_sys::niji_sys_close(fd);
        return Opened::Absent;
    }
    let id = identity(&st);
    let facts = Facts { mode: st.mode, uid: st.uid, size: st.size, id };
    let who = Who { secure, real_uid: || real_uid, loader_owner, unmapped_owner: unmapped };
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

/// The owner of the file the kernel ran as the loader (M2): the `PT_INTERP` path of the program
/// as written (`path_addr`), or `/proc/self/exe` when the loader was run as a command (0); never
/// `AT_EXECFN` or `argv[0]`. `None` on any failure, and when that owner is the overflow user ID
/// the user namespace shows for an unmapped one (the overflow rule admits it, in a process that
/// is not secure, and only when no `uid_map` range covers it).
fn loader_owner(path_addr: usize) -> Option<u32> {
    let path: *const c_void = if path_addr == 0 { c"/proc/self/exe".as_ptr().cast() } else { core::ptr::with_exposed_provenance(path_addr) };
    let mut st = Stat::default();
    if crate::ffi_sys::niji_sys_newfstatat(AT_FDCWD, path, core::ptr::from_mut(&mut st).cast::<c_void>(), 0) != 0 {
        return None;
    }
    unmapped_owner(st.uid).is_none().then_some(st.uid)
}

fn unmapped_owner(uid: u32) -> Option<Unmapped> {
    niji::time::unmapped_owner(&crate::sys::CSys, uid)
}

/// Whether `LD_DEBUG` (the start's environment at `envp`) asks for the `trust` category.
fn debug_trust(envp: usize) -> bool {
    envp != 0 && super::entry::env_entries(envp).find_map(|e| niji_ld::start::value_of(e, b"LD_DEBUG")).is_some_and(|v| niji_ld::exec_list::debug_asks_for(v, b"trust"))
}

/// The view of the system file `path` (NUL-terminated, of `kind`) the loader acts on, and its
/// version, or `None` (absent, or ignored: the reader goes on as with no file, and the report is
/// made). The one entry the loader's readers use (D-X.254, M1/M2).
pub(super) fn system_file(kind: Kind, path: &[u8]) -> Option<(&'static [u8], Identity)> {
    let (secure, real_uid, interp, envp, name) = super::state::trust_facts();
    match open_trusted(kind, path, secure, real_uid, || loader_owner(interp), unmapped_owner) {
        Opened::Mapped(f, id) => Some((f, id)),
        Opened::Absent => None,
        Opened::Ignored(why, id) => {
            report_system_file(kind, &id, why, path, name, secure, envp);
            None
        }
    }
}

/// Report an ignored system file (cold): the record, and the `LD_DEBUG=trust` line in a process
/// that is not secure.
#[cold]
#[inline(never)]
fn report_system_file(kind: Kind, id: &Identity, why: Reason, path: &[u8], name: usize, secure: bool, envp: usize) {
    let program = if name == 0 { &b"the program"[..] } else { super::io::c_string(name) };
    let file = path.split_last().map_or(path, |(_, p)| p);
    report_ignored(kind, id, why, file, program, secure, !secure && debug_trust(envp));
}

/// Report a file that passed the verdict and failed its parse, and give its view back.
pub(super) fn malformed(kind: Kind, id: &Identity, view: &'static [u8], path: &[u8]) {
    let (secure, _, _, envp, name) = super::state::trust_facts();
    discard(view);
    report_system_file(kind, id, Reason::Malformed, path, name, secure, envp);
}

/// The `DT_SONAME` of the object file `file`, when it has one.
pub(super) fn soname_of_view(file: &'static [u8]) -> Option<&'static [u8]> {
    super::image::dynamic_of(file).and_then(|d| super::image::dyn_string(&d, niji_ld::elf::dt::SONAME))
}

/// Report a shared object the search found (`st` is its `fstat`, `path` NUL-terminated) and did not
/// use, for `why` ([`Reason::Soname`]: the cache's entry names another object than the name looked
/// up; [`Reason::Writable`]: a secure process refuses a library others can write).
#[cold]
#[inline(never)]
pub(super) fn report_binding(st: &Stat, path: &[u8], why: Reason) {
    let (secure, _, _, envp, name) = super::state::trust_facts();
    report_system_file(Kind::Library, &identity(st), why, path, name, secure, envp);
}

/// Give back a view [`open_trusted`] returned that its reader rejected after parsing it.
pub(super) fn discard(file: &'static [u8]) {
    unmap_view(file.as_ptr().expose_provenance(), file.len());
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::{Opened, open_trusted};
    use niji_ld::trust::{Kind, Reason};
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::Path;

    /// `open_trusted` of `p` as the current user (so only the type, mode and size clauses decide).
    fn open(kind: Kind, p: &Path) -> Opened {
        let mut z = p.as_os_str().as_encoded_bytes().to_vec();
        z.push(0);
        let uid = std::fs::metadata("/proc/self").unwrap().uid();
        open_trusted(kind, &z, false, uid, || None, |_| None)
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
