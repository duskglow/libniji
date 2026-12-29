//! Message-catalog glue (spec §7.7, §7.8; D-7.5, D-7.6; Appendix D.2): the file access, the
//! environment and the locale `niji_legacy::intl` works through, the change counter
//! `_nl_msg_cat_cntr`, and the `nl_catd` descriptors of `catopen`.
//!
//! Catalog files are opened with `O_NONBLOCK` and used only when `fstat` shows a regular file, so a
//! FIFO never blocks. Compiled catalogs up to [`COPY_LIMIT`] bytes and the alias file are read into
//! a read-only anonymous mapping with a trailing NUL (so every string is terminated and in-place
//! truncation of the backing file cannot raise `SIGBUS`); larger compiled catalogs are mapped
//! read-only, falling back to a copy when a page-aligned file lacks a trailing NUL or mapping fails.
//! An `nl_catd` is a heap block of [`CAT_WORDS`] words: a tag, then the image's address, length,
//! file length and mapping length.

use niji_rt::cap::Alloc;
use core::sync::atomic::{AtomicUsize, Ordering::{Acquire, Relaxed, Release}};
#[cfg(feature = "selftest")]
use core::sync::atomic::AtomicBool;
#[cfg(feature = "selftest")]
use niji_kernel::uapi::{O_TRUNC, O_WRONLY};

use niji::catalog::xopen;
use niji::error::{Errno, KResult};
use niji::iconv::Codec;
use niji::locale::file::Cat;
use niji::locale::Locale;
use niji_kernel::fd::Fd;
use niji_kernel::mem::PAGE_SIZE;
use niji_kernel::path::KStr;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{Stat, MAP_ANONYMOUS, MAP_PRIVATE, O_CLOEXEC, O_NONBLOCK, O_RDONLY, PROT_READ, PROT_WRITE, S_IFMT, S_IFREG};
use niji_legacy::intl::{self, Identity, Image, Load, Setting};

use crate::sys::CSys;
use crate::{conv, data, heap, locale, process, raw, strz, tb};

/// The `LC_MESSAGES` category number.
const LC_MESSAGES: i32 = 5;
/// `NL_CAT_LOCALE`: `catopen` takes the locale from `LC_MESSAGES`.
const NL_CAT_LOCALE: i32 = 1;
/// Marks a live `nl_catd` ("licatd\0\0"); `catclose` clears it.
const TAG: usize = 0x6c69_6361_7464_0000;
const CAT_WORDS: usize = 5;
/// Maximum compiled catalog size read directly into a read-only anonymous mapping so in-place
/// truncation cannot raise `SIGBUS`. Larger catalogs fall back to a file-backed read-only mapping.
pub const COPY_LIMIT: usize = 4 << 20;
/// The bytes of an empty file's image.
static EMPTY: [u8; 1] = [0];

/// Test hook (`selftest` builds only): the catalog file-system calls made (`load`, `identity`).
#[cfg(feature = "selftest")]
pub static FS_CALLS: AtomicUsize = AtomicUsize::new(0);
/// Test hook (`selftest` builds only): the catalog and alias files mapped by a load.
#[cfg(feature = "selftest")]
pub static FILE_MAPS: AtomicUsize = AtomicUsize::new(0);
/// Test hook (`selftest` builds only): the reads (`pread`) of catalog and alias files.
#[cfg(feature = "selftest")]
pub static READS: AtomicUsize = AtomicUsize::new(0);
/// Test hook (`selftest` builds only): a catalog file's mapping fails as if the kernel refused it.
#[cfg(feature = "selftest")]
pub static FAIL_FILE_MAP: AtomicBool = AtomicBool::new(false);
/// Test hook (`selftest` builds only): a load empties the file (opened again, `O_TRUNC`) right
/// after its `fstat`, as another process might.
#[cfg(feature = "selftest")]
pub static EMPTY_AFTER_FSTAT: AtomicBool = AtomicBool::new(false);

