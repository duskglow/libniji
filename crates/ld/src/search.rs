//! Library search (plan/ph14/design.md §4, D-27.16; clause s27_1_c_1_1): the order
//! for a name without `/` (`DT_RPATH` of the requester and its loaders when the requester has no
//! `DT_RUNPATH`, `LD_LIBRARY_PATH`, the requester's `DT_RUNPATH`, the cache, the default
//! directories), the dynamic string tokens, the `glibc-hwcaps` subdirectories and libniji's pinned
//! sonames, with the secure-mode rules of spec/security/threat-model.md "The dynamic loader"
//! (rules 1, 2, 3, 5 and 9).
//!
//! Pure logic without allocation: [`search`] hands each candidate path, in order, to a callback that
//! tries to open it and says whether it found a usable object. The boundary (`boundary/src/ld.rs`)
//! opens and maps; tests record the paths.

use crate::arch::Arch;
use crate::cache::Cache;
use core::ops::ControlFlow;
use niji_rt::cpu::Features;

/// The compile-time installation prefix: `NIJI_PREFIX` when the build sets it, else `/`
/// (the sole-libc layout, where the cache is `/etc/ld.so.cache` and the system directories are the
/// default ones).
pub const PREFIX: &str = match option_env!("NIJI_PREFIX") {
    Some(p) => p,
    None => DEFAULT_PREFIX,
};

/// The prefix of a build that does not set `NIJI_PREFIX` ([`PREFIX`]); the product build's
/// interpreter trace reads it too (`ldso_prefix` in xtask so).
pub const DEFAULT_PREFIX: &str = "/";

/// The preload file below the prefix ([`prefixed`]): `<prefix>/etc/ld.so.preload`.
pub const PRELOAD_FILE: &[u8] = b"etc/ld.so.preload";

/// [`PRELOAD_FILE`]'s path ([`prefixed`]'s join) with its NUL, made when the loader is built: every
/// dynamic start opens it, and a [`PathBuf`] to build it would be 4 KiB of that start's deepest stack.
pub const PRELOAD_PATH: &[u8] = &PRELOAD_PATH_C;

const PRELOAD_PATH_C: [u8; joined_len(PREFIX, PRELOAD_FILE)] = joined(PREFIX, PRELOAD_FILE);
const _: () = assert!(PRELOAD_PATH_C.len() <= PATH_MAX, "the preload file's path is longer than PATH_MAX");

/// [`PREFIX`] without its trailing `/`s (as [`prefixed`] joins it).
// Evaluated only when the loader is built (PRELOAD_PATH_C): an index out of range or an overflow is a build error.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
const fn trimmed(prefix: &str) -> &[u8] {
    let (mut b, mut n) = (prefix.as_bytes(), prefix.len());
    while n > 0 && b[n - 1] == b'/' {
        n -= 1;
        b = b.split_at(n).0;
    }
    b
}

/// The length of `<trimmed prefix>/<sub>` and its NUL.
// Evaluated only when the loader is built (PRELOAD_PATH_C): an index out of range or an overflow is a build error.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
const fn joined_len(prefix: &str, sub: &[u8]) -> usize {
    trimmed(prefix).len() + 1 + sub.len() + 1
}

/// `<trimmed prefix>/<sub>` and a NUL, in `N` ([`joined_len`]) bytes.
// Evaluated only when the loader is built (PRELOAD_PATH_C): an index out of range or an overflow is a build error.
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
const fn joined<const N: usize>(prefix: &str, sub: &[u8]) -> [u8; N] {
    let mut out = [0u8; N];
    let p = trimmed(prefix);
    let mut i = 0;
    while i < p.len() {
        out[i] = p[i];
        i += 1;
    }
    out[i] = b'/';
    let mut j = 0;
    while j < sub.len() {
        out[i + 1 + j] = sub[j];
        j += 1;
    }
    out
}

/// The cache below the prefix ([`prefixed`]): `<prefix>/etc/ld.so.cache`.
pub const CACHE_FILE: &[u8] = b"etc/ld.so.cache";

/// Every configuration file the interpreter reads below its prefix. The product build's interpreter
/// trace (`tools/hottext/ldso_trace.sh`) points each of these paths of the build's
/// prefix at a file that does not exist, so no trace reads the host's: a file the loader opens below
/// the prefix belongs in this list.
pub const CONFIG_FILES: &[&[u8]] = &[PRELOAD_FILE, CACHE_FILE];

