//! The report of a file libniji refused to trust (D-X.254, TRUSTED-FILES-DESIGN section 5): one
//! RFC 3164 datagram, `<PRI>niji-trust[PID]: ignored FILE (REASON) for PROGRAM`, sent once per
//! file version. The loader (its own raw calls, libc not yet up) and libc use this one function.
//!
//! The datagram goes from a private `SOCK_DGRAM | SOCK_CLOEXEC` socket to `/dev/log` with
//! `MSG_DONTWAIT | MSG_NOSIGNAL`: no `connect`, no retry, no wait; a full or absent logger drops
//! the record. The program's `openlog` state and descriptors are never touched, and the text holds
//! no file contents (control bytes of every field are shown as `?`, each field is capped).
//!
//! Once per version: in-process by a small table of keys; across unprivileged processes by the
//! marker `/dev/shm/niji-trust-<euid>-<kind>-<key>` made with `O_CREAT | O_EXCL | O_NOFOLLOW`,
//! 0600, empty (`EEXIST` on this euid's regular 0600 marker with one link means reported; any
//! other file there, a symbolic or hard link above all, does not silence). A dropped record
//! unlinks the marker this process made. Each name is bounded; the number of markers is not (one
//! per reported version) and tmpfs clears them at boot (R5 of TRUSTED-FILES-DESIGN section 8).
//! A secure process makes no marker and prints nothing. Nothing is sent while a seccomp filter is
//! active (the `Seccomp:` line of procfs, [`crate::system::seccomp_mode`]): a filter that kills
//! on `socket` would turn a report into a crash.
//! Everything here runs only after a verdict of "ignored": the common path pays nothing.

use crate::log::{PATH_LOG, sockaddr};
use crate::net::Text;
use core::sync::atomic::{AtomicU64, Ordering};
use niji_kernel::errno::Errno;
use niji_kernel::fd::Fd;
use niji_kernel::path::KStr;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{
    AF_UNIX, AT_SYMLINK_NOFOLLOW, MSG_DONTWAIT, MSG_NOSIGNAL, O_CLOEXEC, O_CREAT, O_EXCL, O_NOFOLLOW, O_WRONLY, S_IFMT, S_IFREG, SOCK_CLOEXEC, SOCK_DGRAM, Stat,
};

/// `LOG_AUTHPRIV | LOG_CRIT` (syslog(3): facility 10 << 3, severity 2): the restricted log, high severity.
pub const PRIORITY: u32 = (10 << 3) | 2;
/// The identifier of every record.
pub const IDENT: &[u8] = b"niji-trust";
/// The most bytes of FILE, and of PROGRAM, a record shows.
pub const FIELD_CAP: usize = 160;
/// Where unprivileged processes keep their markers.
pub const MARKER_DIR: &[u8] = b"/dev/shm";

/// What is reported: the pieces are plain bytes so the loader's types need not reach here.
#[derive(Clone, Copy, Debug)]
pub struct Report<'a> {
    /// The kind of file (`preload`, `cache`, ...).
    pub kind: &'a [u8],
    /// A hash of the kind and the identity of the file version (`Identity::key`); not zero.
    pub key: u64,
    /// The file's path.
    pub file: &'a [u8],
    /// Why it is ignored.
    pub reason: &'a [u8],
    /// The program (its path or name).
    pub program: &'a [u8],
}

/// How the process is placed: what decides who may be told what.
#[derive(Clone, Copy, Debug)]
pub struct Setting {
    /// `AT_SECURE`: no marker, no standard-error line.
    pub secure: bool,
    /// `LD_DEBUG=trust` (or `all`) was asked for: print the line on standard error (plain processes only).
    pub debug: bool,
}

/// What became of one report.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// This process reported this version already.
    SeenInProcess,
    /// A seccomp filter is active (or procfs says nothing): nothing sent, no marker made.
    Filtered,
    /// Another process of this user reported this version.
    SeenByMarker,
    /// The datagram was handed to the logger.
    Sent,
    /// The datagram could not be sent (no logger, a full queue): dropped.
    Dropped,
}

/// Keys this process has reported; zero is an empty slot. A full table counts as reported.
// MEMO(the report key: kind and file version): one record per version per process.
static SEEN: [AtomicU64; 32] = [const { AtomicU64::new(0) }; 32];

/// Whether `key` is new to this table (and is now recorded in it).
fn first_time(seen: &[AtomicU64], key: u64) -> bool {
    for slot in seen {
        match slot.compare_exchange(0, key, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return true,
            Err(k) if k == key => return false,
            Err(_) => {}
        }
    }
    false
}

