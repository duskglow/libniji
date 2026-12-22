//! The trust policy for a file libniji reads and acts on without the program naming it (the
//! loader's preload file and cache, the execstack allowlist, locale and zone files): one pure
//! verdict on what one `fstat` of the opened descriptor showed (D-X.254, TRUSTED-FILES-DESIGN
//! section 3). No system call is made here; the boundary's `open_trusted` asks the kernel and
//! calls [`verdict`].
//!
//! A file is used when it is a regular file, its owner is trusted, no one but the owner can write
//! it, and its size is within its kind's bounds. An ACL's mask shows in the group bits
//! (acl(5)), so `mode & 0o022 == 0` covers named users and groups too.
//! Trusted owners: root; the owner of the loader's own file (asked only when the file's owner is
//! neither root nor admitted as the real user, so the common path pays nothing); the real user,
//! in a process that is not secure; the overflow ID, when proven unmapped and not secure (D-X.281).

/// The file-type bits of `st_mode`.
pub const S_IFMT: u32 = 0o170_000;
/// A regular file.
pub const S_IFREG: u32 = 0o100_000;
/// A directory.
pub const S_IFDIR: u32 = 0o040_000;
/// The permission bits that make a file writable by its group or by others.
pub const GROUP_OTHER_WRITE: u32 = 0o022;

/// Which system file is being read: selects the size bounds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// The loader's preload file.
    Preload,
    /// The loader's cache.
    Cache,
    /// A fragment of the execstack allowlist (an empty one masks the vendor's).
    ExecList,
    /// The locale archive.
    LocaleArchive,
    /// One locale category file.
    LocaleFile,
    /// A zone file.
    Zone,
    /// A shared object the search found through the cache or a default directory.
    Library,
}

impl Kind {
    /// The sizes (in bytes, inclusive) a file of this kind may have: `(least, most)`.
    pub const fn bounds(self) -> (u64, u64) {
        match self {
            Kind::Preload => (0, 1 << 20),
            Kind::ExecList => (0, 1 << 20),
            Kind::Zone => (0, 4 << 20),
            Kind::Library => (0, 1 << 62),
            Kind::Cache => (1, 1 << 26),
            Kind::LocaleArchive => (1, 1 << 30),
            Kind::LocaleFile => (1, 1 << 28),
        }
    }

    /// The name used in reports.
    pub const fn name(self) -> &'static str {
        match self {
            Kind::Preload => "preload",
            Kind::Cache => "cache",
            Kind::ExecList => "execstack",
            Kind::LocaleArchive => "locale-archive",
            Kind::LocaleFile => "locale",
            Kind::Zone => "zone",
            Kind::Library => "library",
        }
    }
}

/// One version of a file: what the `fstat` gave that changes whenever the file does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Identity {
    /// `st_dev`.
    pub dev: u64,
    /// `st_ino`.
    pub ino: u64,
    /// `st_size`.
    pub size: u64,
    /// `st_mtim` (seconds, nanoseconds).
    pub mtime: (i64, i64),
    /// `st_ctim` (seconds, nanoseconds).
    pub ctime: (i64, i64),
}

impl Identity {
    /// The name of `kind` and this version in a report's marker and in the process's table of
    /// what it has reported (D-X.271): the first 128 bits of the SHA-256 of the kind's name
    /// followed by the seven identity fields, 8 little-endian bytes each; never zero. The
    /// file's owner sets most fields, so the hash must resist a version made to collide.
    pub fn key(&self, kind: Kind) -> u128 {
        let fields = [
            self.dev,
            self.ino,
            self.size,
            self.mtime.0.cast_unsigned(),
            self.mtime.1.cast_unsigned(),
            self.ctime.0.cast_unsigned(),
            self.ctime.1.cast_unsigned(),
        ];
        let mut msg = [0u8; 80];
        let bytes = kind.name().bytes().chain(fields.iter().flat_map(|v| v.to_le_bytes()));
        let n = msg.iter_mut().zip(bytes).map(|(m, b)| *m = b).count();
        let d = crate::sha256::sha256(msg.get(..n).unwrap_or(&[]));
        d.first_chunk::<16>().map_or(1, |k| u128::from_be_bytes(*k).max(1))
    }
}

/// What one `fstat` showed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Facts {
    /// `st_mode`: type and permission bits.
    pub mode: u32,
    /// `st_uid`.
    pub uid: u32,
    /// `st_size` (a negative value is not a size).
    pub size: i64,
    /// The version of the file.
    pub id: Identity,
}

