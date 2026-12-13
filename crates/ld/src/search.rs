//! Library search (plan/ph14/design.md §4, phase 14 DL-8, D-27.16; clause s27_1_c_1_1): the order
//! for a name without `/` (`DT_RPATH` of the requester and its loaders when the requester has no
//! `DT_RUNPATH`, `LD_LIBRARY_PATH`, the requester's `DT_RUNPATH`, the cache, the default
//! directories), the dynamic string tokens, the `glibc-hwcaps` subdirectories and libniji's pinned
//! sonames (R14-3 (a)), with the secure-mode rules of spec/security/threat-model.md "The dynamic
//! loader" (rules 1, 2, 3, 5 and 9; R14-15, R14-18).
//!
//! Pure logic without allocation: [`search`] hands each candidate path, in order, to a callback that
//! tries to open it and says whether it found a usable object. The boundary (`boundary/src/ld.rs`)
//! opens and maps; tests record the paths.

use crate::arch::Arch;
use crate::cache::Cache;
use core::ops::ControlFlow;
use niji_rt::cpu::Features;

/// The prefix of a build that names none (`NIJI_PREFIX` unset when `cargo xtask so` links the
/// interpreter): the sole-libc layout, where the cache is `/etc/ld.so.cache` and the system
/// directories are the default ones.
pub const DEFAULT_PREFIX: &str = "/";

/// The preload file below the prefix: `<prefix>/etc/ld.so.preload` ([`Prefix::preload_path`]).
pub const PRELOAD_FILE: &[u8] = b"etc/ld.so.preload";

/// The cache below the prefix (R14-3 (a)): `<prefix>/etc/ld.so.cache` ([`Prefix::cache_path`]).
pub const CACHE_FILE: &[u8] = b"etc/ld.so.cache";

/// Every configuration file the interpreter reads below its prefix, in the order the prefix record
/// holds their paths ([`prefix_record`]). The product build's interpreter trace
/// (`tools/hottext/ldso_trace.sh`, LDSO-TRACE-PREFIX) points each of these paths of the build's
/// prefix at a file that does not exist, so no trace reads the host's: a file the loader opens below
/// the prefix belongs in this list.
pub const CONFIG_FILES: &[&[u8]] = &[PRELOAD_FILE, CACHE_FILE];

/// [`PRELOAD_FILE`]'s and [`CACHE_FILE`]'s places in [`CONFIG_FILES`] and the record.
const PRELOAD_AT: usize = 0;
const CACHE_AT: usize = 1;

/// The symbol of the interpreter's installation prefix record ([`prefix_record`]). The prefix is
/// link-time data (D-27.121): `cargo xtask so` assembles the record and links it into the
/// interpreter, so one compile of the loader's crates serves every prefix.
pub const PREFIX_SYMBOL: &[u8] = b"__niji_ld_prefix";

/// The size of a prefix record ([`prefix_record`]).
pub const PREFIX_RECORD: usize = 256;

/// The longest installation prefix a record holds, without its trailing `/`s: each path in the
/// record repeats it.
pub const PREFIX_MAX: usize = prefix_max();

// Evaluated by the compiler only: an index out of range or an overflow is a build error.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
const fn prefix_max() -> usize {
    let (mut fixed, mut k) = (2, 0);
    while k < CONFIG_FILES.len() {
        fixed += CONFIG_FILES[k].len() + 2;
        k += 1;
    }
    (PREFIX_RECORD - fixed) / CONFIG_FILES.len()
}