/// The directory below the prefix that holds libniji's libraries: `NIJI_LIBDIR` when
/// the build sets it, else `lib`. The reference packages set `usr/lib/x86_64-linux-gnu`, the
/// multiarch directory of their sysroot (docs/install-packages.md).
pub const LIBDIR: &str = match option_env!("NIJI_LIBDIR") {
    Some(d) => d,
    None => "lib",
};

/// The longest path the loader builds (Linux `PATH_MAX`, NUL included); a longer candidate is skipped.
pub const PATH_MAX: usize = 4096;

/// libniji's own sonames besides the loader (threat model rule 9): libc, libm and the
/// placeholder libraries. They resolve to `<prefix>/<libdir>` ([`LIBDIR`]) before any search.
pub const PINNED: &[&str] =
    &["libc.so.6", "libm.so.6", "libpthread.so.0", "libdl.so.2", "librt.so.1", "libutil.so.1", "libanl.so.1", "libc_malloc_debug.so.0"];

/// How a candidate path came to be tried ([`search`]'s second argument to its callback): the
/// binding guard judges a candidate by where the name led to it, and `la_objsearch` maps it to
/// `LA_SER_*`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Via {
    /// A path given directly (a name with `/`, or a trusted preload/audit directory).
    Listed,
    /// A directory from `DT_RPATH` or `DT_RUNPATH`.
    Runpath,
    /// A directory from `LD_LIBRARY_PATH` (or `--library-path`).
    Libpath,
    /// The cache's answer for the name.
    Cache,
    /// A default (system) directory, including the pinned libraries' own directory.
    Default,
}

impl Via {
    /// Whether the candidate came from an explicitly listed path or search list rather than the
    /// cache or default directories.
    #[must_use]
    pub const fn is_listed(self) -> bool {
        matches!(self, Self::Listed | Self::Runpath | Self::Libpath)
    }

    /// Corresponding `LA_SER_*` flag for `la_objsearch` (`rtld-audit(7)`).
    #[must_use]
    pub const fn audit_flag(self, secure: bool) -> u32 {
        let base = match self {
            Self::Listed => crate::audit::LA_SER_ORIG,
            Self::Runpath => crate::audit::LA_SER_RUNPATH,
            Self::Libpath => crate::audit::LA_SER_LIBPATH,
            Self::Cache => crate::audit::LA_SER_CONFIG,
            Self::Default => crate::audit::LA_SER_DEFAULT,
        };
        if secure { base | crate::audit::LA_SER_SECURE } else { base }
    }
}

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

/// Join `prefix` and `sub` without duplicate slashes.
fn prefixed_in(prefix: &str, sub: &[u8], out: &mut PathBuf) -> bool {
    out.clear();
    out.push(prefix.trim_end_matches('/').as_bytes()) && out.push(b"/") && out.push(sub)
}

/// Join the configured sysroot with a relative DSO path without duplicate slashes.
pub fn prefixed(sub: &[u8], out: &mut PathBuf) -> bool {
    prefixed_in(PREFIX, sub, out)
}

/// `<prefix>/<libdir>` into `out`, then `/<name>` when `name` is not empty.
fn own_lib_in(prefix: &str, libdir: &str, name: &[u8], out: &mut PathBuf) -> bool {
    prefixed_in(prefix, libdir.trim_matches('/').as_bytes(), out)
        && (name.is_empty() || (out.push(b"/") && out.push(name)))
}

/// `<prefix>/<libdir>` ([`LIBDIR`]) into `out`, then `/<name>` when `name` is not empty: the
/// directory of libniji's own libraries, or one of them.
pub fn own_lib(name: &[u8], out: &mut PathBuf) -> bool {
    own_lib_in(PREFIX, LIBDIR, name, out)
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
    /// `AT_SECURE`: no environment input, no relative or empty element, `$ORIGIN` only in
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
    /// Where the `LD_DEBUG=libs` lines go ([`LibsLog`]); `None` (the usual case) writes nothing.
    pub libs_log: Option<LibsLog>,
}

/// The writer of one `LD_DEBUG=libs` line: the parts in order, which the writer puts after
/// [`LIBS_PREFIX`] and ends with a newline. Set only outside secure mode (ld.so(8)).
pub type LibsLog = fn(&[&[u8]]);

