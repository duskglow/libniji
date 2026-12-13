//! The report of a file libniji refused to trust (D-X.254, TRUSTED-FILES-DESIGN section 5): one
//! RFC 3164 datagram, `<PRI>niji-trust[PID]: ignored FILE (REASON) for PROGRAM`, sent once per
//! file version. The loader (its own raw calls, libc not yet up) and libc use this one function.
//!
//! The datagram goes from a private `SOCK_DGRAM | SOCK_CLOEXEC` socket to `/dev/log` with
//! `MSG_DONTWAIT | MSG_NOSIGNAL`: no `connect`, no retry, no wait; a full or absent logger drops
//! the record. The program's `openlog` state and descriptors are never touched, and the text holds
//! no file contents (control bytes of every field are shown as `?`, each field is capped).
//!
//! Once per version (D-X.271): in-process by a table of 32 keys (a full table counts as
//! reported); across unprivileged processes by the empty marker `niji-trust-<euid>-<kind>-<key>`
//! in `/dev/shm`, made only after the record was sent and never unlinked. Only this euid's
//! regular 0600 marker with one link silences; any other file at the name (a symbolic or hard
//! link above all), or a marker directory other users may rename in, does not. A dropped record
//! leaves no marker and frees its table key: the next load reports again. Each name is bounded;
//! the number of markers is not (one per reported version) and tmpfs clears them at boot (R5 of
//! TRUSTED-FILES-DESIGN section 8).
//! A secure process makes no marker and prints nothing. Nothing is sent while a seccomp filter is
//! active (the `Seccomp:` line of procfs, [`crate::system::seccomp_mode`]): a filter that kills
//! on `socket` would turn a report into a crash.
//! Everything here runs only after a verdict of "ignored": the common path pays nothing.