/// Why a file is ignored.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reason {
    /// Not a regular file (a FIFO, a directory, a device, a socket).
    NotRegular,
    /// Owned by someone the process does not trust.
    Owner,
    /// Writable by its group (an ACL mask included) or by others.
    Writable,
    /// Smaller than its kind allows.
    TooSmall,
    /// Larger than its kind allows.
    TooLarge,
    /// Passed the verdict but failed its reader's parse (D-X.254, M3).
    Malformed,
    /// A library the cache gave for a name whose `DT_SONAME` is another name.
    Soname,
}

impl Reason {
    /// The name used in reports.
    pub const fn name(self) -> &'static str {
        match self {
            Reason::NotRegular => "not a regular file",
            Reason::Owner => "untrusted owner",
            Reason::Writable => "writable by group or others",
            Reason::TooSmall => "too small",
            Reason::TooLarge => "too large",
            Reason::Malformed => "malformed",
            Reason::Soname => "soname does not match the name looked up",
        }
    }
}

/// The outcome.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// The file is used.
    Use,
    /// The file is ignored, for this reason.
    Ignored(Reason),
}

/// Who is asking: the process, and the owners that need a probe, each asked at most once and
/// only when the clauses before it refuse (so the common file, root's, runs none).
pub struct Who<R: FnOnce() -> u32, F: FnOnce() -> Option<u32>, U: FnOnce(u32) -> OwnerMap> {
    /// `AT_SECURE`: only root and the loader's owner count.
    pub secure: bool,
    /// The real user ID; asked only when not secure.
    pub real_uid: R,
    /// The owner of the loader's file; `None`: unknown (no one is admitted by it).
    pub loader_owner: F,
    /// Given a file's owner: what the user namespace shows it to be ([`OwnerMap`]). Only
    /// [`OwnerMap::Unmapped`] admits (an ID outside every range of the process's `uid_map`, shown
    /// for an owner the namespace does not have, so no one inside can write the file); asked only
    /// when not secure (D-X.281, D-X.1010).
    pub owner_map: U,
}

/// The [`Who`] of a probe-free query: secure, root only, no loader owner known.
pub type RootOnly = Who<fn() -> u32, fn() -> Option<u32>, fn(u32) -> OwnerMap>;

impl RootOnly {
    /// Only root's files pass.
    pub const fn root_only() -> Self {
        Who { secure: true, real_uid: || 0, loader_owner: || None, owner_map: |_| OwnerMap::Unknown }
    }
}

/// What the user namespace shows a file's owner to be: the answer of the owner probe
/// (`niji::time::owner_map`). "Could not tell" is an answer of its own, so no caller can take
/// it for either of the others: each takes the answer that admits nothing for it (D-X.1008).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[must_use]
pub enum OwnerMap {
    /// A user the namespace has: an owner that is not the overflow ID, or the overflow ID inside
    /// a range of `uid_map`.
    Mapped,
    /// An ID outside every range of `uid_map`, which a stat shows only as the overflow ID for an
    /// owner the namespace does not have (user_namespaces(7)): the owner is not one of its users.
    Unmapped(Unmapped),
    /// Not known: `uid_map` was needed (the owner is the overflow ID, or that ID could not be
    /// read) and could not be read (refused, absent, a failed or short read), or the map could
    /// not be parsed ([`UidMapScan`]).
    Unknown,
}

/// An owner ID (the overflow ID) proven outside every `uid_map` range: only
/// [`UidMapScan::finish`] makes one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Unmapped(u32);

impl Unmapped {
    /// The user ID.
    pub const fn uid(self) -> u32 {
        self.0
    }
}

/// The longest `uid_map` line taken: three 10-digit fields, their separators and spare.
const MAP_LINE: usize = 48;

/// The most lines a `uid_map` can have (user_namespaces(7)).
const MAP_LINES: usize = 340;

/// Scans `/proc/self/uid_map` (user_namespaces(7): lines of "inside outside count") for one user
/// ID, a file owner's (the overflow ID, or any owner when that ID could not be read), fed in
/// pieces of any size. Fails closed: a line that is too long or
/// malformed, or a map of more lines than the kernel allows, gives [`OwnerMap::Unknown`].
pub struct UidMapScan {
    uid: u32,
    line: [u8; MAP_LINE],
    len: usize,
    lines: usize,
    mapped: bool,
    bad: bool,
}

