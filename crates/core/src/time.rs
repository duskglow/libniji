//! Calendar conversion and time zones (spec §23.5–23.6; D-23.4 to D-23.6). Clocks, sleeping and
//! timers (§23.1–23.4) are translations in the POSIX layer and `niji_legacy::clock_compat`.
//!
//! * [`civil`]: the proleptic Gregorian calendar, `struct tm`'s fields as [`CivilTime`] (full
//!   year, month 1–12), normalisation of out-of-range [`Fields`], UTC (`gmtime`, `timegm`).
//! * [`zone`]: IP-23, the zone engine: a [`Zone`] from a TZif file ([`tzif`]) or a POSIX rule
//!   ([`rule`]), instant to local time and back.
//! * [`load`]: which zone a `TZ` value names (§23.6), read through the kernel value `S`.
//! * [`format`] and [`parse`]: `strftime`/`wcsftime` and `strptime` (§23.7; D-23.7), with the
//!   `LC_TIME` items of [`lctime`]. `getdate` (its template file and completion rules) is
//!   `niji_legacy::getdate`.
//!
//! **Selecting the zone** (§23.6). `TZ` unset: the file `/etc/localtime` (UTC if it cannot be
//! read). `TZ` empty, or only `:`: UTC, abbreviated `Universal` (as glibc). Otherwise, after one
//! leading `:` is dropped: the file it names (an absolute path, or a path under `TZDIR`, by
//! default `/usr/share/zoneinfo`), if that is a regular TZif file; else the value as a POSIX
//! rule; else UTC, abbreviated by the value's leading valid name (empty if none, as glibc).
//! In a secure process (`AT_SECURE`; `spec/security/threat-model.md`, `TZ`) `TZDIR` is
//! ignored and a value names a file only inside `/usr/share/zoneinfo`: one with a `..`
//! component, or an absolute path outside it, reads no file and is taken as a rule.

pub mod civil;
pub mod fast;
pub mod format;
pub mod lctime;
pub mod parse;
pub mod rule;
pub mod tzif;
pub mod zone;

pub use civil::{difftime, dysize, timegm, utc, CivilTime, Fields};
pub use zone::{Globals, Local, Name, Period, Zone};

use crate::error::{Errno, Result};
use crate::mem::TryVec;
use core::sync::atomic::AtomicU64;
use core::sync::atomic::Ordering::Relaxed;
use niji_kernel::fd::Fd;
use niji_kernel::path::KStr;
use niji_kernel::sys::Sys;
use crate::trust_report;
use niji_kernel::uapi::{Stat, O_CLOEXEC, O_RDONLY};
use niji_trust::trust::{self, Facts, Identity, Kind as TrustKind, UidMapScan, OwnerMap, Verdict};

/// The system's default zone, used when `TZ` is unset.
pub const LOCALTIME: &[u8] = b"/etc/localtime\0";
/// The zone directory when `TZDIR` is unset.
pub const ZONEINFO: &[u8] = b"/usr/share/zoneinfo";
/// The largest zone file read (installed files are under 100 KiB).
const FILE_LIMIT: usize = 4 << 20;

/// The zone used when `TZ` is unset and the default file cannot be read.
pub static UTC: Zone = Zone::fixed(b"UTC\0", b"UTC\0");
/// The zone of an empty `TZ`.
pub static UNIVERSAL: Zone = Zone::fixed(b"Universal\0", b"\0");

/// A file's identity: what changes when it is replaced or rewritten (§23.6: the file is read
/// again when it changes).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FileId {
    dev: u64,
    ino: u64,
    size: i64,
    mtime: (i64, i64),
    ctime: (i64, i64),
}

/// The version of the file `st` describes, as the trust report names it.
fn identity(st: &Stat) -> Identity {
    Identity {
        dev: st.dev,
        ino: st.ino,
        size: u64::try_from(st.size).unwrap_or(0),
        mtime: (st.mtime.sec, st.mtime.nsec),
        ctime: (st.ctime.sec, st.ctime.nsec),
    }
}

