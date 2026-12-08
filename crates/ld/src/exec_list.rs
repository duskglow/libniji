//! COMPAT-19's per-object allowlist (owner ruling 2026-11-20, agreed with Yohane; D-27.66's
//! amendment): the parts that need no system call. A fragment is a file `*.conf` in the vendor
//! directory [`VENDOR_DIR`] or the administrator's [`ADMIN_DIR`]; an administrator's fragment
//! replaces the vendor's of the same name (an empty one masks it). Each line is one exact resolved
//! path (after symlinks) of an object allowed to ask for an executable stack: no patterns, no
//! comments, no trimming, compared byte for byte. The fragment, the object and the directories
//! holding them count only when owned by root and not writable by group or others ([`trusted`]).
//! The loader (`niji-boundary`) reads these files only on the `PT_GNU_STACK` executable branch and
//! never in a secure (`AT_SECURE`) process.

/// The vendor fragments' directory, NUL-terminated for the system call.
pub const VENDOR_DIR: &[u8] = b"/usr/lib/niji/execstack.d\0";
/// The administrator's fragments' directory, NUL-terminated for the system call.
pub const ADMIN_DIR: &[u8] = b"/etc/niji/execstack.d\0";
/// The `LD_DEBUG` category that logs each acceptance by the allowlist (also logged under `all`).
pub const DEBUG_CATEGORY: &[u8] = b"execstack";

/// The permission bits that make a file or directory writable by its group or by others.
const GROUP_OTHER_WRITE: u32 = 0o022;

/// Whether a file or directory with owner `uid` and mode `mode` can be trusted: root-owned and
/// not writable by group or others.
pub fn trusted(uid: u32, mode: u32) -> bool {
    uid == 0 && mode & GROUP_OTHER_WRITE == 0
}

/// Whether the directory entry `name` is a fragment, as the shell pattern `*.conf` matches: it ends
/// in `.conf` and does not begin with a dot.
pub fn is_fragment_name(name: &[u8]) -> bool {
    name.ends_with(b".conf") && !name.starts_with(b".")
}

/// The directory part of the absolute path `path` (`/` for an object at the root); `None` for a
/// path that is not absolute.
pub fn dir_of(path: &[u8]) -> Option<&[u8]> {
    if !path.starts_with(b"/") {
        return None;
    }
    let k = path.iter().rposition(|&b| b == b'/')?;
    path.get(..k.max(1))
}

/// A fragment read in pieces, searched for one line equal to `target`, byte for byte.
pub struct LineMatch<'a> {
    target: &'a [u8],
    /// Bytes of the current line seen so far, while they equal `target`'s first bytes.
    at: usize,
    /// The current line already differs from `target`.
    differs: bool,
    found: bool,
}

impl<'a> LineMatch<'a> {
    /// A search for the line `target` (an empty target matches nothing).
    pub fn new(target: &'a [u8]) -> Self {
        LineMatch { target, at: 0, differs: target.is_empty(), found: false }
    }

    /// The next bytes of the fragment; true once a whole line has equalled the target.
    pub fn feed(&mut self, bytes: &[u8]) -> bool {
        for &b in bytes {
            if self.found {
                break;
            }
            if b == b'\n' {
                self.end_line();
            } else if !self.differs {
                if self.target.get(self.at) == Some(&b) {
                    self.at = self.at.saturating_add(1);
                } else {
                    self.differs = true;
                }
            }
        }
        self.found
    }

    /// The end of the fragment: true when a line, the last one included (with or without a
    /// final newline), equalled the target.
    pub fn finish(&mut self) -> bool {
        if !self.found {
            self.end_line();
        }
        self.found
    }

    fn end_line(&mut self) {
        if !self.differs && self.at == self.target.len() {
            self.found = true;
        }
        self.at = 0;
        self.differs = self.target.is_empty();
    }
}

/// The value of the variable `name` (no `=`) in an environment block read in pieces (entries
/// `NAME=value`, each ended by a NUL byte, as `/proc/self/environ` holds them): the first entry
/// of that name, its first `N` bytes kept.
pub struct EnvValue<'a, const N: usize> {
    name: &'a [u8],
    /// Bytes of the current entry seen so far.
    at: usize,
    /// The current entry is not the one looked for.
    other: bool,
    value: [u8; N],
    len: usize,
    done: bool,
}

impl<'a, const N: usize> EnvValue<'a, N> {
    /// A search for the variable `name`.
    pub fn new(name: &'a [u8]) -> Self {
        EnvValue { name, at: 0, other: false, value: [0; N], len: 0, done: false }
    }

    /// The next bytes of the block.
    pub fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if self.done {
                return;
            }
            if b == 0 {
                if !self.other && self.at > self.name.len() {
                    self.done = true;
                    return;
                }
                self.at = 0;
                self.other = false;
                self.len = 0;
                continue;
            }
            if !self.other {
                let k = self.at;
                if k < self.name.len() {
                    self.other = self.name.get(k) != Some(&b);
                } else if k == self.name.len() {
                    self.other = b != b'=';
                } else if let Some(slot) = self.value.get_mut(self.len) {
                    *slot = b;
                    self.len = self.len.saturating_add(1);
                }
            }
            self.at = self.at.saturating_add(1);
        }
    }

    /// The value found (also when the block ended without a NUL after it), else `None`.
    pub fn value(&self) -> Option<&[u8]> {
        let found = self.done || (!self.other && self.at > self.name.len());
        found.then(|| self.value.get(..self.len).unwrap_or(&[]))
    }
}