/// The record of the installation prefix `prefix` (R14-3 (a), D-27.121): the length of `prefix`
/// without its trailing `/`s (two bytes, little-endian), then for each of [`CONFIG_FILES`] its path
/// `<trimmed prefix>/<file>` and a NUL, zero-padded to [`PREFIX_RECORD`] bytes. The paths are whole
/// so the loader opens them as they stand: no start joins them (a [`PathBuf`] for the preload path
/// would be 4 KiB of that start's deepest stack). `None` for a prefix that is not absolute, holds a
/// NUL or is longer than [`PREFIX_MAX`].
// Bounds checked before each index; evaluated by the build and the tests only.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
pub const fn prefix_record(prefix: &str) -> Option<[u8; PREFIX_RECORD]> {
    let p = prefix.as_bytes();
    if p.is_empty() || p[0] != b'/' {
        return None;
    }
    let mut n = p.len();
    while n > 0 && p[n - 1] == b'/' {
        n -= 1;
    }
    if n > PREFIX_MAX {
        return None;
    }
    let mut r = [0u8; PREFIX_RECORD];
    let len = n.to_le_bytes();
    (r[0], r[1]) = (len[0], len[1]);
    let (mut at, mut k) = (2, 0);
    while k < CONFIG_FILES.len() {
        let mut i = 0;
        while i < n {
            if p[i] == 0 {
                return None;
            }
            r[at + i] = p[i];
            i += 1;
        }
        r[at + n] = b'/';
        let file = CONFIG_FILES[k];
        let mut j = 0;
        while j < file.len() {
            r[at + n + 1 + j] = file[j];
            j += 1;
        }
        // The NUL is the zero already there.
        at += n + file.len() + 2;
        k += 1;
    }
    Some(r)
}

/// `/<file>` and its NUL: what follows `<prefix>` in the record's path of `file`.
// Bounds: `N` is `file.len() + 2`.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
const fn tail<const N: usize>(file: &[u8]) -> [u8; N] {
    let mut t = [0u8; N];
    t[0] = b'/';
    let mut j = 0;
    while j < file.len() {
        t[1 + j] = file[j];
        j += 1;
    }
    t
}
const PRELOAD_TAIL: [u8; PRELOAD_FILE.len() + 2] = tail(PRELOAD_FILE);
const CACHE_TAIL: [u8; CACHE_FILE.len() + 2] = tail(CACHE_FILE);
// `of_record` checks these two paths, in this order.
const _: () = assert!(CONFIG_FILES.len() == 2 && PRELOAD_AT == 0 && CACHE_AT == 1);

/// Whether `record` holds `want` at `at`.
fn holds<const N: usize>(record: &[u8], at: usize, want: &[u8; N]) -> bool {
    record.get(at..).and_then(|r| r.first_chunk::<N>()) == Some(want)
}

/// An installation prefix as the loader uses it (R14-3 (a)): a view of a record ([`prefix_record`])
/// that [`Prefix::of_record`] accepted. The accessors only slice the record, and never read past it
/// whatever it holds.
#[derive(Clone, Copy, Debug)]
pub struct Prefix<'a> {
    record: &'a [u8; PREFIX_RECORD],
}

impl<'a> Prefix<'a> {
    /// The prefix `record` holds, or `None` when the parts the accessors read are not what
    /// [`prefix_record`] makes: the length, an absolute prefix without a trailing `/` or a NUL, and
    /// each path. The padding is never read, so it is not checked.
    pub fn of_record(record: &'a [u8; PREFIX_RECORD]) -> Option<Prefix<'a>> {
        let px = Prefix { record };
        let (n, dir) = (px.len(), px.dir());
        let dir_ok = n <= PREFIX_MAX
            && dir.len() == n
            && (dir.is_empty() || (dir.first() == Some(&b'/') && dir.last() != Some(&b'/')))
            && !dir.contains(&0);
        // The first path's `<prefix>` is `dir` itself; the tails are fixed-size compares, which the
        // compiler expands inline (this runs at every loader start).
        let cache_at = n.wrapping_add(2).wrapping_add(PRELOAD_TAIL.len());
        let paths_ok = holds(record, n.wrapping_add(2), &PRELOAD_TAIL)
            && (n == 0 || record.get(cache_at..).and_then(|r| r.get(..n)) == Some(dir))
            && holds(record, cache_at.wrapping_add(n), &CACHE_TAIL);
        (dir_ok && paths_ok).then_some(px)
    }

    /// The prefix of a record known to be one [`prefix_record`] made (the loader's own, which the
    /// build checks after every link); nothing is checked here.
    pub fn of_checked(record: &'a [u8; PREFIX_RECORD]) -> Prefix<'a> {
        Prefix { record }
    }

    /// The length of the prefix without its trailing `/`s.
    fn len(&self) -> usize {
        let [lo, hi, ..] = *self.record;
        usize::from(u16::from_le_bytes([lo, hi]))
    }

    /// Path `k` of [`CONFIG_FILES`] in the record, with its NUL (empty past the record).
    fn path(&self, k: usize) -> &'a [u8] {
        let n = self.len();
        let mut at = 2usize;
        for (i, file) in CONFIG_FILES.iter().enumerate() {
            // A length from two bytes and a file name: no wrap.
            let len = n.wrapping_add(file.len()).wrapping_add(2);
            if i == k {
                return self.record.get(at..).and_then(|r| r.get(..len)).unwrap_or(&[]);
            }
            at = at.wrapping_add(len);
        }
        &[]
    }

    /// Whether the prefix is `/`: the system's default directories are then the default and the
    /// trusted ones, else `<prefix>/<libdir>` only.
    pub fn is_root(&self) -> bool {
        self.len() == 0
    }

    /// The prefix without its trailing `/`s: empty for `/`.
    pub fn dir(&self) -> &'a [u8] {
        self.record.get(2..).and_then(|r| r.get(..self.len())).unwrap_or(&[])
    }