/// Appends `s` capped at [`FIELD_CAP`], control bytes shown as `?`.
fn push_field<const N: usize>(t: &mut Text<N>, s: &[u8]) {
    for &c in s.iter().take(FIELD_CAP) {
        t.push(if c < 0x20 || c == 0x7f { b'?' } else { c });
    }
}

/// The datagram: `<PRI>niji-trust[PID]: ignored FILE (REASON) for PROGRAM` (every field capped:
/// it always fits).
fn line(r: &Report<'_>, pid: u32) -> Text<640> {
    let mut b = Text::<640>::new();
    b.push(b'<');
    b.push_dec(u64::from(PRIORITY));
    b.push(b'>');
    b.push_all(IDENT);
    b.push(b'[');
    b.push_dec(u64::from(pid));
    b.push_all(b"]: ignored ");
    push_field(&mut b, r.file);
    b.push_all(b" (");
    push_field(&mut b, r.reason);
    b.push_all(b") for ");
    push_field(&mut b, r.program);
    b
}

/// The marker's path (NUL-terminated) in `dir`; `None` when it does not fit.
fn marker_path(dir: &[u8], euid: u32, r: &Report<'_>) -> Option<Text<192>> {
    let mut m = Text::<192>::new();
    m.push_all(dir);
    m.push_all(b"/niji-trust-");
    m.push_dec(u64::from(euid));
    m.push(b'-');
    push_field(&mut m, r.kind);
    m.push(b'-');
    m.push_hex_fixed(r.key, 16, false);
    m.push(0);
    (!m.overflowed()).then_some(m)
}

/// Whether a marker with status `st` is this user's own: regular, owned by `euid`, mode 0600, one
/// link. Anything else (another user's file at this user's name, or another user's hard link to
/// one of this user's markers) does not silence.
fn owns_marker(st: &Stat, euid: u32) -> bool {
    st.mode & S_IFMT == S_IFREG && st.uid == euid && st.mode & 0o7777 == 0o600 && st.nlink == 1
}

/// Whether the marker `path` is this user's own ([`owns_marker`]); a symbolic link there never is.
fn marker_is_ours<S: Sys>(sys: &S, path: KStr<'_>, euid: u32) -> bool {
    sys.fstatat(Fd::CWD, path, AT_SYMLINK_NOFOLLOW).is_ok_and(|st| owns_marker(&st, euid))
}

/// What the marker says about one report.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Claim {
    /// This process made the marker (`O_EXCL`): unlink it when the record is lost.
    Made,
    /// No marker made and none of this user's there (no name, another file, an error): report.
    Unmarked,
    /// This user's own marker, made by an earlier report.
    Seen,
}

/// Make the marker `path` ([`marker_path`]) of the user `euid`.
fn claim_marker<S: Sys>(sys: &S, path: KStr<'_>, euid: u32) -> Claim {
    match sys.openat(Fd::CWD, path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600) {
        Ok(fd) => {
            let _ = sys.close(fd);
            Claim::Made
        }
        Err(Errno::EEXIST) if marker_is_ours(sys, path, euid) => Claim::Seen,
        Err(_) => Claim::Unmarked,
    }
}

fn send<S: Sys>(sys: &S, log: KStr<'_>, datagram: &[u8]) -> bool {
    let Ok(addr) = sockaddr(log) else { return false };
    let Ok(fd) = sys.socket(AF_UNIX, SOCK_DGRAM | SOCK_CLOEXEC, 0) else { return false };
    let sent = sys.sendto(fd, datagram, MSG_DONTWAIT | MSG_NOSIGNAL, Some(addr.as_bytes())).is_ok();
    let _ = sys.close(fd);
    sent
}

/// Report `r` as the system does: to `/dev/log`, markers in `/dev/shm`.
pub fn report<S: Sys>(sys: &S, r: &Report<'_>, how: Setting) -> Outcome {
    report_in(sys, PATH_LOG, MARKER_DIR, r, how)
}

/// [`report`] with the logger's socket and the markers' directory named (the tests' hook).
#[cfg(feature = "selftest")]
pub fn report_to<S: Sys>(sys: &S, log: KStr<'_>, marker_dir: &[u8], r: &Report<'_>, how: Setting) -> Outcome {
    report_in(sys, log, marker_dir, r, how)
}

