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
//! reported); across unprivileged processes by the empty regular file `<kind>-<key>` in the
//! user's own directory `/dev/shm/niji-trust-<euid>`, made only after the record was sent. That
//! directory counts only when it is a directory (never a symbolic link) owned by the euid with no
//! group or other permission: no other user can then create, link, rename or remove a name in it,
//! so one check covers every marker. A dropped record leaves no marker and frees its table key:
//! the next load reports again. Each name is bounded; the number of markers is not (one per
//! reported version) and tmpfs clears them at boot (R5 of TRUSTED-FILES-DESIGN section 8).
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
use niji_trust::env::{EnvValue, debug_asks_for};
use niji_trust::trust::{self, Facts, Kind as TrustKind, Reason, UidMapScan, Unmapped, Verdict, Who};
use crate::error::Errno;
use niji_kernel::uapi::{
    AF_UNIX, AT_SYMLINK_NOFOLLOW, MSG_DONTWAIT, MSG_NOSIGNAL, O_CLOEXEC, O_CREAT, O_DIRECTORY, O_EXCL, O_NOFOLLOW, O_PATH, O_WRONLY, S_IFDIR, S_IFMT, S_IFREG,
    O_RDONLY, SOCK_CLOEXEC, SOCK_DGRAM, Stat,
};

/// `LOG_AUTHPRIV | LOG_CRIT` (syslog(3): facility 10 << 3, severity 2): the restricted log, high severity.
pub const PRIORITY: u32 = (10 << 3) | 2;
/// The identifier of every record.
pub const IDENT: &[u8] = b"niji-trust";
/// The most bytes of FILE, and of PROGRAM, a record shows.
pub const FIELD_CAP: usize = 160;
/// Where each unprivileged user's marker directory is made.
pub const MARKER_DIR: &[u8] = b"/dev/shm";

/// What is reported: the pieces are plain bytes so the loader's types need not reach here.
#[derive(Clone, Copy, Debug)]
pub struct Report<'a> {
    /// The kind of file (`preload`, `cache`, ...).
    pub kind: &'a [u8],
    /// A collision-resistant hash of the kind and the file version (`Identity::key`); not zero.
    pub key: u128,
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