    /// `<prefix>/etc/ld.so.preload` ([`PRELOAD_FILE`]) and its NUL.
    pub fn preload_path(&self) -> &'a [u8] {
        self.path(PRELOAD_AT)
    }

    /// `<prefix>/etc/ld.so.cache` ([`CACHE_FILE`]) and its NUL.
    pub fn cache_path(&self) -> &'a [u8] {
        self.path(CACHE_AT)
    }

    /// `<prefix>/<sub>` into `out` (no doubled `/` when the prefix is `/`).
    pub fn join(&self, sub: &[u8], out: &mut PathBuf) -> bool {
        out.clear();
        out.push(self.dir()) && out.push(b"/") && out.push(sub)
    }

    /// `<prefix>/<libdir>` ([`LIBDIR`]) into `out`, then `/<name>` when `name` is not empty: the
    /// directory of libniji's own libraries, or one of them.
    pub fn own_lib(&self, name: &[u8], out: &mut PathBuf) -> bool {
        self.join(LIBDIR.trim_matches('/').as_bytes(), out) && (name.is_empty() || (out.push(b"/") && out.push(name)))
    }

    /// Whether `dir` is a trusted directory (threat model rule 5): `<prefix>/<libdir>` and, when the
    /// prefix is `/`, exactly the default directories [`Arch::SYSTEM_DIRS`] (owner #4237). A
    /// trailing `/` is ignored.
    pub fn trusted<A: Arch>(&self, dir: &[u8]) -> bool {
        let dir = match dir {
            [rest @ .., b'/'] if !rest.is_empty() => rest,
            d => d,
        };
        let mut own = PathBuf::default();
        (self.own_lib(b"", &mut own) && own.as_bytes() == dir)
            || (self.is_root() && A::SYSTEM_DIRS.iter().any(|t| t.as_bytes() == dir))
    }

    /// Each trusted directory (threat model rule 5, the same set as [`Prefix::trusted`]), in the
    /// default search's order: the system's default directories when the prefix is `/`, else
    /// `<prefix>/<libdir>`. The walk stops when `each` breaks.
    pub fn trusted_dirs<A: Arch>(&self, each: &mut dyn FnMut(&[u8]) -> ControlFlow<()>) {
        if self.is_root() {
            let _ = A::SYSTEM_DIRS.iter().try_for_each(|d| each(d.as_bytes()));
            return;
        }
        let mut own = PathBuf::default();
        if self.own_lib(b"", &mut own) {
            let _ = each(own.as_bytes());
        }
    }
}

/// The directory below the prefix that holds libniji's libraries (R14-3 (a)): `NIJI_LIBDIR` when
/// the build sets it, else `lib`. The reference packages set `usr/lib/x86_64-linux-gnu`, the
/// multiarch directory of their sysroot (docs/install-packages.md, RELEASE-PACKAGING-DEB).
pub const LIBDIR: &str = match option_env!("NIJI_LIBDIR") {
    Some(d) => d,
    None => "lib",
};