/// The POSIX layer's side of the catalog state, anchored to a rank-2 borrow scope so `&Catalogs`
/// cannot promote to `'static`.
pub struct Catalogs<'id>(core::marker::PhantomData<fn(&'id ()) -> &'id ()>);

impl Catalogs<'_> {
    /// Run `f` with a scoped `Catalogs` witness that cannot escape or coerce to `'static`.
    #[inline(always)]
    pub fn with<R>(f: impl for<'id> FnOnce(&Catalogs<'id>) -> R) -> R {
        let catalogs = Catalogs(core::marker::PhantomData);
        f(&catalogs)
    }
}

fn identity(st: &Stat) -> Identity {
    let ns = u64::try_from(st.mtime.sec).unwrap_or(0).wrapping_mul(1_000_000_000).wrapping_add(u64::try_from(st.mtime.nsec).unwrap_or(0));
    [st.dev, st.ino, u64::try_from(st.size).unwrap_or(0), ns]
}

/// `f` with `path` as a kernel path (NUL-terminated in a buffer); `ENAMETOOLONG` beyond
/// `PATH_MAX`.
fn with_path<T>(path: &[u8], f: impl FnOnce(KStr<'_>) -> KResult<T>) -> KResult<T> {
    // A short path (the usual case: one per lookup) costs no clearing of PATH_MAX bytes.
    if path.len() < 256 {
        return terminated(&mut [0u8; 256], path, f);
    }
    terminated(&mut [0u8; intl::PATH_MAX], path, f)
}

/// `f` with `path` copied into `buf` and NUL-terminated there.
fn terminated<T>(buf: &mut [u8], path: &[u8], f: impl FnOnce(KStr<'_>) -> KResult<T>) -> KResult<T> {
    buf.get_mut(..path.len()).ok_or(Errno::ENAMETOOLONG)?.copy_from_slice(path);
    let z = buf.get(..=path.len()).ok_or(Errno::ENAMETOOLONG)?;
    f(KStr::from_nul_terminated(z).map_err(|_| Errno::ENOENT)?)
}

/// An empty image backed by static storage (no mapping to release).
fn empty_image(id: Identity) -> Load {
    Load::Image(Image {
        addr: EMPTY.as_ptr().expose_provenance(),
        len: 1,
        file_len: 0,
        map_len: 0,
        id,
    })
}

/// The image of the open regular file `fd` of `size` (non-zero) bytes, a compiled catalog (see the
/// module documentation; D-7.5):
/// * `size <= COPY_LIMIT`: read directly into a read-only anonymous mapping via [`copy_of`], so
///   in-place truncation (whether page-aligned or not) produces a short copy and never raises
///   `SIGBUS`.
/// * `size > COPY_LIMIT`: mapped read-only (falling back to [`copy_of`] on page-aligned files
///   without a trailing NUL or if mapping fails).
fn image_of(fd: Fd, size: usize, id: Identity) -> Load {
    if size <= COPY_LIMIT {
        return copy_of(fd, size, id);
    }
    let len = if size.is_multiple_of(PAGE_SIZE) {
        if !ends_in_nul(fd, size) {
            return copy_of(fd, size, id);
        }
        size
    } else {
        size.saturating_add(1)
    };
    // The hook asks for neither a private nor a shared mapping, which the kernel refuses (EINVAL).
    #[cfg(feature = "selftest")]
    let flags = if FAIL_FILE_MAP.load(Relaxed) { 0 } else { MAP_PRIVATE };
    #[cfg(not(feature = "selftest"))]
    let flags = MAP_PRIVATE;
    let Ok(region) = CSys.mmap(0, size, PROT_READ, flags, Some(fd), 0) else {
        return copy_of(fd, size, id);
    };
    #[cfg(feature = "selftest")]
    FILE_MAPS.fetch_add(1, Relaxed);
    Load::Image(Image { addr: region.addr(), len, file_len: size, map_len: size, id })
}

/// Whether byte `size - 1` of `fd` is a NUL, read with `pread` (an error, or a file shorter now: no).
fn ends_in_nul(fd: Fd, size: usize) -> bool {
    let Ok(at) = i64::try_from(size.wrapping_sub(1)) else { return false };
    let mut last = [1u8];
    loop {
        #[cfg(feature = "selftest")]
        READS.fetch_add(1, Relaxed);
        match CSys.pread(fd, &mut last, at) {
            Err(Errno::EINTR) => {}
            Ok(1) => return last == [0],
            _ => return false,
        }
    }
}

/// The file `fd`'s first `size` bytes (fewer if it is shorter now) in a read-only anonymous
/// mapping, with a NUL after them.
#[inline(never)]
fn copy_of(fd: Fd, size: usize, id: Identity) -> Load {
    if size == 0 {
        return empty_image(id);
    }
    let Some(map_len) = size.checked_add(1) else { return Load::Missing(Errno::ENOMEM) };
    let Ok(copy) = CSys.mmap(0, map_len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, None, 0).map(|r| r.addr()) else {
        return Load::Missing(Errno::ENOMEM);
    };
    let read_res = conv::with_own_bytes(copy, size, |dst| {
        let mut got = 0usize;
        while let Some(rest) = dst.get_mut(got..).filter(|r| !r.is_empty()) {
            #[cfg(feature = "selftest")]
            READS.fetch_add(1, Relaxed);
            let Ok(off) = i64::try_from(got) else { return Err(Errno::EFBIG) };
            match CSys.pread(fd, rest, off) {
                Ok(0) => break,
                Ok(n) => got = got.saturating_add(n),
                Err(Errno::EINTR) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(got)
    });
    match read_res {
        Some(Ok(0)) => {
            let _ = raw::munmap(copy, map_len);
            empty_image(id)
        }
        Some(Ok(got)) => {
            let _ = raw::mprotect(copy, map_len, i32::try_from(PROT_READ).unwrap_or(1));
            Load::Image(Image { addr: copy, len: got.saturating_add(1), file_len: got, map_len, id })
        }
        Some(Err(e)) => {
            let _ = raw::munmap(copy, map_len);
            Load::Missing(e)
        }
        None => {
            let _ = raw::munmap(copy, map_len);
            Load::Missing(Errno::ENOMEM)
        }
    }
}

/// The image of the regular file at `path`: a compiled catalog's by [`image_of`]; a text file's
/// (`text`: the alias file, which does not end in a NUL) read straight into its copy, never mapped,
/// so no page of it is touched twice.
fn open_image(path: &[u8], text: bool) -> Load {
    #[cfg(feature = "selftest")]
    FS_CALLS.fetch_add(1, Relaxed);
    let fd = match with_path(path, |p| CSys.openat(Fd::CWD, p, O_RDONLY | O_CLOEXEC | O_NONBLOCK, 0)) {
        Ok(fd) => fd,
        Err(e) => return Load::Missing(e),
    };
    let st = CSys.fstat(fd);
    #[cfg(feature = "selftest")]
    if EMPTY_AFTER_FSTAT.load(Relaxed) {
        let _ = with_path(path, |p| CSys.openat(Fd::CWD, p, O_WRONLY | O_TRUNC | O_CLOEXEC, 0)).map(|w| CSys.close(w));
    }
    let r = match st {
        Ok(st) if st.mode & S_IFMT == S_IFREG => match usize::try_from(st.size) {
            Ok(0) => empty_image(identity(&st)),
            Ok(size) if text => copy_of(fd, size, identity(&st)),
            Ok(size) => image_of(fd, size, identity(&st)),
            Err(_) => Load::NotRegular,
        },
        _ => Load::NotRegular,
    };
    let _ = CSys.close(fd);
    r
}

impl intl::Host for Catalogs<'_> {
    fn bytes_at(&self, addr: usize, len: usize) -> &[u8] {
        conv::mapped_bytes_for_catalog(self, addr, len)
    }

    fn words_at(&self, addr: usize, n: usize) -> &[AtomicUsize] {
        tb::words64_for_catalog(self, addr, n)
    }

    fn load(&self, path: &[u8]) -> Load {
        open_image(path, false)
    }

    fn load_text(&self, path: &[u8]) -> Load {
        open_image(path, true)
    }

    fn unload(&self, image: &Image) {
        if image.map_len != 0 {
            let _ = raw::munmap(image.addr, image.map_len);
        }
    }

    fn identity(&self, path: &[u8]) -> Option<Identity> {
        #[cfg(feature = "selftest")]
        FS_CALLS.fetch_add(1, Relaxed);
        with_path(path, |p| CSys.fstatat(Fd::CWD, p, 0)).ok().map(|st| identity(&st))
    }

    fn language(&self) -> Option<&[u8]> {
        niji_kernel::phase! { first_use(gettext), zeroed;
            // Remembered across lookups: `translate` holds its lock here.
            static LANGUAGE: process::EnvMemo = process::EnvMemo::new();
        }
        if process::secure() { None } else { LANGUAGE.getenv(b"LANGUAGE") }.map(|a| strz::env_value_for_catalog(self, a))
    }

    fn locale(&self) -> &'static Locale {
        locale::current()
    }

    fn codec(&self, name: &[u8]) -> Option<Codec> {
        if name.is_empty() { None } else { crate::iconv::codec_named(name).ok() }
    }

    fn charmap_at(&self, addr: usize) -> &'static niji::charmap::Charmap {
        // The address of a charmap a codec held (this host's `codec`, or a loaded locale's): one
        // `niji_legacy::global_locale` leaked, as `tb::charmap_at` requires.
        crate::tb::charmap_at(addr)
    }
}

fn count_change(changed: bool) {
    if changed {
        data::_nl_msg_cat_cntr.fetch_add(1, Release);
    }
}

/// `setlocale` changed the global locale: catalogs may change (`_nl_msg_cat_cntr` moves).
pub fn locale_changed() {
    intl::locale_changed();
    count_change(true);
}

fn text(t: KResult<Option<&[u8]>>) -> Option<&[u8]> {
    t.ok().flatten()
}

/// `dcgettext(domain, msgid, category)`: the translation's address, or `msgid` (its address).
pub fn dcgettext(domain: KResult<Option<&[u8]>>, msgid: usize, id: KResult<Option<&[u8]>>, category: i32) -> usize {
    let Some(id) = text(id) else { return msgid };
    Catalogs::with(|c| intl::translate(&CSys, c, text(domain), id, None, category)).unwrap_or(msgid)
}

/// Translate a message key in the active default text domain.
pub fn gettext(msgid: usize, id: KResult<Option<&[u8]>>) -> usize {
    dcgettext(Ok(None), msgid, id, LC_MESSAGES)
}

/// `dcngettext(domain, msgid, msgid_plural, n, category)`: the translation's address, or `msgid`
/// for `n == 1` and `msgid_plural` otherwise.
pub fn dcngettext(domain: KResult<Option<&[u8]>>, msgid: usize, id: KResult<Option<&[u8]>>, plural: usize, n: u64, category: i32) -> usize {
    let untranslated = if n == 1 { msgid } else { plural };
    let Some(id) = text(id) else { return untranslated };
    Catalogs::with(|c| intl::translate(&CSys, c, text(domain), id, Some(n), category)).unwrap_or(untranslated)
}

/// `textdomain(name)`: the default domain's text, or NULL (memory exhausted).
pub fn textdomain(name: KResult<Option<&[u8]>>) -> usize {
    Catalogs::with(|c| intl::textdomain(&CSys, c, text(name))).map_or(0, |(a, changed)| {
        count_change(changed);
        a
    })
}

fn bind(which: Setting, domain: KResult<Option<&[u8]>>, value: KResult<Option<&[u8]>>) -> usize {
    let r = Catalogs::with(|c| intl::bind(&CSys, c, which, text(domain), text(value)));
    data::_nl_domain_bindings.store(intl::bindings_head(), Release);
    r.map_or(0, |(a, changed)| {
        count_change(changed);
        a
    })
}

/// Query or set the base catalog directory path for a message catalog.
pub fn bindtextdomain(domain: KResult<Option<&[u8]>>, dir: KResult<Option<&[u8]>>) -> usize {
    bind(Setting::Directory, domain, dir)
}

/// Query or set the output character encoding for a message catalog.
pub fn bind_textdomain_codeset(domain: KResult<Option<&[u8]>>, codeset: KResult<Option<&[u8]>>) -> usize {
    bind(Setting::Codeset, domain, codeset)
}

// ------------------------------------------------------------------------------ §7.8

/// `catopen(name, flag)`: the descriptor, or the error (a NULL name is `EINVAL`, decision).
pub fn catopen(al: Alloc<'_>, name: KResult<&[u8]>, flag: i32) -> KResult<usize> {
    let name = name.map_err(|_| Errno::EINVAL)?;
    let img = conv::with_scope(|scope| {
        let lang;
        let locale: &[u8] = if flag == NL_CAT_LOCALE {
            locale::current().name(Cat::Messages)
        } else {
            lang = process::getenv(b"LANG").map(|a| strz::env_value(scope, a)).filter(|v| !v.is_empty());
            lang.unwrap_or(b"C")
        };
        let nlspath = process::secure_getenv(b"NLSPATH").map(|a| strz::env_value(scope, a));
        Catalogs::with(|c| intl::catopen(c, nlspath, name, locale))
    })?;
    let Some(cd) = heap::alloc_words(al, CAT_WORDS) else {
        Catalogs::with(|c| intl::Host::unload(c, &img));
        return Err(Errno::ENOMEM);
    };
    tb::with_words64(cd, CAT_WORDS, |w| {
        for (slot, v) in w.iter().skip(1).zip([img.addr, img.len, img.file_len, img.map_len]) {
            slot.store(v, Relaxed);
        }
        if let Some(t) = w.first() {
            t.store(TAG, Release);
        }
    });
    Ok(cd)
}

/// The words of a live descriptor, bounded to `scope`, or `EBADF`.
fn descriptor<'a>(scope: &'a conv::Scope<'_>, cd: usize) -> KResult<&'a [AtomicUsize]> {
    if cd == 0 || cd == usize::MAX || !cd.is_multiple_of(8) {
        return Err(Errno::EBADF);
    }
    let w = tb::words64(scope, cd, CAT_WORDS);
    if w.first().map(|t| t.load(Acquire)) != Some(TAG) {
        return Err(Errno::EBADF);
    }
    Ok(w)
}

fn word(w: &[AtomicUsize], i: usize) -> usize {
    w.get(i).map_or(0, |x| x.load(Relaxed))
}

/// `catgets(cd, set, msg, default)`: the message's address, or `default` with the error:
/// `ENOMSG` for a message the catalog lacks (negative numbers included), `EBADF` for an invalid
/// descriptor (spec §7.8 and C0.1, POSIX; the reference leaves `errno` alone in both cases).
pub fn catgets(cd: usize, set: i32, msg: i32, default: usize) -> (usize, Option<Errno>) {
    conv::with_scope(|scope| {
        let w = match descriptor(scope, cd) {
            Ok(w) => w,
            Err(e) => return (default, Some(e)),
        };
        let (addr, len, file_len) = (word(w, 1), word(w, 2), word(w, 3));
        let found = conv::with_mapped_bytes(addr, len, |b| xopen::Cat::parse_header(b, file_len).and_then(|c| c.get(set, msg)));
        match found.and_then(|off| addr.checked_add(off)) {
            Some(a) => (a, None),
            None => (default, Some(Errno::ENOMSG)),
        }
    })
}

/// `catclose(cd)`.
pub fn catclose(cd: usize) -> KResult<()> {
    let img = conv::with_scope(|scope| {
        let w = descriptor(scope, cd)?;
        let img = Image { addr: word(w, 1), len: word(w, 2), file_len: word(w, 3), map_len: word(w, 4), id: [0; 4] };
        if let Some(t) = w.first() {
            t.store(0, Release);
        }
        Ok(img)
    })?;
    Catalogs::with(|c| intl::Host::unload(c, &img));
    heap::free_words(cd);
    Ok(())
}