impl UidMapScan {
    /// A scan for the owner ID `uid`.
    pub const fn new(uid: u32) -> Self {
        Self { uid, line: [0; MAP_LINE], len: 0, lines: 0, mapped: false, bad: false }
    }

    /// Whether the answer is fixed whatever follows: some range covers the ID, or the map
    /// cannot be read. The reader stops then, so a file that never ends cannot keep it reading.
    pub const fn settled(&self) -> bool {
        self.mapped || self.bad
    }

    /// Takes the next bytes of the map.
    pub fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if self.settled() {
                return;
            }
            if b == b'\n' {
                self.end_line();
            } else if let Some(slot) = self.line.get_mut(self.len) {
                *slot = b;
                self.len = self.len.saturating_add(1);
            } else {
                self.bad = true;
            }
        }
    }

    /// Judges the line taken so far (an empty line covers nothing).
    fn end_line(&mut self) {
        let line = self.line.get(..self.len).unwrap_or_default();
        self.len = 0;
        self.lines = self.lines.saturating_add(1);
        if self.lines > MAP_LINES {
            self.bad = true;
            return;
        }
        let mut fields = line.split(u8::is_ascii_whitespace).filter(|f| !f.is_empty()).map(number);
        match (fields.next(), fields.next(), fields.next(), fields.next()) {
            (None, ..) => {}
            (Some(Some(first)), Some(Some(_)), Some(Some(count)), None) => {
                self.mapped |= self.uid.checked_sub(first).is_some_and(|d| d < count);
            }
            _ => self.bad = true,
        }
    }

    /// [`OwnerMap::Unmapped`] when no range of the whole map covers the ID, [`OwnerMap::Mapped`]
    /// when one does, [`OwnerMap::Unknown`] when the map could not be read. A last line with no
    /// newline is judged too; nothing after the last newline is no line.
    pub fn finish(mut self) -> OwnerMap {
        if self.len > 0 && !self.settled() {
            self.end_line();
        }
        if self.bad {
            OwnerMap::Unknown
        } else if self.mapped {
            OwnerMap::Mapped
        } else {
            OwnerMap::Unmapped(Unmapped(self.uid))
        }
    }
}

/// A decimal `u32` (a `uid_map` field, the overflow ID): an optional `+`, then one or more
/// ASCII digits, no overflow. Parsed byte by byte, so the rare /proc path pulls in no UTF-8
/// check or generic integer parser (each a text window of its own).
pub fn number(f: &[u8]) -> Option<u32> {
    let digits = f.strip_prefix(b"+").unwrap_or(f);
    if digits.is_empty() {
        return None;
    }
    digits.iter().try_fold(0u32, |n, &b| {
        let d = b.checked_sub(b'0').filter(|d| *d <= 9)?;
        n.checked_mul(10)?.checked_add(u32::from(d))
    })
}

/// The loader owner clause's owner for a loader file owned by `uid`: `uid` only when `owner_map`
/// shows it is a user the namespace has ([`OwnerMap::Mapped`]); `None` (no one is admitted by the
/// clause) when it is the overflow ID shown for an unmapped owner (D-X.281) and when that cannot be
/// told (D-X.1008). Root's loader asks `owner_map` nothing: the clause is reached only for a file
/// root does not own, so whether root is also the overflow ID cannot change a verdict, and no
/// /proc file is read for it (D-X.1007).
pub fn loader_owner_of(uid: u32, owner_map: impl FnOnce(u32) -> OwnerMap) -> Option<u32> {
    if uid == 0 {
        return Some(0);
    }
    match owner_map(uid) {
        OwnerMap::Mapped => Some(uid),
        OwnerMap::Unmapped(_) | OwnerMap::Unknown => None,
    }
}

/// Whether `uid` is a trusted owner for `who`: root; outside a secure process the real user,
/// then the unmapped overflow owner; the loader's owner. Each probe runs only if those before it
/// refused.
fn owner_ok<R: FnOnce() -> u32,
    F: FnOnce() -> Option<u32>,
    U: FnOnce(u32) -> OwnerMap>(
    uid: u32,
    who: Who<R, F, U>,
) -> bool {
    uid == 0
        || (!who.secure
            && (uid == (who.real_uid)() || matches!((who.owner_map)(uid), OwnerMap::Unmapped(u) if u.uid() == uid)))
        || (who.loader_owner)() == Some(uid)
}