impl FileId {
    /// The identity `st` records.
    fn of(st: &Stat) -> FileId {
        FileId { dev: st.dev, ino: st.ino, size: st.size, mtime: (st.mtime.sec, st.mtime.nsec), ctime: (st.ctime.sec, st.ctime.nsec) }
    }
}

/// A selected zone: the zone read or parsed (`None`: the static one in `fixed`) and, for a zone
/// named as a file, the path (NUL-terminated) and the identity it had (`None` if it could not
/// be examined).
#[derive(Debug)]
pub struct Loaded {
    /// The zone, unless static.
    pub zone: Option<Zone>,
    /// The static zone when `zone` is `None`.
    pub fixed: &'static Zone,
    /// The file and its identity.
    pub file: Option<(TryVec<u8>, Option<FileId>)>,
}

/// The identity of the file at `path` (NUL-terminated, symbolic links followed), `None` if it
/// cannot be examined.
pub fn file_id<S: Sys>(sys: &S, path: &[u8]) -> Option<FileId> {
    let path = KStr::from_nul_terminated(path).ok()?;
    sys.fstatat(Fd::CWD, path, 0).ok().map(|st| FileId::of(&st))
}

/// Read the zone file at `path` (NUL-terminated): the zone if it is a regular TZif file, and
/// the identity of what was opened. A file that cannot be opened, examined or read is no zone;
/// only memory exhaustion fails.
fn read_zone<S: Sys>(sys: &S, path: &[u8], secure: bool) -> Result<(Option<Zone>, Option<FileId>)> {
    let Ok(kpath) = KStr::from_nul_terminated(path) else { return Ok((None, None)) };
    let Ok(fd) = sys.openat(Fd::CWD, kpath, O_RDONLY | O_CLOEXEC, 0) else { return Ok((None, None)) };
    let read = read_open(sys, fd, path, secure);
    // Read-only: nothing is lost if closing fails.
    let _ = sys.close(fd);
    read
}

/// [`read_zone`] on the open `fd` (named `path`, NUL-terminated, for the report). The identity is
/// the one of the file opened, so a file replaced while it is read is noticed at the next check.
/// The open file must pass the shared verdict (D-X.254, kind zone: regular, owned by root or, in a
/// process that is not secure, the real user or an owner no uid_map range covers (shown as the
/// overflow ID), never when secure (D-X.281, D-X.1010); not writable by group or others). One that fails is no zone; an
/// owner or mode refusal is also reported once per version (D-X.271). The common path adds no
/// system call: the `fstat` is the one this read made already.
fn read_open<S: Sys>(sys: &S, fd: Fd, path: &[u8], secure: bool) -> Result<(Option<Zone>, Option<FileId>)> {
    let Ok(st) = sys.fstat(fd) else { return Ok((None, None)) };
    let id = Some(FileId::of(&st));
    let size = usize::try_from(st.size).unwrap_or(usize::MAX);
    let facts = Facts { mode: st.mode, uid: st.uid, size: st.size, id: identity(&st) };
    let v = trust_report::judge_file(sys, TrustKind::Zone, &facts, secure, path);
    if matches!(v, Verdict::Ignored(_)) {
        return Ok((None, id));
    }
    if size > FILE_LIMIT {
        return Ok((None, id));
    }
    let Some(bytes) = read_all(sys, fd, size)? else { return Ok((None, id)) };
    match Zone::from_tzif(&bytes) {
        Ok(zone) => Ok((Some(zone), id)),
        Err(e) if e == Errno::ENOMEM => Err(e),
        Err(_) => Ok((None, id)),
    }
}

/// The overflow user ID (`/proc/sys/kernel/overflowuid`) as read at most once by this image,
/// a failed read included (D-X.1007): the first [`OverflowUid::get`] reads the file, every later
/// one returns that answer. Two threads that ask first together may each read it once; they
/// store the same answer. The word also remembers that an open of `/proc/self/uid_map` was
/// refused ([`owner_map_in`]), so that a refusing sandbox costs one refused open per image.
pub struct OverflowUid(AtomicU64);