/// The longest path the loader builds (Linux `PATH_MAX`, NUL included); a longer candidate is skipped.
pub const PATH_MAX: usize = 4096;

/// libniji's own sonames besides the loader (R14-3 (a), threat model rule 9): libc, libm and the
/// placeholder libraries (DL-1). They resolve to `<prefix>/<libdir>` ([`LIBDIR`]) before any search.
pub const PINNED: &[&str] =
    &["libc.so.6", "libm.so.6", "libpthread.so.0", "libdl.so.2", "librt.so.1", "libutil.so.1", "libanl.so.1", "libc_malloc_debug.so.0"];

/// A path being built, NUL-terminated on request.
pub struct PathBuf {
    buf: [u8; PATH_MAX],
    len: usize,
}

impl Default for PathBuf {
    fn default() -> Self {
        PathBuf { buf: [0; PATH_MAX], len: 0 }
    }
}

impl PathBuf {
    /// Empty the path.
    pub fn clear(&mut self) {
        self.len = 0;
    }
    /// Append `part`; false (and the path unusable) when it would not fit with a NUL.
    pub fn push(&mut self, part: &[u8]) -> bool {
        let Some(end) = self.len.checked_add(part.len()).filter(|&e| e < PATH_MAX) else {
            self.len = PATH_MAX;
            return false;
        };
        let Some(dst) = self.buf.get_mut(self.len..end) else { return false };
        dst.copy_from_slice(part);
        self.len = end;
        true
    }
    /// The path without its NUL (empty when it overflowed).
    pub fn as_bytes(&self) -> &[u8] {
        if self.len >= PATH_MAX { &[] } else { self.buf.get(..self.len).unwrap_or(&[]) }
    }
    /// The path with a NUL after it, for a system call (`None` when it overflowed).
    pub fn c_str(&mut self) -> Option<&[u8]> {
        if self.len >= PATH_MAX {
            return None;
        }
        *self.buf.get_mut(self.len)? = 0;
        self.buf.get(..=self.len)
    }
}

/// One object of the requester chain: its `DT_RPATH`, its `DT_RUNPATH` and its `$ORIGIN` (the
/// directory of its resolved path; `None` when unknown).
#[derive(Clone, Copy, Debug, Default)]
pub struct Scope<'a> {
    /// `DT_RPATH`.
    pub rpath: Option<&'a [u8]>,
    /// `DT_RUNPATH`.
    pub runpath: Option<&'a [u8]>,
    /// `$ORIGIN`.
    pub origin: Option<&'a [u8]>,
}

/// What the search may use besides the requester chain.
#[derive(Clone, Copy, Debug)]
pub struct Ctx<'a> {
    /// `AT_SECURE` (R14-18): no environment input, no relative or empty element, `$ORIGIN` only in
    /// a trusted directory.
    pub secure: bool,
    /// `LD_LIBRARY_PATH` (ignored in secure mode).
    pub library_path: Option<&'a [u8]>,
    /// `LD_ORIGIN_PATH`: `$ORIGIN` when an object's own is unknown (ignored in secure mode).
    pub origin_path: Option<&'a [u8]>,
    /// `$PLATFORM` ([`Arch::platform`]), decided when a path first expands the token ([`PlatformRef`]).
    pub platform: PlatformRef<'a>,
    /// The supported `glibc-hwcaps` subdirectories, highest first ([`Arch::hwcaps`]).
    pub hwcaps: &'a [&'a [u8]],
    /// The cache: none, one already read, or one read when a search first reaches it.
    pub cache: CacheRef<'a>,
    /// The installation prefix (R14-3 (a)): the pinned names' directory, the default and the
    /// trusted directories.
    pub prefix: Prefix<'a>,
}