/// The verdict on a file of `kind` with `facts`, for `who`. The clauses are checked in the order
/// type, owner, mode, size.
pub fn verdict<
    R: FnOnce() -> u32,
    F: FnOnce() -> Option<u32>,
    U: FnOnce(u32) -> OwnerMap,
>(
    kind: Kind,
    facts: &Facts,
    who: Who<R, F, U>,
) -> Verdict {
    if facts.mode & S_IFMT != S_IFREG {
        return Verdict::Ignored(Reason::NotRegular);
    }
    if !owner_ok(facts.uid, who) {
        return Verdict::Ignored(Reason::Owner);
    }
    if facts.mode & GROUP_OTHER_WRITE != 0 {
        return Verdict::Ignored(Reason::Writable);
    }
    let (least, most) = kind.bounds();
    match u64::try_from(facts.size) {
        Ok(n) if n < least => Verdict::Ignored(Reason::TooSmall),
        Ok(n) if n > most => Verdict::Ignored(Reason::TooLarge),
        Ok(_) => Verdict::Use,
        Err(_) => Verdict::Ignored(Reason::TooSmall),
    }
}

/// Whether the object with `DT_SONAME` `soname` may answer a lookup of `name` through the cache
/// (TRUSTED-FILES-DESIGN section 4): the names are equal, or `name` is the soname's development
/// link (`name` followed by `.` and more), or the object has no `DT_SONAME`.
pub fn soname_binds(name: &[u8], soname: Option<&[u8]>) -> bool {
    match soname {
        None => true,
        Some(s) => s == name || s.strip_prefix(name).is_some_and(|rest| rest.first() == Some(&b'.')),
    }
}

/// Whether a secure process refuses the shared object of `mode` the search found through the
/// cache or a default directory (`searched`): group or others can write it.
pub const fn library_refused(secure: bool, searched: bool, mode: u32) -> bool {
    secure && searched && mode & GROUP_OTHER_WRITE != 0
}

/// Whether a directory (type, root owner, no group or other write) is trusted: the directories
/// that hold the execstack allowlist and its objects (root only: that check never runs in a
/// secure process).
pub fn dir_trusted(mode: u32, uid: u32) -> bool {
    root_plain(mode, S_IFDIR, uid)
}

/// Why [`dir_trusted`] is false for a directory of `mode` and `uid` (`None`: it is trusted), in the
/// order type, owner, mode: what a report of an ignored directory says.
pub const fn dir_refusal(mode: u32, uid: u32) -> Option<Reason> {
    if mode & S_IFMT != S_IFDIR {
        Some(Reason::NotRegular)
    } else if uid != 0 {
        Some(Reason::Owner)
    } else if mode & GROUP_OTHER_WRITE != 0 {
        Some(Reason::Writable)
    } else {
        None
    }
}

/// Whether the object an allowlist admits (a program or library, any size) is a regular,
/// root-owned file that no group or others can write. Only the allowlist's fragments have a size
/// bound ([`verdict`] with [`Kind::ExecList`]).
pub fn object_trusted(mode: u32, uid: u32) -> bool {
    root_plain(mode, S_IFREG, uid)
}