/// [`OverflowUid`]'s word: the ID was read (it is the low 32 bits).
const OVERFLOW_KNOWN: u64 = 1 << 32;
/// [`OverflowUid`]'s word: the read failed (refused, absent, malformed); not tried again.
const OVERFLOW_FAILED: u64 = 1 << 33;
/// [`OverflowUid`]'s word: an open of `/proc/self/uid_map` was refused (`EACCES`, `EPERM`: a
/// sandbox broker or an LSM); it is not opened again. Set only after the ID's read was tried.
const UID_MAP_REFUSED: u64 = 1 << 34;

impl OverflowUid {
    /// Not read yet.
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    /// The overflow user ID, `None` when the read failed (a sandbox that refuses the open, no
    /// /proc). The read is silent: no report, no retry. A word that is not yet set reads the file.
    pub fn get<S: Sys>(&self, sys: &S) -> Option<u32> {
        let mut word = self.0.load(Relaxed);
        if word == 0 {
            word = read_overflow_uid(sys).map_or(OVERFLOW_FAILED, |id| OVERFLOW_KNOWN | u64::from(id));
            self.0.store(word, Relaxed);
        }
        if word & OVERFLOW_KNOWN == 0 {
            return None;
        }
        u32::try_from(word & u64::from(u32::MAX)).ok()
    }

    /// Whether an open of `/proc/self/uid_map` was refused before.
    fn uid_map_refused(&self) -> bool {
        self.0.load(Relaxed) & UID_MAP_REFUSED != 0
    }

    /// Remember that an open of `/proc/self/uid_map` was refused. A first [`OverflowUid::get`]
    /// racing in another thread may store over it; that costs one more refused open, no more.
    fn refuse_uid_map(&self) {
        self.0.fetch_or(UID_MAP_REFUSED, Relaxed);
    }
}

impl Default for OverflowUid {
    fn default() -> Self {
        Self::new()
    }
}

niji_kernel::phase! { first_use(localtime), zeroed;
    /// This image's [`OverflowUid`] ([`owner_map`]); first asked by a zone load, so it lies in
    /// that call's written data rather than on a page of its own.
    static OVERFLOW_UID: OverflowUid = OverflowUid::new();
}

/// The overflow user ID read from /proc; `None` on any failure.
#[cold]
#[inline(never)]
fn read_overflow_uid<S: Sys>(sys: &S) -> Option<u32> {
    let mut buf = [0u8; 64];
    let n = read_proc_text(sys, b"/proc/sys/kernel/overflowuid\0", &mut buf)?;
    trust::number(buf.get(..n)?.trim_ascii())
}

/// What the user namespace shows the owner `uid` to be ([`OwnerMap`]): an owner it does not map
/// ([`OwnerMap::Unmapped`]: an ID outside every range of `/proc/self/uid_map`, [`UidMapScan`]), a
/// user it has ([`OwnerMap::Mapped`]: not the overflow ID, or covered by a range), or not known
/// ([`OwnerMap::Unknown`]). The overflow ID is read once per image ([`OverflowUid`]); `uid_map` is
/// read per query (a process may enter another user namespace), only when `uid` is the overflow ID
/// or the overflow ID could not be read. Without the overflow ID, `uid_map` alone decides (D-X.1010):
/// a stat in a user namespace shows an owner the namespace does not map only as the overflow ID
/// (user_namespaces(7)), so an owner no range covers can only be that ID, unmapped, and a covered
/// one is mapped, the answers a successful read gives. Once the `uid_map` open is refused (`EACCES`,
/// `EPERM`) it is not opened again in this image and every later query that needs it gives
/// `Unknown`, as the refused query did (D-X.1007). Other open failures are not kept. A failed
/// `uid_map` read (refused, absent, failed, short, or a map that cannot be parsed) gives `Unknown`,
/// with no report, and each caller takes the answer that admits nothing (D-X.1008): the owner clause
/// (asked after root and, outside a secure process, the real user were refused) does not admit the
/// owner on this ground; the loader's owner clause (`trust::loader_owner_of`, asked for any non-root
/// loader owner, which may be the real user) gives no loader owner, so no file is admitted as the
/// loader owner's.
pub fn owner_map<S: Sys>(sys: &S, uid: u32) -> OwnerMap {
    owner_map_in(&OVERFLOW_UID, sys, uid)
}