fn report_in<S: Sys>(sys: &S, log: KStr<'_>, marker_dir: &[u8], r: &Report<'_>, how: Setting) -> Outcome {
    if !first_time(&SEEN, r.key) {
        return Outcome::SeenInProcess;
    }
    let text = line(r, u32::try_from(sys.getpid()).unwrap_or(0));
    if how.debug && !how.secure {
        let mut l = Text::<700>::new();
        l.push_all(b"niji: ");
        let from = text.as_bytes().iter().position(|&c| c == b'>').map_or(0, |i| i.saturating_add(1));
        l.push_all(text.as_bytes().get(from..).unwrap_or(&[]));
        l.push(b'\n');
        let _ = sys.write(Fd::new(2), l.as_bytes());
    }
    if crate::system::seccomp_mode(sys) != Some(0) {
        return Outcome::Filtered;
    }
    let euid = if how.secure { None } else { Some(sys.geteuid()) };
    let name = euid.and_then(|u| marker_path(marker_dir, u, r));
    let marker = name.as_ref().and_then(|m| KStr::from_nul_free_terminated(m.as_bytes()).ok());
    let claim = marker.zip(euid).map_or(Claim::Unmarked, |(path, u)| claim_marker(sys, path, u));
    if claim == Claim::Seen {
        return Outcome::SeenByMarker;
    }
    if send(sys, log, text.as_bytes()) {
        return Outcome::Sent;
    }
    // A lost record keeps no marker: a logger another user floods cannot silence later reports.
    // Only the marker this process made goes; in sticky /dev/shm no other user can swap that file.
    if let Some(path) = marker
        && claim == Claim::Made
    {
        let _ = sys.unlinkat(Fd::CWD, path, 0);
    }
    Outcome::Dropped
}

#[cfg(test)]
mod tests {
    use super::*;
    use niji_kernel::uapi::{S_IFDIR, S_IFLNK};

    /// no spec clause (D-X.254: the table says "new" once per key, and a full table says "seen").
    #[test]
    fn once_per_key() {
        let t = [const { AtomicU64::new(0) }; 2];
        assert!(first_time(&t, 7));
        assert!(!first_time(&t, 7));
        assert!(first_time(&t, 8));
        assert!(!first_time(&t, 9), "full");
    }

    /// no spec clause (RFC 3164 section 4: `<PRI>TAG[PID]: text`; D-X.254: no control bytes, capped fields).
    #[test]
    fn datagram_shape() {
        let big = [b'a'; 500];
        let r = Report { kind: b"cache", key: 1, file: b"/etc/x\ny\0z", reason: b"untrusted owner", program: &big };
        let l = line(&r, 42);
        let head = b"<82>niji-trust[42]: ignored /etc/x?y?z (untrusted owner) for ";
        assert!(l.as_bytes().starts_with(head));
        assert_eq!(l.as_bytes().len(), head.len() + FIELD_CAP);
    }

    /// no spec clause (D-X.254, owner ruling R5: only this user's own regular 0600 marker silences a
    /// report; a file another user made at this user's marker name must not suppress the record).
    #[test]
    fn marker_owner_type_and_mode() {
        let euid = 1000;
        let st = |mode: u32, uid: u32| {
            let mut s = Stat::default();
            (s.mode, s.uid, s.nlink) = (mode, uid, 1);
            s
        };
        assert!(owns_marker(&st(S_IFREG | 0o600, euid), euid));
        assert!(!owns_marker(&st(S_IFREG | 0o600, 1001), euid), "another user's marker");
        assert!(!owns_marker(&st(S_IFREG | 0o600, 0), euid), "root's file at this user's marker name");
        assert!(!owns_marker(&st(S_IFREG | 0o644, euid), euid), "mode");
        assert!(!owns_marker(&st(S_IFREG | 0o4600, euid), euid), "set-user-ID bit");
        assert!(!owns_marker(&st(S_IFDIR | 0o600, euid), euid), "a directory");
        assert!(!owns_marker(&st(S_IFLNK | 0o600, euid), euid), "a symbolic link");
        let mut linked = st(S_IFREG | 0o600, euid);
        linked.nlink = 2;
        assert!(!owns_marker(&linked, euid), "another user's hard link to one of this user's markers");
    }

    /// no spec clause (D-X.254: the marker is `DIR/niji-trust-EUID-KIND-KEY`, KEY in 16 hex digits;
    /// a name that does not fit is no name, never a cut one).
    #[test]
    fn marker_name() {
        let r = Report { kind: b"cache", key: 0xab, file: b"", reason: b"", program: b"" };
        let m = marker_path(b"/dev/shm", 1000, &r);
        assert_eq!(m.as_ref().map(Text::as_bytes), Some(&b"/dev/shm/niji-trust-1000-cache-00000000000000ab\0"[..]));
        assert!(marker_path(&[b'd'; 180], 1000, &r).is_none(), "a name past the buffer");
    }
}
