//! The loader's door to the shared trusted-file open ([`crate::trusted`], D-X.254,
//! TRUSTED-FILES-DESIGN): its own view mapper (the start's view arena) and the descriptor-free
//! unmap. `cargo xtask static` forbids `open_whole` and a mapping of a constant system path
//! anywhere else (allow-list rows until the loader's readers move here).

use niji_ld::trust::{self, Kind, Who};
use super::image::{map_view, unmap_view};
pub(crate) use crate::trusted::{Opened, report_ignored};

/// Open the NUL-terminated `path` (a file of `kind`) and map the whole file read-only when the
/// policy trusts it for `who` ([`crate::trusted::open_judged`], the loader's view mapper).
// The loader's files (TF-3) and the zone reader (TF-6) switch to it after the locale reader.
#[allow(dead_code)]
pub(super) fn open_trusted<F: FnOnce() -> Option<u32>>(kind: Kind, path: &[u8], who: Who<F>) -> Opened {
    crate::trusted::open_judged(path, |facts| trust::verdict(kind, facts, who), |fd, len| map_view(fd, len).ok())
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