/// [`owner_map`] with the overflow ID taken from `overflow` (a test's own cache).
#[cold]
#[inline(never)]
pub fn owner_map_in<S: Sys>(overflow: &OverflowUid, sys: &S, uid: u32) -> OwnerMap {
    // An unread overflow ID (`None`) leaves the answer to the map (D-X.1010).
    if overflow.get(sys).is_some_and(|id| id != uid) {
        return OwnerMap::Mapped;
    }
    if overflow.uid_map_refused() {
        return OwnerMap::Unknown;
    }
    let fd = match sys.openat(Fd::CWD, niji_kernel::kpath!("/proc/self/uid_map"), O_RDONLY | O_CLOEXEC, 0) {
        Ok(fd) => fd,
        Err(e) => {
            if e == Errno::EACCES || e == Errno::EPERM {
                overflow.refuse_uid_map();
            }
            return OwnerMap::Unknown;
        }
    };
    let mut scan = UidMapScan::new(uid);
    let mut chunk = [0u8; 256];
    // Stops as soon as the answer is fixed: a covering range, or a map that cannot be read (a
    // malformed or too-long line, more lines than the kernel allows).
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
    if complete { scan.finish() } else { OwnerMap::Unknown }
}

/// Up to `buf.len()` bytes of the file at `path` (NUL-terminated): the count read.
fn read_proc_text<S: Sys>(sys: &S, path: &[u8], buf: &mut [u8]) -> Option<usize> {
    let kpath = KStr::from_nul_terminated(path).ok()?;
    let fd = sys.openat(Fd::CWD, kpath, O_RDONLY | O_CLOEXEC, 0).ok()?;
    let r = sys.read(fd, buf).ok();
    let _ = sys.close(fd);
    r
}

/// The contents of `fd` to its end, `hint` bytes expected; `None` if a read fails or the file
/// is (or has grown) larger than [`FILE_LIMIT`].
fn read_all<S: Sys>(sys: &S, fd: Fd, hint: usize) -> Result<Option<TryVec<u8>>> {
    let mut bytes = TryVec::new();
    // One byte beyond the expected size, so that the end of a file of the size fstat gave is
    // seen by the first read past it without a resize.
    bytes.resize(hint.saturating_add(1), 0)?;
    let mut len = 0usize;
    loop {
        if len == bytes.len() {
            if len > FILE_LIMIT {
                return Ok(None);
            }
            bytes.resize(len.saturating_mul(2).min(FILE_LIMIT.saturating_add(1)), 0)?;
        }
        let Some(spare) = bytes.get_mut(len..) else { return Ok(None) };
        match sys.read(fd, spare) {
            Ok(0) => break,
            Ok(n) => len = len.saturating_add(n),
            Err(e) if e == Errno::EINTR => {}
            Err(_) => return Ok(None),
        }
    }
    bytes.truncate(len);
    Ok(Some(bytes))
}

/// `value` as a NUL-terminated path: as given if absolute, else under `tzdir` (unset:
/// [`ZONEINFO`]).
fn zone_path(value: &[u8], tzdir: Option<&[u8]>) -> Result<TryVec<u8>> {
    let mut path = TryVec::new();
    // The exact length up front: one allocation, not a growth through two sizes.
    let dir = if value.starts_with(b"/") { 0 } else { tzdir.unwrap_or(ZONEINFO).len().saturating_add(1) };
    path.reserve_exact(dir.saturating_add(value.len()).saturating_add(1))?;
    if !value.starts_with(b"/") {
        path.extend_from_slice(tzdir.unwrap_or(ZONEINFO))?;
        path.push(b'/')?;
    }
    path.extend_from_slice(value)?;
    path.push(0)?;
    Ok(path)
}