/// The cache a search consults ([`Ctx::cache`]). [`CacheRef::Lazy`] lets a caller that may never
/// need it (program start, where every `DT_NEEDED` entry can be a path) open it only when a search
/// reaches the cache step; the caller's function reads it at most once and answers from then on.
#[derive(Clone, Copy, Default)]
pub enum CacheRef<'a> {
    /// No cache (none read, or unreadable or inconsistent: "no cache", threat model rule 5).
    #[default]
    None,
    /// A cache already read and parsed.
    Read(&'a Cache<'a>),
    /// A cache read on first use: the cell that keeps it and the function that reads it (the
    /// file's bytes and their reader; `None` when there is none). A plain function and a cell, not
    /// a closure object: a `dyn Fn` puts a vtable in the loader's relocated data, which every
    /// program start pays for in self-relocation (DL-START-SEARCH-3).
    Lazy(&'a LazyCache<'a>, fn() -> Option<(&'a [u8], Cache<'a>)>),
}

/// The cell behind [`CacheRef::Lazy`]: empty until a search first reaches the cache step, then the
/// cache read: its bytes, kept so the caller can release them (empty when there is no cache), and its
/// reader. A pair rather than an `Option` of one: the empty cell is then the bytes' null address, a
/// word `OnceCell::new` writes, so code reading the bytes of an empty cell never branches on memory
/// left unwritten (valgrind's memcheck reported the speculated read of a nested `Option`'s payload at
/// every program start, VALGRIND-DBG-RODATA).
pub type LazyCache<'a> = core::cell::OnceCell<(&'a [u8], Option<Cache<'a>>)>;

impl<'a> CacheRef<'a> {
    /// The cache, reading it now for [`CacheRef::Lazy`] (at most once per cell).
    pub fn get(self) -> Option<&'a Cache<'a>> {
        match self {
            CacheRef::None => None,
            CacheRef::Read(c) => Some(c),
            CacheRef::Lazy(cell, read) => cell.get_or_init(|| read().map_or((&[], None), |(f, c)| (f, Some(c)))).1.as_ref(),
        }
    }
}

impl<'a> From<Option<&'a Cache<'a>>> for CacheRef<'a> {
    fn from(c: Option<&'a Cache<'a>>) -> Self {
        c.map_or(CacheRef::None, CacheRef::Read)
    }
}

impl core::fmt::Debug for CacheRef<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            CacheRef::None => "None",
            CacheRef::Read(_) => "Read",
            CacheRef::Lazy(..) => "Lazy",
        })
    }
}

/// `$PLATFORM` as a search sees it ([`Ctx::platform`]): a name, or the CPU features and the vendor
/// function it is decided from when a path expands the token (D-27.111). Program start then
/// never asks the CPU's vendor unless a path names `$PLATFORM`. A plain function, not a closure
/// object, for the reason [`CacheRef::Lazy`] gives.
#[derive(Clone, Copy)]
pub enum PlatformRef<'a> {
    /// A name decided already.
    Name(&'a str),
    /// [`Arch::platform`] of these features with this vendor function, decided on use.
    Of(&'a Features, fn() -> bool),
}

impl<'a> PlatformRef<'a> {
    /// The token's value, deciding it now for [`PlatformRef::Of`].
    pub fn name<A: Arch>(self) -> &'a str {
        match self {
            PlatformRef::Name(n) => n,
            PlatformRef::Of(f, intel) => A::platform(f, intel),
        }
    }
}

impl<'a> From<&'a str> for PlatformRef<'a> {
    fn from(n: &'a str) -> Self {
        PlatformRef::Name(n)
    }
}

impl core::fmt::Debug for PlatformRef<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            PlatformRef::Name(n) => f.debug_tuple("Name").field(n).finish(),
            PlatformRef::Of(..) => f.write_str("Of"),
        }
    }
}

/// Whether `name` is one of libniji's pinned sonames.
pub fn pinned(name: &[u8]) -> bool {
    PINNED.iter().any(|p| p.as_bytes() == name)
}

/// The tokens and the value each expands to, in the order they are matched.
fn token(rest: &[u8]) -> Option<(&'static [u8], &[u8])> {
    for name in [&b"ORIGIN"[..], b"PLATFORM", b"LIB"] {
        if let Some(after) = rest.strip_prefix(b"{").and_then(|r| r.strip_prefix(name)).and_then(|r| r.strip_prefix(b"}")) {
            return Some((name, after));
        }
        if let Some(after) = rest.strip_prefix(name)
            && !after.first().is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'_') {
                return Some((name, after));
            }
    }
    None
}