use crate::log::{PATH_LOG, sockaddr};
use crate::net::Text;
use core::sync::atomic::{AtomicU64, Ordering};
use niji_kernel::fd::Fd;
use niji_kernel::path::KStr;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{
    AF_UNIX, AT_SYMLINK_NOFOLLOW, MSG_DONTWAIT, MSG_NOSIGNAL, O_CLOEXEC, O_CREAT, O_DIRECTORY, O_EXCL, O_NOFOLLOW, O_PATH, O_WRONLY, S_IFDIR, S_IFMT, S_IFREG,
    S_ISVTX, SOCK_CLOEXEC, SOCK_DGRAM, Stat,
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

/// Whether `key` is new to this table (and is now recorded in it). A key is looked for in every
/// slot before it takes an empty one: [`forget`] can leave a hole before it.
fn first_time(seen: &[AtomicU64], key: u64) -> bool {
    if seen.iter().any(|slot| slot.load(Ordering::Acquire) == key) {
        return false;
    }
    for slot in seen {
        match slot.compare_exchange(0, key, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return true,
            Err(k) if k == key => return false,
            Err(_) => {}
        }
    }
    false
}

/// Takes `key` out of the table: the next load of that version reports again.
fn forget(seen: &[AtomicU64], key: u64) {
    for slot in seen {
        if slot.compare_exchange(key, 0, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            return;
        }
    }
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

/// The marker's name (NUL-terminated) in the marker directory; `None` when it does not fit.
fn marker_name(euid: u32, r: &Report<'_>) -> Option<Text<192>> {
    let mut m = Text::<192>::new();
    m.push_all(b"niji-trust-");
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

/// Whether a marker directory with status `st` keeps other users off `euid`'s markers: a directory
/// owned by root or `euid` that no other user may write to, or that is sticky (then no one renames
/// or unlinks a file of another user's in it).
fn dir_guards_markers(st: &Stat, euid: u32) -> bool {
    st.mode & S_IFMT == S_IFDIR && (st.uid == 0 || st.uid == euid) && (st.mode & 0o022 == 0 || st.mode & S_ISVTX != 0)
}

/// The marker directory `dir`, opened (`O_PATH`) when [`dir_guards_markers`] holds.
fn open_marker_dir<S: Sys>(sys: &S, dir: &[u8], euid: u32) -> Option<Fd> {
    let mut p = Text::<128>::new();
    p.push_all(dir);
    p.push(0);
    let path = (!p.overflowed()).then(|| KStr::from_nul_free_terminated(p.as_bytes()).ok()).flatten()?;
    let fd = sys.openat(Fd::CWD, path, O_PATH | O_DIRECTORY | O_CLOEXEC, 0).ok()?;
    if sys.fstat(fd).is_ok_and(|st| dir_guards_markers(&st, euid)) {
        return Some(fd);
    }
    let _ = sys.close(fd);
    None
}

/// Whether the marker `name` in `dir` is this user's own ([`owns_marker`]); a symbolic link
/// there never is.
fn marker_is_ours<S: Sys>(sys: &S, dir: Fd, name: KStr<'_>, euid: u32) -> bool {
    sys.fstatat(dir, name, AT_SYMLINK_NOFOLLOW).is_ok_and(|st| owns_marker(&st, euid))
}

/// Makes the marker `name` in `dir` for a record that was sent: a new file (`O_EXCL`, never one
/// found there) with no permissions, given 0600 by `fchmod`, which the umask does not narrow.
/// Any failure leaves no marker that silences, so later loads report again.
fn make_marker<S: Sys>(sys: &S, dir: Fd, name: KStr<'_>) {
    if let Ok(fd) = sys.openat(dir, name, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0) {
        let _ = sys.fchmod(fd, 0o600);
        let _ = sys.close(fd);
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
    let dir = euid.and_then(|u| open_marker_dir(sys, marker_dir, u).map(|d| (d, u)));
    let outcome = send_once(sys, log, dir, r, text.as_bytes());
    if let Some((d, _)) = dir {
        let _ = sys.close(d);
    }
    if outcome == Outcome::Dropped {
        forget(&SEEN, r.key);
    }
    outcome
}

/// Sends `datagram` unless this user's marker for `r` is in `dir`; marks only a sent record, so a
/// marker never exists for a record that was lost.
fn send_once<S: Sys>(sys: &S, log: KStr<'_>, dir: Option<(Fd, u32)>, r: &Report<'_>, datagram: &[u8]) -> Outcome {
    let name = dir.and_then(|(_, u)| marker_name(u, r));
    let marker = dir.zip(name.as_ref().and_then(|m| KStr::from_nul_free_terminated(m.as_bytes()).ok()));
    if let Some(((d, u), n)) = marker
        && marker_is_ours(sys, d, n, u)
    {
        return Outcome::SeenByMarker;
    }
    if !send(sys, log, datagram) {
        return Outcome::Dropped;
    }
    if let Some(((d, _), n)) = marker {
        make_marker(sys, d, n);
    }
    Outcome::Sent
}

#[cfg(test)]
mod tests {
    use super::*;
    use niji_kernel::uapi::S_IFLNK;

    /// no spec clause (D-X.254: the table says "new" once per key, and a full table says "seen").
    #[test]
    fn once_per_key() {
        let t = [const { AtomicU64::new(0) }; 2];
        assert!(first_time(&t, 7));
        assert!(!first_time(&t, 7));
        assert!(first_time(&t, 8));
        assert!(!first_time(&t, 9), "full");
        // A forgotten key leaves a hole before a recorded one; that one is still seen.
        forget(&t, 7);
        assert!(!first_time(&t, 8), "a recorded key behind a hole");
        assert!(first_time(&t, 7), "a forgotten key is new again");
    }

    /// no spec clause (D-X.271: markers count only in a directory owned by root or this user that
    /// other users cannot write to, or that is sticky, so no other user renames a marker in it).
    #[test]
    fn marker_dir_owner_and_mode() {
        let euid = 1000;
        let st = |mode: u32, uid: u32| {
            let mut s = Stat::default();
            (s.mode, s.uid) = (mode, uid);
            s
        };
        assert!(dir_guards_markers(&st(S_IFDIR | S_ISVTX | 0o777, 0), euid), "/dev/shm as mounted");
        assert!(dir_guards_markers(&st(S_IFDIR | 0o755, euid), euid), "this user's own directory");
        assert!(!dir_guards_markers(&st(S_IFDIR | 0o777, 0), euid), "writable by all, not sticky");
        assert!(!dir_guards_markers(&st(S_IFDIR | 0o775, euid), euid), "writable by the group, not sticky");
        assert!(!dir_guards_markers(&st(S_IFDIR | S_ISVTX | 0o777, 1001), euid), "another user's directory");
        assert!(!dir_guards_markers(&st(S_IFREG | 0o755, euid), euid), "not a directory");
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
    fn marker_names() {
        let r = Report { kind: b"cache", key: 0xab, file: b"", reason: b"", program: b"" };
        let m = marker_name(1000, &r);
        assert_eq!(m.as_ref().map(Text::as_bytes), Some(&b"niji-trust-1000-cache-00000000000000ab\0"[..]));
        let long = Report { kind: &[b'k'; FIELD_CAP], ..r };
        assert!(marker_name(u32::MAX, &long).is_none(), "a name past the buffer");
    }
}