/// The components of `path` that name something: without the empty ones (`//`, a leading or
/// trailing `/`) and `.`.
fn components(path: &[u8]) -> impl Iterator<Item = &[u8]> {
    path.split(|&b| b == b'/').filter(|c| !c.is_empty() && *c != b".")
}

/// Whether a secure selection may read the file `value` names (`spec/security/threat-model.md`,
/// `TZ`): no `..` component anywhere, and an absolute path only strictly inside `dir`, compared
/// component by component after empty and `.` components are dropped (`/usr//share/./zoneinfo/X`
/// is inside `/usr/share/zoneinfo`; `/usr/share/zoneinfo2/X` is not). A relative name is joined
/// to `dir`, so with no `..` it stays inside.
fn trusted_name(value: &[u8], dir: &[u8]) -> bool {
    if value.split(|&b| b == b'/').any(|c| c == b"..") {
        return false;
    }
    if !value.starts_with(b"/") {
        return true;
    }
    let mut parts = components(value);
    components(dir).all(|d| parts.next() == Some(d)) && parts.next().is_some()
}

/// The zone `TZ` names (§23.6; the module documentation): `tz` is `TZ`'s value (`None`:
/// unset), `tzdir` `TZDIR`'s, `default` the file for an unset `TZ` (NUL-terminated;
/// [`LOCALTIME`]). In a secure process (`secure`, `AT_SECURE`) `tzdir` is ignored and a value
/// names a file only inside [`ZONEINFO`] ([`load_in`]). Only memory exhaustion fails.
pub fn load<S: Sys>(sys: &S, tz: Option<&[u8]>, tzdir: Option<&[u8]>, default: &[u8], secure: bool) -> Result<Loaded> {
    if secure {
        load_in(sys, tz, None, default, Some(ZONEINFO))
    } else {
        load_in(sys, tz, tzdir, default, None)
    }
}

/// [`load`] with the secure selection's directory named: `trusted` `None` is the ordinary
/// selection; `Some(dir)` the secure one (threat model, `TZ`): `tzdir` is ignored, a relative
/// name is looked up under `dir`, and a value with a `..` component or an absolute path outside
/// `dir` reads no file: it is taken as a rule, as a value that names no zone file (an invalid
/// rule is UTC named by its leading valid name, empty if none). The default file of an unset
/// `TZ` is the caller's and is read in either mode.
pub fn load_in<S: Sys>(sys: &S, tz: Option<&[u8]>, tzdir: Option<&[u8]>, default: &[u8], trusted: Option<&[u8]>) -> Result<Loaded> {
    let Some(tz) = tz else {
        // Unset: the default file, watched even when it cannot be read (it may appear later).
        let (zone, id) = read_zone(sys, default, trusted.is_some())?;
        let mut path = TryVec::new();
        path.extend_from_slice(default)?;
        return Ok(Loaded { zone, fixed: &UTC, file: Some((path, id)) });
    };
    let value = tz.strip_prefix(b":").unwrap_or(tz);
    if value.is_empty() {
        return Ok(Loaded { zone: None, fixed: &UNIVERSAL, file: None });
    }
    if trusted.is_none_or(|dir| trusted_name(value, dir)) {
        let path = zone_path(value, trusted.or(tzdir))?;
        if let (Some(zone), id) = read_zone(sys, &path, trusted.is_some())? {
            return Ok(Loaded { zone: Some(zone), fixed: &UTC, file: Some((path, id)) });
        }
    }
    // Not a zone file: a rule (or UTC named by the value's leading name); not watched.
    Ok(Loaded { zone: Some(Zone::from_rule_text(value)?), fixed: &UTC, file: None })
}