/// Whether the `LD_DEBUG` value `value` asks for [`DEBUG_CATEGORY`]: one of its words (separated
/// by commas, colons or spaces, as ld.so(8) describes the variable) is `execstack` or `all`.
pub fn debug_asks(value: &[u8]) -> bool {
    value.split(|&b| b == b',' || b == b':' || b == b' ').any(|w| w == DEBUG_CATEGORY || w == b"all")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(target: &[u8], pieces: &[&[u8]]) -> bool {
        let mut m = LineMatch::new(target);
        pieces.iter().any(|p| m.feed(p)) || m.finish()
    }

    /// no spec clause (COMPAT-19 allowlist, owner ruling 2026-11-20: root-owned, not writable by
    /// group or others).
    #[test]
    fn trust() {
        assert!(trusted(0, 0o100644));
        assert!(trusted(0, 0o040755));
        assert!(!trusted(1, 0o100644));
        assert!(!trusted(0, 0o100664));
        assert!(!trusted(0, 0o100646));
        assert!(!trusted(0, 0o041777));
    }

    /// no spec clause (COMPAT-19 allowlist: fragments are `*.conf`, as the shell pattern matches).
    #[test]
    fn fragment_names() {
        assert!(is_fragment_name(b"vendor.conf"));
        assert!(is_fragment_name(b"a b.conf"));
        assert!(!is_fragment_name(b".hidden.conf"));
        assert!(!is_fragment_name(b".conf"));
        assert!(!is_fragment_name(b"x.conf~"));
        assert!(!is_fragment_name(b"x.cnf"));
    }

    /// no spec clause (the directory whose trust counts for an object).
    #[test]
    fn directory_of_a_path() {
        assert_eq!(dir_of(b"/usr/lib/x.so"), Some(&b"/usr/lib"[..]));
        assert_eq!(dir_of(b"/x.so"), Some(&b"/"[..]));
        assert_eq!(dir_of(b"x.so"), None);
        assert_eq!(dir_of(b"lib/x.so"), None);
    }

    /// no spec clause (COMPAT-19 allowlist: one exact path per line, taken literally).
    #[test]
    fn exact_lines() {
        let t = b"/opt/a/libx.so";
        assert!(matches(t, &[b"/opt/a/libx.so\n"]));
        assert!(matches(t, &[b"/opt/a/libx.so"]));
        assert!(matches(t, &[b"/other\n/opt/a/libx.so\n/more\n"]));
        assert!(matches(t, &[b"/other\n/opt/a/li", b"bx.so", b"\n"]));
        assert!(!matches(t, &[b"/opt/a/libx.so.1\n"]));
        assert!(!matches(t, &[b"/opt/a/libx.s\n"]));
        assert!(!matches(t, &[b" /opt/a/libx.so\n"]));
        assert!(!matches(t, &[b"/opt/a/libx.so \n"]));
        assert!(!matches(t, &[b"/opt/a/libx.so\r\n"]));
        assert!(!matches(t, &[b"/opt/a/*.so\n/opt/a/libx.s?\n/opt/a/\n"]));
        assert!(!matches(t, &[b""]));
        assert!(!matches(b"", &[b"\n\n"]));
        assert!(matches(b"/opt/a/*.so", &[b"/opt/a/*.so\n"]));
    }

    /// no spec clause (the first `LD_DEBUG` entry of the environment block).
    #[test]
    fn environment_value() {
        let find = |pieces: &[&[u8]]| {
            let mut e = EnvValue::<16>::new(b"LD_DEBUG");
            pieces.iter().for_each(|p| e.feed(p));
            e.value().map(<[u8]>::to_vec)
        };
        assert_eq!(find(&[b"A=1\0LD_DEBUG=execstack\0B=2\0"]), Some(b"execstack".to_vec()));
        assert_eq!(find(&[b"A=1\0LD_DE", b"BUG=all\0"]), Some(b"all".to_vec()));
        assert_eq!(find(&[b"LD_DEBUG=x\0LD_DEBUG=y\0"]), Some(b"x".to_vec()));
        assert_eq!(find(&[b"LD_DEBUG="]), Some(Vec::new()));
        assert_eq!(find(&[b"LD_DEBUGX=1\0XLD_DEBUG=1\0LD_DEBU=1\0"]), None);
        assert_eq!(find(&[b"LD_DEBUG\0"]), None);
        assert_eq!(find(&[b""]), None);
        assert_eq!(find(&[b"LD_DEBUG=0123456789abcdefXYZ\0"]), Some(b"0123456789abcdef".to_vec()));
    }

    /// no spec clause (ld.so(8): `LD_DEBUG` is a list of categories).
    #[test]
    fn debug_categories() {
        assert!(debug_asks(b"execstack"));
        assert!(debug_asks(b"libs,execstack"));
        assert!(debug_asks(b"libs:execstack"));
        assert!(debug_asks(b"libs execstack"));
        assert!(debug_asks(b"all"));
        assert!(!debug_asks(b"libs"));
        assert!(!debug_asks(b"execstacks"));
        assert!(!debug_asks(b""));
    }
}
