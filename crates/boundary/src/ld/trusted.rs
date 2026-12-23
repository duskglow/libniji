//! The loader's door to the shared trusted-file open ([`crate::trusted`], D-X.254,
//! TRUSTED-FILES-DESIGN): its own view mapper (the start's view arena) and the descriptor-free
//! unmap. `cargo xtask static` forbids `open_whole` and a mapping of a constant system path
//! anywhere else (allow-list rows until the loader's readers move here).

use core::ffi::c_void;
use niji_kernel::uapi::Stat;
pub(super) use niji_ld::trust::Reason;
use niji_ld::trust::{self, Identity, Kind, OwnerMap, Who};
use super::image::{AT_FDCWD, map_view, unmap_view};
pub(crate) use crate::trusted::{Opened, report_ignored};

/// Open the NUL-terminated `path` (a file of `kind`) and return a read-only view when the
/// policy trusts it for the process ([`crate::trusted::open_judged`]): `Kind::Preload` is copied
/// into read-only anonymous memory so in-place truncation cannot raise `SIGBUS`; other kinds use
/// the loader's file-backed view mapper.
///
/// The owner clause asks `owner_map` (D-X.281: an owner, the overflow ID, proven outside every `uid_map`
/// range) and `loader_owner` only when root and the real user did not match, each at most once.
pub(super) fn open_trusted(kind: Kind, path: &[u8], secure: bool, real_uid: u32, loader_owner: impl FnOnce() -> Option<u32>, owner_map: impl FnOnce(u32) -> OwnerMap) -> Opened {
    let who = Who { secure, real_uid: || real_uid, loader_owner, owner_map };
    crate::trusted::open_judged(path, |facts| trust::verdict(kind, facts, who), |fd, len| {
        if kind == Kind::Preload {
            crate::trusted::copy_exact(niji_kernel::fd::Fd::new(fd), len).ok()
        } else {
            map_view(fd, len).ok()
        }
    })
}

/// The owner of the file the kernel ran as the loader (M2): the `PT_INTERP` path of the program
/// as written (`path_addr`), or `/proc/self/exe` when the loader was run as a command (0); never
/// `AT_EXECFN` or `argv[0]`.
///
/// `None` on any failure, when that owner is the overflow user ID shown for an unmapped owner
/// (the overflow rule covers it, outside secure mode only), and when whether it is mapped cannot
/// be told (D-X.1008). A root-owned loader reads no /proc file ([`trust::loader_owner_of`]);
/// otherwise the loader reads the overflow ID at most once (`niji::time::OverflowUid`, D-X.1007).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn loader_owner(path_addr: usize) -> Option<u32> {
    let path: *const c_void = if path_addr == 0 { c"/proc/self/exe".as_ptr().cast() } else { core::ptr::with_exposed_provenance(path_addr) };
    let mut st = Stat::default();
    if
        // UNSAFE(extern) SAFETY: loader supplies valid pointers, buffers, or mapping bounds for `newfstatat(2)`.
        unsafe { crate::ffi_sys::niji_sys_newfstatat(AT_FDCWD, path, core::ptr::from_mut(&mut st).cast::<c_void>(), 0) } != 0 {
        return None;
    }
    trust::loader_owner_of(st.uid, owner_map)
}

fn owner_map(uid: u32) -> OwnerMap {
    niji::time::owner_map(&crate::sys::CSys, uid)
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
    match open_trusted(kind, path, secure, real_uid, || loader_owner(interp), owner_map) {
        Opened::Mapped(f, id) => Some((f, id)),
        Opened::Absent | Opened::Unmapped => None,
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
    report_system_file(Kind::Library, &crate::trusted::identity(st), why, path, name, secure, envp);
}

/// Give back a view [`open_trusted`] returned that its reader rejected after parsing it.
pub(super) fn discard(file: &'static [u8]) {
    unmap_view(file.as_ptr().expose_provenance(), file.len());
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::{Opened, open_trusted};
    use niji_ld::trust::{Kind, OwnerMap, Reason};
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::Path;

    /// `open_trusted` of `p` as the current user (so only the type, mode and size clauses decide).
    fn open(kind: Kind, p: &Path) -> Opened {
        let mut z = p.as_os_str().as_encoded_bytes().to_vec();
        z.push(0);
        let uid = std::fs::metadata("/proc/self").unwrap().uid();
        open_trusted(kind, &z, false, uid, || None, |_| OwnerMap::Unknown)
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

    fn vma_at(at: usize) -> Option<(String, String)> {
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
        for line in maps.lines() {
            let mut parts = line.split_whitespace();
            let range = parts.next()?;
            let (lo, hi) = range.split_once('-')?;
            let lo = usize::from_str_radix(lo, 16).ok()?;
            let hi = usize::from_str_radix(hi, 16).ok()?;
            if (lo..hi).contains(&at) {
                let perms = parts.next()?.to_owned();
                let _off = parts.next()?;
                let _dev = parts.next()?;
                let inode = parts.next()?.to_owned();
                return Some((perms, inode));
            }
        }
        None
    }

    /// Clauses: no spec clause (in-place truncation hardening for `/etc/ld.so.preload`).
    /// `Kind::Preload` copies into read-only anonymous memory so truncating the backing file after
    /// open cannot raise `SIGBUS` when reading later pages.
    #[test]
    fn preload_open_uses_anonymous_copy_immune_to_truncation() {
        let d = std::env::temp_dir().join(format!("niji-trusted-preload-copy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let preload = d.join("ld.so.preload");
        let body: Vec<u8> = b"/usr/lib/libexample.so\n".iter().copied().cycle().take(8192).collect();
        std::fs::write(&preload, &body).unwrap();
        std::fs::set_permissions(&preload, std::fs::Permissions::from_mode(0o644)).unwrap();

        let Opened::Mapped(bytes, _) = open(Kind::Preload, &preload) else {
            panic!("trusted preload file must load");
        };
        assert_eq!(bytes.len(), body.len());
        let (perms, inode) = vma_at(bytes.as_ptr().expose_provenance()).expect("preload mapping present");
        assert_eq!(perms, "r--p", "preload mapping must be read-only private");
        assert_eq!(inode, "0", "preload mapping must be anonymous, not file-backed");
        // Truncate the backing file in place before reading all pages of the returned slice.
        std::fs::write(&preload, b"").unwrap();
        assert_eq!(bytes, body.as_slice());
        super::discard(bytes);
        let _ = std::fs::remove_dir_all(&d);
    }
}