/// Whether the searches log ([`LibsLog`]): `debug`, the `LD_DEBUG` value, asks for `libs` or
/// `all`, and the process is not secure (ld.so(8): `LD_DEBUG` is ignored in secure mode).
#[must_use]
pub fn libs_asked(secure: bool, debug: Option<&[u8]>) -> bool {
    !secure && debug.is_some_and(|v| niji_trust::env::debug_asks_for(v, b"libs"))
}

/// The start of every `LD_DEBUG=libs` line (as the `execstack` and `trust` categories start theirs).
pub const LIBS_PREFIX: &[u8] = b"ld.so: libs: ";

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
    /// program start would pay for in self-relocation.
    Lazy(&'a LazyCache<'a>, fn() -> Option<(&'a [u8], Cache<'a>)>),
}

/// The cell behind [`CacheRef::Lazy`]: empty until a search first reaches the cache step, then the
/// cache read: its bytes, kept so the caller can release them (empty when there is no cache), and its
/// reader. A pair rather than an `Option` of one: the empty cell is then the bytes' null address, a
/// word `OnceCell::new` writes, so code reading the bytes of an empty cell never branches on memory
/// left unwritten (avoiding a speculated read of a nested `Option`'s uninitialised payload under
/// valgrind memcheck).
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

/// Whether `dir` is a trusted directory (threat model rule 5): `<prefix>/<libdir>` and, when the prefix
/// is `/`, exactly the default directories [`Arch::SYSTEM_DIRS`]. A trailing `/` is
/// ignored.
pub fn trusted<A: Arch>(dir: &[u8]) -> bool {
    let dir = match dir {
        [rest @ .., b'/'] if !rest.is_empty() => rest,
        d => d,
    };
    let mut own = PathBuf::default();
    (own_lib(b"", &mut own) && own.as_bytes() == dir) || (PREFIX == "/" && A::SYSTEM_DIRS.iter().any(|t| t.as_bytes() == dir))
}

/// Each trusted directory (threat model rule 5, the same set as [`trusted`]), in the default
/// search's order: the system's default directories when the prefix is `/`, else
/// `<prefix>/<libdir>`. The walk stops when `each` breaks.
pub fn trusted_dirs<A: Arch>(each: &mut dyn FnMut(&[u8]) -> ControlFlow<()>) {
    if PREFIX == "/" {
        let _ = A::SYSTEM_DIRS.iter().try_for_each(|d| each(d.as_bytes()));
        return;
    }
    let mut own = PathBuf::default();
    if own_lib(b"", &mut own) {
        let _ = each(own.as_bytes());
    }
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

/// Whether `path` contains a `..` component.
#[cold]
fn has_parent_dir(path: &[u8]) -> bool {
    path.split(|&b| b == b'/').any(|c| c == b"..")
}

/// Expand the dynamic string tokens of `elem` (`$ORIGIN`, `$LIB`, `$PLATFORM`, braced or not) into
/// `out`, for an object whose `$ORIGIN` is `origin`. `false` when the element must be skipped: an
/// unknown token, `$ORIGIN` unknown, or in secure mode `$ORIGIN` non-leading, not at a path
/// boundary, or outside a trusted directory (threat model rule 2), or a result that is empty,
/// relative, or contains a `..` component (rule 3). Outside secure mode an empty result means the
/// current directory.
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
                (Some(o), true)
                    if out.as_bytes().is_empty()
                        && (after.is_empty() || after.first() == Some(&b'/'))
                        && trusted::<A>(o) =>
                {
                    o
                }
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
        Some(b'/') if !ctx.secure || !has_parent_dir(out.as_bytes()) => true,
        _ if ctx.secure => false,
        None => out.push(b"."),
        Some(_) => true,
    }
}

/// Try `dir`'s supported `glibc-hwcaps` subdirectories, highest first, then `dir` itself.
fn in_dir(dir: &[u8], name: &[u8], ctx: &Ctx<'_>, path: &mut PathBuf, via: Via, try_open: &mut dyn FnMut(&mut PathBuf, Via) -> bool) -> bool {
    let dir = match dir {
        [rest @ .., b'/'] if !rest.is_empty() => rest,
        d => d,
    };
    for h in ctx.hwcaps {
        path.clear();
        if path.push(dir) && path.push(b"/glibc-hwcaps/") && path.push(h) && path.push(b"/") && path.push(name) && try_open(path, via) {
            return true;
        }
    }
    path.clear();
    path.push(dir) && path.push(b"/") && path.push(name) && try_open(path, via)
}