/// Expand the dynamic string tokens of `elem` (`$ORIGIN`, `$LIB`, `$PLATFORM`, braced or not) into
/// `out`, for an object whose `$ORIGIN` is `origin`. `false` when the element must be skipped: an
/// unknown token, `$ORIGIN` unknown, or in secure mode `$ORIGIN` outside a trusted directory (threat
/// model rule 2) or a result that is empty or relative (rule 3). Outside secure mode an empty
/// result means the current directory.
pub fn expand<A: Arch>(elem: &[u8], origin: Option<&[u8]>, ctx: &Ctx<'_>, out: &mut PathBuf) -> bool {
    out.clear();
    let mut rest = elem;
    while let Some(at) = rest.iter().position(|&b| b == b'$') {
        if !out.push(rest.get(..at).unwrap_or(&[])) {
            return false;
        }
        let Some((name, after)) = token(rest.get(at.saturating_add(1)..).unwrap_or(&[])) else { return false };
        let value: &[u8] = match name {
            b"ORIGIN" => match (origin, ctx.secure) {
                (Some(o), true) if ctx.prefix.trusted::<A>(o) => o,
                (_, true) => return false,
                (Some(o), false) => o,
                (None, false) => match ctx.origin_path {
                    Some(o) => o,
                    None => return false,
                },
            },
            b"LIB" => A::LIB.as_bytes(),
            _ => ctx.platform.name::<A>().as_bytes(),
        };
        if !out.push(value) {
            return false;
        }
        rest = after;
    }
    if !out.push(rest) {
        return false;
    }
    match out.as_bytes().first() {
        Some(b'/') => true,
        _ if ctx.secure => false,
        None => out.push(b"."),
        Some(_) => true,
    }
}

/// Try `dir`'s supported `glibc-hwcaps` subdirectories, highest first, then `dir` itself.
fn in_dir(dir: &[u8], name: &[u8], ctx: &Ctx<'_>, path: &mut PathBuf, try_open: &mut dyn FnMut(&mut PathBuf) -> bool) -> bool {
    let dir = match dir {
        [rest @ .., b'/'] if !rest.is_empty() => rest,
        d => d,
    };
    for h in ctx.hwcaps {
        path.clear();
        if path.push(dir) && path.push(b"/glibc-hwcaps/") && path.push(h) && path.push(b"/") && path.push(name) && try_open(path) {
            return true;
        }
    }
    path.clear();
    path.push(dir) && path.push(b"/") && path.push(name) && try_open(path)
}

/// Each element of the search list `list` (separated by any byte of `seps`), expanded for `origin`,
/// tried as a directory.
fn in_list<A: Arch>(list: &[u8], seps: &[u8], origin: Option<&[u8]>, name: &[u8], ctx: &Ctx<'_>, try_open: &mut dyn FnMut(&mut PathBuf) -> bool) -> bool {
    let mut dir = PathBuf::default();
    let mut path = PathBuf::default();
    for elem in list.split(|b| seps.contains(b)) {
        if expand::<A>(elem, origin, ctx, &mut dir) && in_dir(dir.as_bytes(), name, ctx, &mut path, try_open) {
            return true;
        }
    }
    false
}

