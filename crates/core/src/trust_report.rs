//! The report of a file libniji refused to trust (D-X.254, TRUSTED-FILES-DESIGN section 5): one
//! RFC 3164 datagram, `<PRI>niji-trust[PID]: ignored FILE (REASON) for PROGRAM`, sent once per
//! file version. The loader (its own raw calls, libc not yet up) and libc use this one function.
//!
//! The datagram goes from a private `SOCK_DGRAM | SOCK_CLOEXEC` socket to `/dev/log` with
//! `MSG_DONTWAIT | MSG_NOSIGNAL`: no `connect`, no retry, no wait; a full or absent logger drops
//! the record. The program's `openlog` state and descriptors are never touched, and the text holds
//! no file contents (control bytes of FILE and PROGRAM are shown as `?`, each is capped).
//!
//! Once per version: in-process by a small table of keys; across unprivileged processes by the
//! marker `/dev/shm/niji-trust-<euid>-<kind>-<key>` made with `O_CREAT | O_EXCL | O_NOFOLLOW`,
//! 0600, empty (`EEXIST` on this euid's regular 0600 marker means reported; any other file there
//! does not silence). A secure process makes no marker and prints nothing. Nothing is sent while a
//! seccomp filter is active (the `Seccomp:` line of procfs, [`crate::system::seccomp_mode`]): a
//! filter that kills on `socket` would turn a report into a crash.
//! Everything here runs only after a verdict of "ignored": the common path pays nothing.

use core::sync::atomic::{AtomicU64, Ordering};
use niji_kernel::errno::Errno;
use niji_kernel::fd::Fd;
use niji_kernel::path::KStr;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{
    AF_UNIX, AT_SYMLINK_NOFOLLOW, MSG_DONTWAIT, MSG_NOSIGNAL, O_CLOEXEC, O_CREAT, O_EXCL, O_NOFOLLOW, O_WRONLY, SOCK_CLOEXEC, SOCK_DGRAM, Stat,
};

/// `LOG_AUTHPRIV | LOG_CRIT` (syslog(3): facility 10 << 3, severity 2): the restricted log, high severity.
pub const PRIORITY: u32 = (10 << 3) | 2;
/// The identifier of every record.
pub const IDENT: &[u8] = b"niji-trust";
/// The most bytes of FILE, and of PROGRAM, a record shows.
pub const FIELD_CAP: usize = 160;
/// Where records go.
pub const PATH_LOG: KStr<'static> = niji_kernel::kpath!("/dev/log");
/// Where unprivileged processes keep their markers.
pub const MARKER_DIR: &[u8] = b"/dev/shm";

/// `S_IFMT` and `S_IFREG` (stat(2)).
const S_IFMT: u32 = 0o170_000;
const S_IFREG: u32 = 0o100_000;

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

/// Appends to a fixed buffer, dropping what does not fit.
struct Buf<const N: usize> {
    b: [u8; N],
    n: usize,
}

impl<const N: usize> Buf<N> {
    const fn new() -> Self {
        Buf { b: [0; N], n: 0 }
    }

    fn bytes(&mut self, s: &[u8]) {
        for &c in s {
            if let Some(slot) = self.b.get_mut(self.n) {
                *slot = c;
                self.n = self.n.saturating_add(1);
            }
        }
    }

    /// `s` capped at [`FIELD_CAP`], control bytes shown as `?`.
    fn field(&mut self, s: &[u8]) {
        for &c in s.iter().take(FIELD_CAP) {
            self.bytes(&[if c < 0x20 || c == 0x7f { b'?' } else { c }]);
        }
    }

    fn dec(&mut self, v: u64) {
        let mut d = [0u8; 20];
        let mut i = d.len();
        let mut v = v;
        loop {
            i = i.saturating_sub(1);
            if let Some(x) = d.get_mut(i) {
                *x = b'0'.saturating_add(u8::try_from(v % 10).unwrap_or(0));
            }
            v /= 10;
            if v == 0 || i == 0 {
                break;
            }
        }
        self.bytes(d.get(i..).unwrap_or(&[]));
    }

    fn hex(&mut self, v: u64) {
        for sh in (0..16u32).rev() {
            let nib = u8::try_from(v.checked_shr(sh.saturating_mul(4)).unwrap_or(0) & 0xf).unwrap_or(0);
            self.bytes(&[if nib < 10 { b'0'.saturating_add(nib) } else { b'a'.saturating_add(nib.saturating_sub(10)) }]);
        }
    }

    fn used(&self) -> &[u8] {
        self.b.get(..self.n).unwrap_or(&[])
    }
}

/// The datagram: `<PRI>niji-trust[PID]: ignored FILE (REASON) for PROGRAM`.
fn line(r: &Report<'_>, pid: u32) -> Buf<640> {
    let mut b = Buf::<640>::new();
    b.bytes(b"<");
    b.dec(u64::from(PRIORITY));
    b.bytes(b">");
    b.bytes(IDENT);
    b.bytes(b"[");
    b.dec(u64::from(pid));
    b.bytes(b"]: ignored ");
    b.field(r.file);
    b.bytes(b" (");
    b.field(r.reason);
    b.bytes(b") for ");
    b.field(r.program);
    b
}