/// Whether `mode` is of type `ty`, owned by root and not writable by group or others.
const fn root_plain(mode: u32, ty: u32, uid: u32) -> bool {
    mode & S_IFMT == ty && uid == 0 && mode & GROUP_OTHER_WRITE == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const REAL: u32 = 1000;
    const LOADER: u32 = 2000;

    /// no spec clause (D-X.254: the key names a kind and a version; any change of either changes it).
    #[test]
    fn key_covers_the_kind_and_every_identity_field() {
        let base = Identity { dev: 1, ino: 2, size: 3, mtime: (4, 5), ctime: (6, 7) };
        let k = base.key(Kind::Cache);
        // D-X.271: SHA-256 of b"cache" and the fields as 8 little-endian bytes each, its first 16
        // bytes (Python's hashlib on the same 61 bytes).
        assert_eq!(k, 0x4d04_0419_771b_86bd_49ae_581f_6d6b_5e03);
        assert_eq!(k, base.key(Kind::Cache));
        assert_ne!(k, base.key(Kind::Preload));
        let others = [
            Identity { dev: 9, ..base },
            Identity { ino: 9, ..base },
            Identity { size: 9, ..base },
            Identity { mtime: (9, 5), ..base },
            Identity { mtime: (4, 9), ..base },
            Identity { ctime: (9, 7), ..base },
            Identity { ctime: (6, 9), ..base },
        ];
        for o in others {
            assert_ne!(k, o.key(Kind::Cache), "{o:?}");
        }
    }

    fn facts(mode: u32, uid: u32, size: i64) -> Facts {
        Facts { mode, uid, size, id: Identity::default() }
    }

    /// Run the verdict; also returns whether the loader-owner query was asked.
    fn run(kind: Kind, f: &Facts, secure: bool, loader: Option<u32>) -> (Verdict, bool) {
        let asked = core::cell::Cell::new(false);
        let who = Who {
            secure,
            real_uid: || REAL,
            loader_owner: || {
                asked.set(true);
                loader
            },
            owner_map: |_| OwnerMap::Unknown,
        };
        (verdict(kind, f, who), asked.get())
    }

    fn v(mode: u32, uid: u32, size: i64, secure: bool) -> Verdict {
        run(Kind::Cache, &facts(mode, uid, size), secure, Some(LOADER)).0
    }

    /// no spec clause (D-X.254 type clause: only a regular file is used).
    #[test]
    fn type_clause() {
        for t in [0o040_000, 0o010_000, 0o020_000, 0o060_000, 0o120_000, 0o140_000] {
            assert_eq!(v(t | 0o644, 0, 100, false), Verdict::Ignored(Reason::NotRegular), "{t:o}");
        }
        assert_eq!(v(S_IFREG | 0o644, 0, 100, false), Verdict::Use);
    }

    /// no spec clause (D-X.254 owner clause: root; the real user unless secure; the loader's owner).
    #[test]
    fn owner_clause() {
        let m = S_IFREG | 0o644;
        for secure in [false, true] {
            assert_eq!(v(m, 0, 10, secure), Verdict::Use);
            assert_eq!(v(m, LOADER, 10, secure), Verdict::Use);
            assert_eq!(v(m, 3000, 10, secure), Verdict::Ignored(Reason::Owner));
        }
        assert_eq!(v(m, REAL, 10, false), Verdict::Use);
        assert_eq!(v(m, REAL, 10, true), Verdict::Ignored(Reason::Owner));
        // An unknown loader owner admits no one.
        let f = facts(m, 3000, 10);
        assert_eq!(run(Kind::Cache, &f, false, None).0, Verdict::Ignored(Reason::Owner));
    }

    /// The scan of `map` for the overflow ID 65534, fed in pieces of `step` bytes.
    fn scan(map: &[u8], step: usize) -> OwnerMap {
        let mut s = UidMapScan::new(65534);
        for piece in map.chunks(step) {
            s.feed(piece);
        }
        s.finish()
    }

    /// no spec clause (D-X.281, user_namespaces(7) uid_map: the overflow ID owns a trusted file
    /// only when no range of the map covers it, and never in a secure process).
    #[test]
    fn unmapped_owner_clause() {
        let f = facts(S_IFREG | 0o644, 65534, 10);
        let run = |secure, map: &[u8]| {
            let who = Who {
                secure,
                real_uid: || REAL,
                loader_owner: || None,
                owner_map: |u| if u == 65534 { scan(map, 7) } else { OwnerMap::Mapped },
            };
            verdict(Kind::Zone, &f, who)
        };
        // `unshare -r`: only the user's own ID is mapped.
        let rootless = b"         0       1000          1\n";
        assert_eq!(run(false, rootless), Verdict::Use, "unmapped, not secure");
        assert_eq!(run(true, rootless), Verdict::Ignored(Reason::Owner), "secure");
        // The initial namespace, and a namespace that maps 65534 to a real outside user.
        for map in [&b"0 0 4294967295\n"[..], b"0 100000 65536\n", b"0 1000 1\n65534 2000 1\n", b"65000 0 535\n"] {
            assert_eq!(run(false, map), Verdict::Ignored(Reason::Owner), "{}", map.escape_ascii());
        }
        // Another owner is never admitted by the overflow rule.
        let other = facts(S_IFREG | 0o644, 65533, 10);
        let who = Who {
            secure: false,
            real_uid: || REAL,
            loader_owner: || None,
            owner_map: |u| if u == 65534 { scan(rootless, 64) } else { OwnerMap::Mapped },
        };
        assert_eq!(verdict(Kind::Zone, &other, who), Verdict::Ignored(Reason::Owner));
    }

    /// no spec clause (D-X.281: the uid_map scan; ranges end before `first + count`, any piece
    /// size gives the same answer, and a map it cannot read is unknown, D-X.1008).
    #[test]
    fn uid_map_scan() {
        // The field parser: digits with an optional `+`, nothing else, no overflow.
        assert_eq!(number(b"0"), Some(0));
        assert_eq!(number(b"9"), Some(9));
        assert_eq!(number(b"65534"), Some(65_534));
        assert_eq!(number(b"+7"), Some(7));
        assert_eq!(number(b"4294967295"), Some(u32::MAX));
        for bad in [&b""[..], b"+", b"++1", b"-1", b"4294967296", b"4294967300", b"1/", b"1:", b"12a", b" 1", b"\xd9\xa1"] {
            assert_eq!(number(bad), None, "{bad:?}");
        }
        let mut s = UidMapScan::new(65534);
        s.feed(b"0 1000 1\n");
        assert!(!s.settled(), "a range that does not cover it");
        s.feed(b"65534 1 1\n");
        assert!(s.settled(), "a covering range");
        let unmapped = OwnerMap::Unmapped(Unmapped(65534));
        for step in [1, 2, 5, 64] {
            assert_eq!(scan(b"", step), unmapped, "no map yet");
            assert_eq!(scan(b"0 1000 1\n", step), unmapped);
            assert_eq!(scan(b"0 1000 65534\n", step), unmapped, "ends just below");
            assert_eq!(scan(b"0 1000 65535\n", step), OwnerMap::Mapped, "ends at it");
            assert_eq!(scan(b"65535 1000 10\n", step), unmapped, "starts just above");
            assert_eq!(scan(b"65534 1000 1", step), OwnerMap::Mapped, "last line without newline");
            assert_eq!(scan(b"0 1000 1\n\n", step), unmapped, "blank line");
            for bad in [&b"0 1000\n"[..], b"0 1000 1 2\n", b"x 1000 1\n", b"0 1000 -1\n", b"0 1000 99999999999\n", b"0 1000 1\n0 1000"] {
                assert_eq!(scan(bad, step), OwnerMap::Unknown, "{}", bad.escape_ascii());
            }
            // Settled by a covering range: what follows is not read.
            assert_eq!(scan(b"65534 1 1\nx\n", step), OwnerMap::Mapped, "covering, then malformed");
            let long = [b' '; MAP_LINE + 1];
            assert_eq!(scan(&long, step), OwnerMap::Unknown, "line too long");
            let mut many = b"0 1000 1\n".repeat(MAP_LINES - 1);
            many.extend_from_slice(b"0 1000 1");
            assert_eq!(scan(&many, step), unmapped, "the most lines, the last one unended");
            many.extend_from_slice(b"\n");
            assert_eq!(scan(&many, step), unmapped, "the most lines");
            many.truncate(many.len() - b"0 1000 1\n".len());
            many.extend_from_slice(b"60000 1 6000\n");
            assert_eq!(scan(&many, step), OwnerMap::Mapped, "a late covering line");
            let mut over = b"\n".repeat(MAP_LINES);
            over.extend_from_slice(b"0 1000 1");
            assert_eq!(scan(&over, step), OwnerMap::Unknown, "more lines than the kernel allows");
        }
    }

    /// no spec clause (D-X.1007: root's loader asks nothing of the overflow owner; any other
    /// owner is asked once and is the loader owner only when shown mapped; D-X.1008: an unknown
    /// answer gives no loader owner).
    #[test]
    fn loader_owner_of_root_reads_nothing() {
        let asked = core::cell::Cell::new(0u32);
        let probe = |u: u32| {
            asked.set(asked.get().saturating_add(1));
            if u == 65_534 { scan(b"0 1000 1\n", 64) } else { OwnerMap::Mapped }
        };
        assert_eq!((loader_owner_of(0, probe), asked.get()), (Some(0), 0));
        let probe = |u: u32| {
            asked.set(asked.get().saturating_add(1));
            if u == 65_534 { scan(b"0 1000 1\n", 64) } else { OwnerMap::Mapped }
        };
        assert_eq!((loader_owner_of(65_534, probe), asked.get()), (None, 1));
        assert_eq!(loader_owner_of(LOADER, |_| OwnerMap::Mapped), Some(LOADER));
        assert_eq!(loader_owner_of(65_534, |_| scan(b"0 0 4294967295\n", 64)), Some(65_534), "the overflow ID, mapped");
        assert_eq!(loader_owner_of(65_534, |_| scan(b"0 1000\n", 64)), None, "a map that cannot be read");
        assert_eq!(loader_owner_of(65_534, |_| OwnerMap::Unknown), None, "no answer");
        assert_eq!(loader_owner_of(LOADER, |_| OwnerMap::Unknown), None, "no overflow ID to compare with");
    }

    /// no spec clause (D-X.1008: an overflow-owned loader whose mapping cannot be told admits no
    /// overflow-owned file in a secure process, as one shown unmapped does; one shown mapped
    /// admits its owner's files).
    #[test]
    fn unknown_loader_mapping_admits_nothing() {
        let f = facts(S_IFREG | 0o644, 65_534, 10);
        let judge = |answer: OwnerMap| {
            let who = Who {
                secure: true,
                real_uid: || REAL,
                loader_owner: || loader_owner_of(65_534, |_| answer),
                owner_map: |_| answer,
            };
            verdict(Kind::Cache, &f, who)
        };
        assert_eq!(judge(OwnerMap::Unknown), Verdict::Ignored(Reason::Owner), "unknown");
        assert_eq!(judge(OwnerMap::Unmapped(Unmapped(65_534))), Verdict::Ignored(Reason::Owner), "unmapped");
        assert_eq!(judge(OwnerMap::Mapped), Verdict::Use, "mapped: the loader's owner");
    }

    /// no spec clause (D-X.254: the loader-owner query is lazy).
    #[test]
    fn loader_owner_is_lazy() {
        let m = S_IFREG | 0o644;
        assert!(!run(Kind::Cache, &facts(m, 0, 10), false, Some(LOADER)).1);
        assert!(!run(Kind::Cache, &facts(m, REAL, 10), false, Some(LOADER)).1);
        assert!(run(Kind::Cache, &facts(m, REAL, 10), true, Some(LOADER)).1);
        assert!(run(Kind::Cache, &facts(m, 3000, 10), false, Some(LOADER)).1);
        // Not asked once an earlier clause failed.
        assert!(!run(Kind::Cache, &facts(0o040_755, 3000, 10), false, Some(LOADER)).1);
    }

    /// no spec clause (D-X.254 mode clause: `mode & 0o022 == 0`; an ACL mask shows in the group bits).
    #[test]
    fn mode_clause() {
        for perm in [0o400, 0o444, 0o600, 0o644, 0o755, 0o4755, 0o2755, 0o1755, 0o705, 0o640] {
            assert_eq!(v(S_IFREG | perm, 0, 10, false), Verdict::Use, "{perm:o}");
        }
        // Group write (also what an ACL mask with write shows), other write, both.
        for perm in [0o020, 0o620, 0o664, 0o002, 0o646, 0o666, 0o777, 0o2775, 0o1777] {
            assert_eq!(v(S_IFREG | perm, 0, 10, false), Verdict::Ignored(Reason::Writable), "{perm:o}");
        }
    }

    /// no spec clause (D-X.254 size clause: each kind's bounds, both ends inclusive).
    #[test]
    fn size_clause() {
        let m = S_IFREG | 0o644;
        for k in [Kind::Preload, Kind::Cache, Kind::ExecList, Kind::LocaleArchive, Kind::LocaleFile, Kind::Zone, Kind::Library] {
            let (lo, hi) = k.bounds();
            let at = |n: i64| run(k, &facts(m, 0, n), false, None).0;
            let (lo, hi) = (lo.cast_signed(), hi.cast_signed());
            assert_eq!(at(lo), Verdict::Use, "{k:?} least");
            assert_eq!(at(hi), Verdict::Use, "{k:?} most");
            assert_eq!(at(hi + 1), Verdict::Ignored(Reason::TooLarge), "{k:?} over");
            if lo > 0 {
                assert_eq!(at(lo - 1), Verdict::Ignored(Reason::TooSmall), "{k:?} under");
            }
            assert_eq!(at(-1), Verdict::Ignored(Reason::TooSmall), "{k:?} negative");
        }
        // An empty allowlist fragment masks the vendor's: it is used.
        assert_eq!(run(Kind::ExecList, &facts(m, 0, 0), false, None).0, Verdict::Use);
        assert_eq!(run(Kind::Cache, &facts(m, 0, 0), false, None).0, Verdict::Ignored(Reason::TooSmall));
    }

    /// no spec clause (D-X.254 size clause: the bounds themselves, as the design table gives them).
    #[test]
    fn size_bounds_table() {
        assert_eq!(Kind::Preload.bounds(), (0, 1 << 20));
        assert_eq!(Kind::ExecList.bounds(), (0, 1 << 20));
        assert_eq!(Kind::Zone.bounds(), (0, 4 << 20));
        assert_eq!(Kind::Cache.bounds(), (1, 1 << 26));
        assert_eq!(Kind::LocaleArchive.bounds(), (1, 1 << 30));
        assert_eq!(Kind::LocaleFile.bounds(), (1, 1 << 28));
    }

    /// no spec clause (D-X.254: the clauses are checked in order type, owner, mode, size).
    #[test]
    fn clause_order() {
        let f = facts(0o040_777, 3000, i64::MAX);
        assert_eq!(run(Kind::Cache, &f, false, None).0, Verdict::Ignored(Reason::NotRegular));
        let f = facts(S_IFREG | 0o666, 3000, i64::MAX);
        assert_eq!(run(Kind::Cache, &f, false, None).0, Verdict::Ignored(Reason::Owner));
        let f = facts(S_IFREG | 0o666, 0, i64::MAX);
        assert_eq!(run(Kind::Cache, &f, false, None).0, Verdict::Ignored(Reason::Writable));
        let f = facts(S_IFREG | 0o644, 0, i64::MAX);
        assert_eq!(run(Kind::Cache, &f, false, None).0, Verdict::Ignored(Reason::TooLarge));
    }

    /// no spec clause (COMPAT-19 allowlist, owner ruling 2026-11-20: directories root-owned, not
    /// writable by group or others).
    #[test]
    fn directories() {
        assert!(dir_trusted(0o040_755, 0));
        assert!(!dir_trusted(0o040_755, 1));
        assert!(!dir_trusted(0o040_775, 0));
        assert!(!dir_trusted(0o040_757, 0));
        assert!(!dir_trusted(0o041_777, 0));
        assert!(!dir_trusted(S_IFREG | 0o644, 0));
    }

    /// no spec clause (COMPAT-19 allowlist: an object is root-owned, regular, not writable by
    /// group or others; it has no size bound, unlike a fragment).
    #[test]
    fn objects() {
        assert!(object_trusted(S_IFREG | 0o755, 0));
        assert!(!object_trusted(S_IFREG | 0o755, 1));
        assert!(!object_trusted(S_IFREG | 0o775, 0));
        assert!(!object_trusted(S_IFREG | 0o757, 0));
        assert!(!object_trusted(S_IFDIR | 0o755, 0));
        assert!(!object_trusted(0o010_644, 0));
    }

    /// no spec clause (TRUSTED-FILES-DESIGN section 4): a cache hit binds when the soname equals
    /// the name, extends it after a dot, or is absent.
    #[test]
    fn soname_binding() {
        assert!(soname_binds(b"libz.so.1", Some(b"libz.so.1")));
        assert!(soname_binds(b"libz.so", Some(b"libz.so.1")));
        assert!(soname_binds(b"libz.so", None));
        assert!(!soname_binds(b"libz.so.1", Some(b"libm.so.6")));
        assert!(!soname_binds(b"libz.so", Some(b"libzz.so.1")));
        // The name must be followed by a dot, not another character.
        assert!(!soname_binds(b"libz", Some(b"libzz.so.1")));
        assert!(!soname_binds(b"libz.so", Some(b"libz.sox")));
        assert!(!soname_binds(b"libz.so.1", Some(b"libz.so")));
        assert!(!soname_binds(b"libz", Some(b"")));
    }

    /// no spec clause (owner ruling #12478): only a secure process refuses a group- or
    /// other-writable library found by search.
    #[test]
    fn secure_library_mode() {
        assert!(library_refused(true, true, S_IFREG | 0o775));
        assert!(library_refused(true, true, S_IFREG | 0o757));
        assert!(!library_refused(true, true, S_IFREG | 0o755));
        assert!(!library_refused(false, true, S_IFREG | 0o777));
        assert!(!library_refused(true, false, S_IFREG | 0o777));
    }
}