/// The directories a search for a bare, unpinned name by `chain[0]` tries, in [`search`]'s order,
/// each expanded (`RTLD_DI_SERINFO`, dlinfo(3)): the `DT_RPATH`s of the chain (when `chain[0]` has
/// no `DT_RUNPATH`; each object's own only while it has no `DT_RUNPATH`), `LD_LIBRARY_PATH`,
/// `chain[0]`'s `DT_RUNPATH`, then the default directories. The cache is not a directory and the
/// `glibc-hwcaps` subdirectories are tried inside each one, so neither is listed. The walk stops
/// when `each` breaks.
pub fn dirs<A: Arch>(chain: &[Scope<'_>], ctx: &Ctx<'_>, each: &mut dyn FnMut(&[u8]) -> ControlFlow<()>) {
    let me = chain.first().copied().unwrap_or_default();
    let program_origin = chain.last().and_then(|s| s.origin);
    let env_path = if ctx.secure { None } else { ctx.library_path };
    let mut dir = PathBuf::default();
    let mut list = |l: &[u8], seps: &[u8], origin: Option<&[u8]>, each: &mut dyn FnMut(&[u8]) -> ControlFlow<()>| {
        l.split(|b| seps.contains(b)).try_for_each(|elem| {
            if expand::<A>(elem, origin, ctx, &mut dir) { each(dir.as_bytes()) } else { ControlFlow::Continue(()) }
        })
    };
    if me.runpath.is_none() {
        for s in chain.iter().filter(|s| s.runpath.is_none()) {
            if s.rpath.is_some_and(|r| list(r, b":", s.origin, each).is_break()) {
                return;
            }
        }
    }
    if env_path.is_some_and(|p| list(p, b":;", program_origin, each).is_break()) {
        return;
    }
    if me.runpath.is_some_and(|r| list(r, b":", me.origin, each).is_break()) {
        return;
    }
    ctx.prefix.trusted_dirs::<A>(each);
}

/// Search for the object `name` needed by `chain[0]` (`chain[1..]`: the objects that loaded it, up
/// to the program), handing each candidate path to `try_open` until it returns true. Returns
/// whether an object was found. A name with `/` is tried as given (after token expansion); the
/// loader's own name ([`Arch::INTERP`]) is the caller's (the loader is already loaded).
pub fn search<A: Arch>(name: &[u8], chain: &[Scope<'_>], ctx: &Ctx<'_>, try_open: &mut dyn FnMut(&mut PathBuf) -> bool) -> bool {
    let me = chain.first().copied().unwrap_or_default();
    let program_origin = chain.last().and_then(|s| s.origin);
    let env_path = if ctx.secure { None } else { ctx.library_path };
    if name.contains(&b'/') {
        let mut path = PathBuf::default();
        return expand::<A>(name, me.origin, ctx, &mut path) && try_open(&mut path);
    }
    if name.contains(&b'$') {
        return false;
    }
    if pinned(name) {
        // R14-3 (a): LD_LIBRARY_PATH may override outside secure mode (testing a libc build); then
        // `<prefix>/<libdir>` only, never the cache, RPATH/RUNPATH or another default directory.
        if env_path.is_some_and(|p| in_list::<A>(p, b":;", program_origin, name, ctx, try_open)) {
            return true;
        }
        let mut path = PathBuf::default();
        return ctx.prefix.own_lib(name, &mut path) && try_open(&mut path);
    }
    if me.runpath.is_none() {
        for s in chain.iter().filter(|s| s.runpath.is_none()) {
            if s.rpath.is_some_and(|r| in_list::<A>(r, b":", s.origin, name, ctx, try_open)) {
                return true;
            }
        }
    }
    if env_path.is_some_and(|p| in_list::<A>(p, b":;", program_origin, name, ctx, try_open)) {
        return true;
    }
    if me.runpath.is_some_and(|r| in_list::<A>(r, b":", me.origin, name, ctx, try_open)) {
        return true;
    }
    let mut path = PathBuf::default();
    if let Some(found) = ctx.cache.get().and_then(|c| c.lookup(name, A::CACHE_FLAGS, ctx.hwcaps)) {
        path.clear();
        if path.push(found) && try_open(&mut path) {
            return true;
        }
    }
    // The default directories: the system's when the prefix is `/` (they include `/lib`), else
    // `<prefix>/<libdir>` only (R14-3 (a)).
    // One `in_dir` call site: the callers' closures then reach `try_open` as code pointers, not
    // vtables (four words of relocated data each, which every loader start pays for).
    let root = ctx.prefix.is_root();
    let mut own = PathBuf::default();
    if !root && !ctx.prefix.own_lib(b"", &mut own) {
        return false;
    }
    let system = A::SYSTEM_DIRS.iter().map(|d| d.as_bytes()).take(if root { usize::MAX } else { 0 });
    for dir in system.chain(core::iter::once(own.as_bytes()).take(usize::from(!root))) {
        if in_dir(dir, name, ctx, &mut path, try_open) {
            return true;
        }
    }
    false
}