/// Each element of the search list `list` (separated by any byte of `seps`), expanded for `origin`,
/// tried as a directory. An empty list searches nothing (never the current directory).
#[allow(clippy::too_many_arguments, reason = "internal search helper carrying Via source tag and search context")]
fn in_list<A: Arch>(
    what: &[u8],
    via: Via,
    list: &[u8],
    seps: &[u8],
    origin: Option<&[u8]>,
    name: &[u8],
    ctx: &Ctx<'_>,
    try_open: &mut dyn FnMut(&mut PathBuf, Via) -> bool,
) -> bool {
    if list.is_empty() {
        return false;
    }
    log_list(ctx, what, list);
    let mut dir = PathBuf::default();
    let mut path = PathBuf::default();
    for elem in list.split(|b| seps.contains(b)) {
        if expand::<A>(elem, origin, ctx, &mut dir) && in_dir(dir.as_bytes(), name, ctx, &mut path, via, try_open) {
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
    dirs_in::<A>(chain, ctx, PREFIX, LIBDIR, each);
}

fn dirs_in<A: Arch>(
    chain: &[Scope<'_>],
    ctx: &Ctx<'_>,
    prefix: &str,
    libdir: &str,
    each: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
) {
    let me = chain.first().copied().unwrap_or_default();
    let program_origin = chain.last().and_then(|s| s.origin);
    let env_path = if ctx.secure { None } else { ctx.library_path };
    let mut dir = PathBuf::default();
    let mut list = |l: &[u8], seps: &[u8], origin: Option<&[u8]>, each: &mut dyn FnMut(&[u8]) -> ControlFlow<()>| {
        if l.is_empty() {
            return ControlFlow::Continue(());
        }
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
    if prefix == "/" {
        let _ = A::SYSTEM_DIRS.iter().try_for_each(|d| each(d.as_bytes()));
        return;
    }
    let mut lib = PathBuf::default();
    if own_lib_in(prefix, libdir, b"", &mut lib) {
        let _ = each(lib.as_bytes());
    }
}

/// Search for the object `name` needed by `chain[0]` (`chain[1..]`: the objects that loaded it, up
/// to the program), handing each candidate path to `try_open` until it returns true. Returns
/// whether an object was found. A name with `/` is tried as given (after token expansion); the
/// loader's own name ([`Arch::INTERP`]) is the caller's (the loader is already loaded).
pub fn search<A: Arch>(name: &[u8], chain: &[Scope<'_>], ctx: &Ctx<'_>, try_open: &mut dyn FnMut(&mut PathBuf, Via) -> bool) -> bool {
    match ctx.libs_log {
        None => search_in::<A>(name, chain, ctx, try_open),
        Some(log) => logged::<A>(log, name, chain, ctx, try_open),
    }
}

/// [`search`] with `LD_DEBUG=libs`: the name, each list and candidate as it is tried, and the result.
#[cold]
#[inline(never)]
fn logged<A: Arch>(log: LibsLog, name: &[u8], chain: &[Scope<'_>], ctx: &Ctx<'_>, try_open: &mut dyn FnMut(&mut PathBuf, Via) -> bool) -> bool {
    log(&[b"find ", name]);
    let found = search_in::<A>(name, chain, ctx, &mut |p: &mut PathBuf, via: Via| {
        log(&[b"  trying ", p.as_bytes()]);
        try_open(p, via)
    });
    log(&[b"  ", name, if found { b": found" } else { b": not found" }]);
    found
}

/// Log, when `LD_DEBUG=libs` asks, that the search tries the list `what` = `list`.
fn log_list(ctx: &Ctx<'_>, what: &[u8], list: &[u8]) {
    if let Some(log) = ctx.libs_log {
        log(&[b"  search ", what, if list.is_empty() { b"" } else { b"=" }, list]);
    }
}

/// Log, when `LD_DEBUG=libs` asks, why a pinned name has its own search (D-27.16).
#[cold]
#[inline(never)]
fn log_pinned(log: LibsLog, name: &[u8]) {
    let mut own = PathBuf::default();
    let dir = if own_lib(b"", &mut own) { own.as_bytes() } else { &b"<prefix>/<libdir>"[..] };
    log(&[b"  ", name, b" is one of libniji's own libraries: only LD_LIBRARY_PATH (outside secure mode), then ", dir, b"; DT_RPATH, DT_RUNPATH, the cache and the default directories are not searched for it"]);
}

/// [`search`]'s order, each candidate handed to `try_open`.
fn search_in<A: Arch>(name: &[u8], chain: &[Scope<'_>], ctx: &Ctx<'_>, try_open: &mut dyn FnMut(&mut PathBuf, Via) -> bool) -> bool {
    let me = chain.first().copied().unwrap_or_default();
    let program_origin = chain.last().and_then(|s| s.origin);
    let env_path = if ctx.secure { None } else { ctx.library_path };
    if name.contains(&b'/') {
        let mut path = PathBuf::default();
        return expand::<A>(name, me.origin, ctx, &mut path) && try_open(&mut path, Via::Listed);
    }
    if name.contains(&b'$') {
        return false;
    }
    if pinned(name) {
        if let Some(log) = ctx.libs_log {
            log_pinned(log, name);
        }
        // LD_LIBRARY_PATH may override outside secure mode (testing a libc build); then
        // `<prefix>/<libdir>` only, never the cache, RPATH/RUNPATH or another default directory.
        if env_path.is_some_and(|p| {
            in_list::<A>(b"LD_LIBRARY_PATH", Via::Libpath, p, b":;", program_origin, name, ctx, try_open)
        }) {
            return true;
        }
        let mut path = PathBuf::default();
        return own_lib(name, &mut path) && try_open(&mut path, Via::Default);
    }
    if me.runpath.is_none() {
        for s in chain.iter().filter(|s| s.runpath.is_none()) {
            if s.rpath.is_some_and(|r| {
                in_list::<A>(b"DT_RPATH", Via::Runpath, r, b":", s.origin, name, ctx, try_open)
            }) {
                return true;
            }
        }
    }
    if env_path.is_some_and(|p| {
        in_list::<A>(b"LD_LIBRARY_PATH", Via::Libpath, p, b":;", program_origin, name, ctx, try_open)
    }) {
        return true;
    }
    if me.runpath.is_some_and(|r| in_list::<A>(b"DT_RUNPATH", Via::Runpath, r, b":", me.origin, name, ctx, try_open)) {
        return true;
    }
    let mut path = PathBuf::default();
    log_list(ctx, b"the cache", b"");
    if let Some(found) = ctx.cache.get().and_then(|c| c.lookup(name, A::CACHE_FLAGS, ctx.hwcaps)) {
        path.clear();
        if path.push(found) && try_open(&mut path, Via::Cache) {
            return true;
        }
    }
    // The default directories: the system's when the prefix is `/` (they include `/lib`), else
    // `<prefix>/<libdir>` only.
    log_list(ctx, b"the default directories", b"");
    if PREFIX == "/" {
        return A::SYSTEM_DIRS.iter().any(|d| in_dir(d.as_bytes(), name, ctx, &mut path, Via::Default, try_open));
    }
    let mut dir = PathBuf::default();
    own_lib(b"", &mut dir) && in_dir(dir.as_bytes(), name, ctx, &mut path, Via::Default, try_open)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]
mod tests {
    use super::{CacheRef, Ctx, PlatformRef, Scope, dirs_in};
    use crate::arch::X86_64;
    use alloc::vec::Vec;
    use core::ops::ControlFlow;

    /// s27_1_c_7: for a non-root prefix, `RTLD_DI_SERINFO` (`dirs`) lists `<prefix>/<libdir>`
    /// (`own_lib`) rather than a hardcoded `<prefix>/lib`.
    #[test]
    fn dirs_non_root_prefix_uses_configured_libdir() {
        let ctx = Ctx {
            secure: false,
            library_path: None,
            origin_path: None,
            platform: PlatformRef::Name("x86_64"),
            hwcaps: &[],
            cache: CacheRef::None,
            libs_log: None,
        };
        for (prefix, libdir, want) in [
            ("/opt/niji", "usr/lib/x86_64-linux-gnu", &b"/opt/niji/usr/lib/x86_64-linux-gnu"[..]),
            ("/opt/niji/", "/custom/lib/", b"/opt/niji/custom/lib"),
        ] {
            let mut got: Vec<Vec<u8>> = Vec::new();
            dirs_in::<X86_64>(&[Scope::default()], &ctx, prefix, libdir, &mut |d| {
                got.push(d.to_vec());
                ControlFlow::Continue(())
            });
            assert_eq!(got, alloc::vec![want.to_vec()]);
        }
    }
}