/// A report key's entry in the table: its low 64 bits, never zero. (One process meeting two
/// versions whose low halves collide reports only the first; the marker uses the whole key.)
fn table_key(key: u128) -> u64 {
    u64::try_from(key & u128::from(u64::MAX)).map_or(1, |k| k.max(1))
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

/// The marker's name (NUL-terminated) in the user's marker directory, `<kind>-<key>` with the key
/// in 32 hex digits; `None` when it does not fit.
fn marker_name(r: &Report<'_>) -> Option<Text<192>> {
    let mut m = Text::<192>::new();
    push_field(&mut m, r.kind);
    m.push(b'-');
    for half in [r.key.wrapping_shr(64), r.key] {
        m.push_hex_fixed(u64::try_from(half & u128::from(u64::MAX)).unwrap_or(0), 16, false);
    }
    m.push(0);
    (!m.overflowed()).then_some(m)
}

/// The path (NUL-terminated) of `euid`'s marker directory in `parent`; `None` when it does not fit.
fn marker_dir_path(parent: &[u8], euid: u32) -> Option<Text<128>> {
    let mut p = Text::<128>::new();
    p.push_all(parent);
    p.push_all(b"/niji-trust-");
    p.push_dec(u64::from(euid));
    p.push(0);
    (!p.overflowed()).then_some(p)
}

/// Whether a marker directory with status `st` is `euid`'s alone: a directory owned by `euid`
/// with no group or other permission. No other user can then make, link, rename or remove a
/// name in it, so every file in it is one this user made.
fn dir_is_private(st: &Stat, euid: u32) -> bool {
    st.mode & S_IFMT == S_IFDIR && st.uid == euid && st.mode & 0o077 == 0
}

/// `euid`'s marker directory in `parent`, made 0700 when absent and opened (`O_PATH`, the last
/// name never followed) when [`dir_is_private`] holds. Anything else at that name (another
/// user's directory, a symbolic link, a file) turns markers off: more records, never fewer.
fn open_marker_dir<S: Sys>(sys: &S, parent: &[u8], euid: u32) -> Option<Fd> {
    let p = marker_dir_path(parent, euid)?;
    let path = KStr::from_nul_free_terminated(p.as_bytes()).ok()?;
    let _ = sys.mkdirat(Fd::CWD, path, 0o700);
    let fd = sys.openat(Fd::CWD, path, O_PATH | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC, 0).ok()?;
    if sys.fstat(fd).is_ok_and(|st| dir_is_private(&st, euid)) {
        return Some(fd);
    }
    let _ = sys.close(fd);
    None
}

/// Whether the marker `name` is in the private directory `dir`: a regular file there (a symbolic
/// link is not followed).
fn marker_present<S: Sys>(sys: &S, dir: Fd, name: KStr<'_>) -> bool {
    sys.fstatat(dir, name, AT_SYMLINK_NOFOLLOW).is_ok_and(|st| st.mode & S_IFMT == S_IFREG)
}

/// Makes the marker `name` in `dir` for a record that was sent (`O_EXCL`: never a file found
/// there). A failure leaves no marker, so later loads report again.
fn make_marker<S: Sys>(sys: &S, dir: Fd, name: KStr<'_>) {
    if let Ok(fd) = sys.openat(dir, name, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0o600) {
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

/// Report `r` as the system does: to `/dev/log`, markers in the user's directory in `/dev/shm`.
pub fn report<S: Sys>(sys: &S, r: &Report<'_>, how: Setting) -> Outcome {
    report_in(sys, PATH_LOG, MARKER_DIR, r, how)
}

/// [`report`] with the logger's socket and the parent of the markers' directory named (the tests' hook).
#[cfg(feature = "selftest")]
pub fn report_to<S: Sys>(sys: &S, log: KStr<'_>, parent: &[u8], r: &Report<'_>, how: Setting) -> Outcome {
    report_in(sys, log, parent, r, how)
}

fn report_in<S: Sys>(sys: &S, log: KStr<'_>, parent: &[u8], r: &Report<'_>, how: Setting) -> Outcome {
    if !first_time(&SEEN, table_key(r.key)) {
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
    let dir = if how.secure { None } else { open_marker_dir(sys, parent, sys.geteuid()) };
    let outcome = send_once(sys, log, dir, r, text.as_bytes());
    if let Some(d) = dir {
        let _ = sys.close(d);
    }
    if outcome == Outcome::Dropped {
        forget(&SEEN, table_key(r.key));
    }
    outcome
}

/// Sends `datagram` unless the marker for `r` is in the private directory `dir`; marks only a
/// sent record, so a marker never exists for a record that was lost.
fn send_once<S: Sys>(sys: &S, log: KStr<'_>, dir: Option<Fd>, r: &Report<'_>, datagram: &[u8]) -> Outcome {
    let name = dir.and_then(|_| marker_name(r));
    let marker = dir.zip(name.as_ref().and_then(|m| KStr::from_nul_free_terminated(m.as_bytes()).ok()));
    if let Some((d, n)) = marker
        && marker_present(sys, d, n)
    {
        return Outcome::SeenByMarker;
    }
    if !send(sys, log, datagram) {
        return Outcome::Dropped;
    }
    if let Some((d, n)) = marker {
        make_marker(sys, d, n);
    }
    Outcome::Sent
}

/// The verdict for a file that the root-only verdict `v` ignored, asked again as the process's
/// real user and then as the overflow ID when no uid_map range covers it (D-X.281): a secure
/// process admits none, so its `v` stands. Each step is asked only when the one before refused
/// for the owner, so the real user's file reads no /proc file. Cold: the accepted path never
/// enters.
#[cold]
#[inline(never)]
pub fn second_verdict<S: Sys>(sys: &S, kind: TrustKind, facts: &Facts, secure: bool, mut v: Verdict) -> Verdict {
    let who = |real_uid, unmapped_owner| Who { secure, real_uid, loader_owner: || None, unmapped_owner };
    if v == Verdict::Ignored(Reason::Owner) && !secure {
        let uid = sys.getuid();
        v = trust::verdict(kind, facts, who(uid, None));
        if v == Verdict::Ignored(Reason::Owner) {
            v = trust::verdict(kind, facts, who(uid, unmapped_owner(sys, facts.uid)));
        }
    }
    v
}

/// Whether a refusal for `why` says something is wrong and is reported (D-X.271): an owner or
/// mode refusal. A directory, a device or an oversized file is no file of the kind, quietly.
pub const fn reportable(why: Reason) -> bool {
    matches!(why, Reason::Owner | Reason::Writable)
}

/// Whether `LD_DEBUG` in the environment the process started with (`/proc/self/environ`) names
/// `trust` (or `all`). Read only when a refusal is reported, never in a secure process.
fn debug_asks_trust<S: Sys>(sys: &S) -> bool {
    let environ = niji_kernel::kpath!("/proc/self/environ");
    let Ok(fd) = sys.openat(Fd::CWD, environ, O_RDONLY | O_CLOEXEC, 0) else { return false };
    let mut v = EnvValue::<256>::new(b"LD_DEBUG");
    let mut chunk = [0u8; 256];
    while let Ok(n @ 1..) = sys.read(fd, &mut chunk) {
        v.feed(chunk.get(..n).unwrap_or(&[]));
    }
    let _ = sys.close(fd);
    v.value().is_some_and(|w| debug_asks_for(w, b"trust"))
}

/// Report that the file `path` (of `kind`, version `id`) was ignored for `reason`: the one report
/// of a refused file for the zone and locale readers, with the `LD_DEBUG=trust` line on standard
/// error in a process that is not secure.
#[cold]
#[inline(never)]
pub fn report_refused<S: Sys>(
    sys: &S,
    kind: TrustKind,
    id: &trust::Identity,
    path: &[u8],
    reason: &[u8],
    secure: bool,
) -> Outcome {
    let file = path.strip_suffix(b"\0").unwrap_or(path);
    let r = Report { kind: kind.name().as_bytes(), key: id.key(kind), file, reason, program: b"" };
    report(sys, &r, Setting { secure, debug: !secure && debug_asks_trust(sys) })
}

/// Whether a file of `kind` (a zone, a locale file) the root-only verdict `v` ignored is used
/// after all ([`second_verdict`]), and the report of the refusal when not ([`report_refused`]).
#[cold]
#[inline(never)]
pub fn refused_stands<S: Sys>(sys: &S, kind: TrustKind, facts: &Facts, secure: bool, path: &[u8], v: Verdict) -> bool {
    let Verdict::Ignored(why) = second_verdict(sys, kind, facts, secure, v) else { return true };
    if reportable(why) {
        let _ = report_refused(sys, kind, &facts.id, path, why.name().as_bytes(), secure);
    }
    false
}

/// `uid` when it is the overflow user ID (what an owner the user namespace does not map appears
/// as) and no range of `/proc/self/uid_map` covers it ([`UidMapScan`]); else `None`. Reads
/// the two /proc files only on this rare path; a read that fails gives `None`.
pub fn unmapped_owner<S: Sys>(sys: &S, uid: u32) -> Option<Unmapped> {
    let mut buf = [0u8; 64];
    let n = read_proc_text(sys, b"/proc/sys/kernel/overflowuid\0", &mut buf)?;
    let text = buf.get(..n)?;
    let digits = text.trim_ascii();
    let overflow = core::str::from_utf8(digits).ok()?.parse::<u32>().ok()?;
    if overflow != uid {
        return None;
    }
    let fd = sys.openat(Fd::CWD, niji_kernel::kpath!("/proc/self/uid_map"), O_RDONLY | O_CLOEXEC, 0).ok()?;
    let mut scan = UidMapScan::new(uid);
    let mut chunk = [0u8; 256];
    // Stops as soon as the answer is fixed (a covering range, or a map past the kernel's size).
    let complete = loop {
        if scan.settled() {
            break true;
        }
        match sys.read(fd, &mut chunk) {
            Ok(0) => break true,
            Ok(n) => scan.feed(chunk.get(..n).unwrap_or_default()),
            Err(e) if e == Errno::EINTR => {}
            Err(_) => break false,
        }
    };
    let _ = sys.close(fd);
    if complete { scan.finish() } else { None }
}

/// Up to `buf.len()` bytes of the file at `path` (NUL-terminated): the count read.
fn read_proc_text<S: Sys>(sys: &S, path: &[u8], buf: &mut [u8]) -> Option<usize> {
    let kpath = KStr::from_nul_terminated(path).ok()?;
    let fd = sys.openat(Fd::CWD, kpath, O_RDONLY | O_CLOEXEC, 0).ok()?;
    let r = sys.read(fd, buf).ok();
    let _ = sys.close(fd);
    r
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
        assert_eq!(table_key(0xab << 64 | 0xcd), 0xcd, "the low half");
        assert_eq!(table_key(0xab << 64), 1, "never an empty slot");
    }

    /// no spec clause (D-X.271: markers count only in a directory of this user's that no other
    /// user may enter or write to, so no other user makes or moves a name in it).
    #[test]
    fn marker_dir_owner_and_mode() {
        let euid = 1000;
        let st = |mode: u32, uid: u32| {
            let mut s = Stat::default();
            (s.mode, s.uid) = (mode, uid);
            s
        };
        assert!(dir_is_private(&st(S_IFDIR | 0o700, euid), euid), "as made");
        assert!(dir_is_private(&st(S_IFDIR | 0o500, euid), euid), "closed further");
        assert!(!dir_is_private(&st(S_IFDIR | 0o700, 1001), euid), "another user's directory");
        assert!(!dir_is_private(&st(S_IFDIR | 0o700, 0), euid), "root's directory at this user's name");
        assert!(!dir_is_private(&st(S_IFDIR | 0o770, euid), euid), "writable by the group");
        assert!(!dir_is_private(&st(S_IFDIR | 0o701, euid), euid), "searchable by others");
        assert!(!dir_is_private(&st(S_IFDIR | 0o1777, euid), euid), "sticky but open to all");
        assert!(!dir_is_private(&st(S_IFLNK | 0o700, euid), euid), "a symbolic link");
        assert!(!dir_is_private(&st(S_IFREG | 0o700, euid), euid), "not a directory");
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

    /// no spec clause (D-X.271: the marker is `PARENT/niji-trust-EUID/KIND-KEY`, KEY the whole
    /// 128 bits in 32 hex digits; a name that does not fit is no name, never a cut one).
    #[test]
    fn marker_names() {
        let r = Report { kind: b"cache", key: 0x0123 << 64 | 0xab, file: b"", reason: b"", program: b"" };
        let m = marker_name(&r);
        assert_eq!(m.as_ref().map(Text::as_bytes), Some(&b"cache-000000000000012300000000000000ab\0"[..]));
        let long = Report { kind: &[b'k'; FIELD_CAP], ..r };
        assert!(marker_name(&long).is_none(), "a name past the buffer");
        let d = marker_dir_path(b"/dev/shm", 1000);
        assert_eq!(d.as_ref().map(Text::as_bytes), Some(&b"/dev/shm/niji-trust-1000\0"[..]));
        assert!(marker_dir_path(&[b'p'; 120], u32::MAX).is_none(), "a path past the buffer");
    }
}