/// The marker's path (NUL-terminated) in `dir`.
fn marker_path(dir: &[u8], euid: u32, r: &Report<'_>) -> Buf<192> {
    let mut m = Buf::<192>::new();
    m.bytes(dir);
    m.bytes(b"/niji-trust-");
    m.dec(u64::from(euid));
    m.bytes(b"-");
    m.field(r.kind);
    m.bytes(b"-");
    m.hex(r.key);
    m.bytes(b"\0");
    m
}

/// Whether a marker with status `st` is this user's own: regular, owned by `euid`, mode 0600.
/// Anything else (another user's file at this user's name above all) does not silence.
fn owns_marker(st: &Stat, euid: u32) -> bool {
    st.mode & S_IFMT == S_IFREG && st.uid == euid && st.mode & 0o7777 == 0o600
}

/// Whether the marker `path` is this user's own ([`owns_marker`]).
fn marker_is_ours<S: Sys>(sys: &S, path: KStr<'_>, euid: u32) -> bool {
    sys.fstatat(Fd::CWD, path, AT_SYMLINK_NOFOLLOW).is_ok_and(|st| owns_marker(&st, euid))
}

/// Make the marker: `true` when this process made it or the marker cannot say (report), `false`
/// when it is this user's own, made by an earlier report.
fn claim_marker<S: Sys>(sys: &S, dir: &[u8], r: &Report<'_>) -> bool {
    let euid = sys.geteuid();
    let m = marker_path(dir, euid, r);
    let Ok(path) = KStr::from_nul_free_terminated(m.used()) else { return true };
    match sys.openat(Fd::CWD, path, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600) {
        Ok(fd) => {
            let _ = sys.close(fd);
            true
        }
        Err(Errno::EEXIST) => !marker_is_ours(sys, path, euid),
        Err(_) => true,
    }
}

/// `struct sockaddr_un` for `path`.
fn sockaddr(path: KStr<'_>) -> Option<Buf<110>> {
    let p = path.with_nul();
    if p.len() > 108 {
        return None;
    }
    let mut a = Buf::<110>::new();
    a.bytes(&u16::try_from(AF_UNIX).unwrap_or(1).to_ne_bytes());
    a.bytes(p);
    Some(a)
}

fn send<S: Sys>(sys: &S, log: KStr<'_>, datagram: &[u8]) -> bool {
    let Some(addr) = sockaddr(log) else { return false };
    let Ok(fd) = sys.socket(AF_UNIX, SOCK_DGRAM | SOCK_CLOEXEC, 0) else { return false };
    let sent = sys.sendto(fd, datagram, MSG_DONTWAIT | MSG_NOSIGNAL, Some(addr.used())).is_ok();
    let _ = sys.close(fd);
    sent
}

/// Report `r` as the system does: to `/dev/log`, markers in `/dev/shm`.
pub fn report<S: Sys>(sys: &S, r: &Report<'_>, how: Setting) -> Outcome {
    report_to(sys, PATH_LOG, MARKER_DIR, r, how)
}

/// [`report`] with the logger's socket and the markers' directory named (the tests' hook).
pub fn report_to<S: Sys>(sys: &S, log: KStr<'_>, marker_dir: &[u8], r: &Report<'_>, how: Setting) -> Outcome {
    if !first_time(&SEEN, r.key) {
        return Outcome::SeenInProcess;
    }
    let text = line(r, u32::try_from(sys.getpid()).unwrap_or(0));
    if how.debug && !how.secure {
        let mut l = Buf::<700>::new();
        l.bytes(b"niji: ");
        let from = text.used().iter().position(|&c| c == b'>').map_or(0, |i| i.saturating_add(1));
        l.bytes(text.used().get(from..).unwrap_or(&[]));
        l.bytes(b"\n");
        let _ = sys.write(Fd::new(2), l.used());
    }
    if crate::system::seccomp_mode(sys) != Some(0) {
        return Outcome::Filtered;
    }
    if !how.secure && !claim_marker(sys, marker_dir, r) {
        return Outcome::SeenByMarker;
    }
    if send(sys, log, text.used()) { Outcome::Sent } else { Outcome::Dropped }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(l.used().starts_with(head));
        assert_eq!(l.used().len(), head.len() + FIELD_CAP);
    }

    /// no spec clause (D-X.254, owner ruling R5: only this user's own regular 0600 marker silences a
    /// report; a file another user made at this user's marker name must not suppress the record).
    #[test]
    fn marker_owner_type_and_mode() {
        let euid = 1000;
        let st = |mode: u32, uid: u32| {
            let mut s = Stat::default();
            (s.mode, s.uid) = (mode, uid);
            s
        };
        assert!(owns_marker(&st(S_IFREG | 0o600, euid), euid));
        assert!(!owns_marker(&st(S_IFREG | 0o600, 1001), euid), "another user's marker");
        assert!(!owns_marker(&st(S_IFREG | 0o600, 0), euid), "root's file at this user's marker name");
        assert!(!owns_marker(&st(S_IFREG | 0o644, euid), euid), "mode");
        assert!(!owns_marker(&st(S_IFREG | 0o4600, euid), euid), "set-user-ID bit");
        assert!(!owns_marker(&st(0o040_000 | 0o600, euid), euid), "a directory");
        assert!(!owns_marker(&st(0o120_000 | 0o600, euid), euid), "a symbolic link");
    }
}
