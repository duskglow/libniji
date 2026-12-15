//! Scratch paths for the tests: under the target directory (`CARGO_TARGET_TMPDIR`) unless a test
//! names another base. This is the one way a test makes a per-process file or directory: a
//! passing test removes it with whatever it holds when it is dropped, so repeated runs do not
//! grow `target/`; a failing test (the thread is unwinding from a panic) keeps it and prints its
//! path on stderr, so the failure can be inspected. Included with `#[path]` by the test files
//! that need it.
#![allow(dead_code)]

use std::ffi::CString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

static SEQ: AtomicU32 = AtomicU32::new(0);

/// A path of this process's own; what is there when it is dropped is removed.
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    /// A fresh path `<target>/tmp/niji-<tag>-<pid>-<n>` where nothing exists yet.
    pub(crate) fn path(tag: &str) -> Scratch {
        Scratch::path_in(Path::new(env!("CARGO_TARGET_TMPDIR")), tag)
    }

    /// The same under `base` (for example `/tmp` for a Unix socket, whose path must be short).
    pub(crate) fn path_in(base: &Path, tag: &str) -> Scratch {
        // The base may not exist (a CI role removes `target/tmp` before the run): make it, as `dir` does.
        let made = std::fs::create_dir_all(base);
        assert!(made.is_ok(), "scratch base {}: {made:?}", base.display());
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let p = base.join(format!("niji-{tag}-{}-{n}", std::process::id()));
        remove(&p);
        Scratch(p)
    }

    /// A fresh, empty, private (0700) directory with a SHORT path, for Unix-domain sockets: a
    /// socket's path must fit `sun_path` (108 bytes) and the checkout's path may be any length, so
    /// it is made under `/tmp` (not under the target directory), never relative to the tree.
    pub(crate) fn sock_dir(tag: &str) -> Scratch {
        use std::os::unix::fs::DirBuilderExt;
        let mut s = Scratch::path_in(Path::new("/tmp"), tag);
        let made = std::fs::DirBuilder::new().mode(0o700).create(&s.0);
        assert!(made.is_ok(), "socket directory {}: {made:?}", s.0.display());
        if let Ok(real) = s.0.canonicalize() {
            s.0 = real;
        }
        assert!(s.0.as_os_str().len() < 80, "socket directory {} leaves too little of sun_path", s.0.display());
        s
    }

    /// A fresh, empty directory under the target directory.
    pub(crate) fn dir(tag: &str) -> Scratch {
        Scratch::dir_in(Path::new(env!("CARGO_TARGET_TMPDIR")), tag)
    }

    /// A fresh, empty directory under `base` (for example the target directory itself, when a
    /// test needs its corpus outside `target/tmp`).
    pub(crate) fn dir_in(base: &Path, tag: &str) -> Scratch {
        let s = Scratch::path_in(base, tag);
        let made = std::fs::create_dir_all(&s.0);
        assert!(made.is_ok(), "scratch directory {}: {made:?}", s.0.display());
        s
    }

    /// Take charge of `p`, a path the caller chose (for example one a re-executed copy of the test
    /// shares, so its name cannot be per-process): removed on drop like any other scratch path.
    pub(crate) fn adopt(p: PathBuf) -> Scratch {
        Scratch(p)
    }

    /// The path as a C string.
    pub(crate) fn c(&self) -> CString {
        CString::new(self.0.clone().into_os_string().into_encoded_bytes()).unwrap_or_default()
    }

    /// The path as text (the tests' paths are ASCII).
    pub(crate) fn s(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl std::ops::Deref for Scratch {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for Scratch {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        release(&self.0);
    }
}

/// Write `bytes` to `p` with the mode of an installed system file, 0644, whatever the umask: libniji
/// ignores a trusted file (zone, locale, loader cache or preload file) its group or others can
/// write (D-X.254). The one way a test writes such a fixture.
pub(crate) fn write_system_file(p: &Path, bytes: impl AsRef<[u8]>) {
    let wrote = std::fs::write(p, bytes);
    assert!(wrote.is_ok(), "{}: {wrote:?}", p.display());
    system_modes(p);
}

/// Give `p` and, for a directory, everything under it (written by another program, such as
/// `localedef`) the modes of an installed tree: 0755 for directories, 0644 for files, links left
/// alone.
// FS-ORDER: every entry is visited; the order of visiting is irrelevant
pub(crate) fn system_modes(p: &Path) {
    let Ok(m) = std::fs::symlink_metadata(p) else { return };
    let mode = if m.is_dir() {
        for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
            system_modes(&e.path());
        }
        0o755
    } else if m.is_file() {
        0o644
    } else {
        return;
    };
    let set = std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode));
    assert!(set.is_ok(), "{}: {set:?}", p.display());
}

/// The target directory's scratch base (`CARGO_TARGET_TMPDIR`), made if it does not exist (a CI
/// role removes `target/tmp` before the run). The one place a test takes that base from.
pub(crate) fn base() -> PathBuf {
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let made = std::fs::create_dir_all(&base);
    assert!(made.is_ok(), "scratch base {}: {made:?}", base.display());
    base
}

/// What a scratch guard does when it goes out of scope, for the test files' own guard types too:
/// a passing test removes `p` with whatever it holds; a failing test (the thread is unwinding from
/// a panic) keeps it for inspection and says where it is.
pub(crate) fn release(p: &Path) {
    if std::thread::panicking() {
        if std::fs::symlink_metadata(p).is_ok() {
            eprintln!("scratch kept (the test failed): {}", p.display());
        }
        return;
    }
    remove(p);
}

/// Remove `p`, a file, link or directory tree; a directory a test made unreadable or unwritable
/// gets its owner's permissions back first.
pub(crate) fn remove(p: &Path) {
    if std::fs::remove_file(p).is_ok() || std::fs::remove_dir_all(p).is_ok() || std::fs::symlink_metadata(p).is_err() {
        return;
    }
    open_up(p);
    let _ = std::fs::remove_dir_all(p);
}

// FS-ORDER: restores permissions on every entry; the order of visiting is irrelevant
fn open_up(p: &Path) {
    if std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) {
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700));
        if let Ok(entries) = std::fs::read_dir(p) {
            for e in entries.flatten() {
                open_up(&e.path());
            }
        }
    }
}
