//! Locale glue (spec §7; D-7.7, D-7.8): the calling thread's current locale, `locale_t`
//! objects, the per-thread table pointers of `__ctype_b_loc` and its siblings, and the file
//! access `niji_legacy::global_locale` loads locales through.
//!
//! A `locale_t` is a heap block laid out as `struct __locale_struct` (29 words): `__locales`
//! (13 words; each holds the interned locale's handle, D-7.8), `__ctype_b`, `__ctype_tolower`,
//! `__ctype_toupper` (pointers into the `LC_CTYPE` tables, which header macros read), and
//! `__names` (13 pointers to the categories' names).

use niji_rt::cap::Alloc;
use core::sync::atomic::{AtomicUsize, Ordering::{Acquire, Relaxed, Release}};

use niji::error::{Errno, KResult};
use niji::locale::file::Cat;
use niji::locale::key::{self, Key};
use niji::ctype::Class;
use niji::locale::view::{LocaleView, EMPTY};
use niji::locale::{Ctype, Item, Locale};
use niji::mem::{OnHeap, Permanent};
use niji_kernel::fd::Fd;
use niji_kernel::path::KStr;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{MAP_ANONYMOUS, MAP_PRIVATE, O_CLOEXEC, O_DIRECTORY, O_NONBLOCK, O_RDONLY, PROT_READ, PROT_WRITE, S_IFMT, S_IFREG};
use niji_legacy::ctype_tables::{self, C_CLASS, C_TOLOWER, C_TOUPPER, ZERO};
use niji_legacy::global_locale::{self as gl, Mapper, Objects};

use niji_trust::trust::{Facts, Identity as TrustIdentity, Kind as TrustKind};

use crate::trusted::{Opened, open_judged};
use crate::sys::CSys;
use crate::{conv, heap, process, strz, tb};

/// `LC_GLOBAL_LOCALE`: `(locale_t) -1`.
pub const GLOBAL: usize = usize::MAX;

/// The POSIX layer's side of locale loading, anchored to a rank-2 borrow scope so `&Glue`
/// cannot promote to `'static`.
pub struct Glue<'id>(core::marker::PhantomData<fn(&'id ()) -> &'id ()>);

impl Glue<'_> {
    /// Run `f` with a scoped `Glue` witness that cannot escape or coerce to `'static`.
    #[inline(always)]
    pub fn with<R>(f: impl for<'id> FnOnce(&Glue<'id>) -> R) -> R {
        let glue = Glue(core::marker::PhantomData);
        f(&glue)
    }
}

impl Objects for Glue<'_> {
    fn view_at(&self, addr: usize) -> &'static LocaleView {
        tb::view_at(addr)
    }

    fn bytes_at(&self, addr: usize, len: usize) -> &'static [u8] {
        // Permanently mapped locale file or charmap (never unmapped once installed).
        conv::permanent_bytes(addr, len)
    }

    fn charmap_at(&self, addr: usize) -> &'static niji::charmap::Charmap {
        tb::charmap_at(addr)
    }

    fn slots_at(&self, addr: usize, len: usize) -> &'static [gl::Slot] {
        tb::locale_slots_at(addr, len)
    }

    fn words_at(&self, addr: usize, n: usize) -> &'static [AtomicUsize] {
        // A lookup index chunk or the charmap table: a leaked heap allocation of `n` words,
        // never freed for the rest of the process.
        tb::permanent_words64(addr, n)
    }
}

/// An interned locale's view, item tables and name live for the rest of the process (D-7.8).
/// Kept on the heap, a few kilobytes of them each opened a size class nothing else in a process
/// uses (a 256 KiB slab each, so a UTF-8 locale grew a program's heap by a whole segment step);
/// here they are packed into page chunks of their own instead. A
/// program whose allocator replaces `malloc` still sees them as `malloc` calls (D-X.156).
impl Permanent for Glue<'_> {
    fn slice<T: Copy + 'static>(&self, n: usize, fill: T) -> KResult<&'static mut [T]> {
        if heap::routed() {
            return OnHeap.slice(n, fill);
        }
        let size = core::mem::size_of::<T>().checked_mul(n).ok_or(Errno::ENOMEM)?;
        let alloc = perm_place(size, core::mem::align_of::<T>())?;
        let fresh = tb::permanent_uninit_slice::<T>(alloc, n).ok_or(Errno::ENOMEM)?;
        for e in fresh.iter_mut() {
            e.write(fill);
        }
        Ok(tb::filled(fresh))
    }

    fn value<T: 'static>(&self, value: T) -> KResult<&'static mut T> {
        if heap::routed() {
            return OnHeap.value(value);
        }
        let alloc = perm_place(core::mem::size_of::<T>(), core::mem::align_of::<T>())?;
        // Written, never dropped (permanent).
        Ok(tb::permanent_uninit::<T>(alloc).ok_or(Errno::ENOMEM)?.write(value))
    }
}

/// Linear token representing one unique allocation from the permanent locale arena.
/// Consumed by value in [`tb::permanent_uninit_slice`] / [`tb::permanent_uninit`] so each
/// region can be turned into `&'static mut` at most once.
pub(crate) struct PermAlloc {
    addr: core::num::NonZeroUsize,
    size: u32,
    align: u16,
}

impl PermAlloc {
    #[inline(always)]
    pub(crate) fn addr(&self) -> usize {
        self.addr.get()
    }
    #[inline(always)]
    pub(crate) fn size(&self) -> usize {
        usize::try_from(self.size).unwrap_or(0)
    }
    #[inline(always)]
    pub(crate) fn align(&self) -> usize {
        usize::from(self.align)
    }
}

niji_kernel::phase! { startup(fork), zeroed;
    /// The arena's lock, held across `fork` before the heap and reset on `_Fork`.
    pub(crate) static PERM_LOCK: niji_rt::sync::RawMutex = niji_rt::sync::RawMutex::new();
}
niji_kernel::phase! { first_use(setlocale), zeroed;
    /// The arena's next free byte and the end of its current chunk (0: no chunk yet).
    static PERM_NEXT: AtomicUsize = AtomicUsize::new(0);
}
niji_kernel::phase! { first_use(setlocale), zeroed;
    static PERM_END: AtomicUsize = AtomicUsize::new(0);
}
niji_kernel::phase! { first_use(setlocale);
    /// The size of the next chunk: 16 KiB first (one UTF-8 locale's data fits), doubling to 1 MiB.
    static PERM_CHUNK: AtomicUsize = AtomicUsize::new(16 << 10);
}
/// The largest chunk the doubling reaches.
const PERM_CHUNK_MAX: usize = 1 << 20;

/// In a threaded parent's `fork` or `_Fork` child: free [`PERM_LOCK`] and discard partial chunk
/// bounds if a vanished thread held the lock.
#[cold]
#[inline(never)]
pub(crate) fn after_fork_child() {
    if PERM_LOCK.is_locked() {
        PERM_END.store(0, Release);
        PERM_NEXT.store(0, Release);
    }
    PERM_LOCK.reset();
}

/// Inspect `(PERM_NEXT, PERM_END)` for fork-reset unit tests.
#[cfg(test)]
pub(crate) fn perm_bounds() -> (usize, usize) {
    (PERM_NEXT.load(Acquire), PERM_END.load(Acquire))
}

/// Set `(PERM_NEXT, PERM_END)` for fork-reset unit tests (caller holds `PERM_LOCK`).
#[cfg(test)]
pub(crate) fn set_perm_bounds(next: usize, end: usize) {
    PERM_NEXT.store(next, Release);
    PERM_END.store(end, Release);
}

/// `size` bytes aligned to `align` (a power of two) from the arena, for the rest of the process.
/// A request that does not fit the current chunk opens a new one (the old chunk's tail stays
/// unused); one larger than the next chunk size gets a chunk of its own size. Zero bytes: an
/// aligned address that needs no memory. Out of line and cold: once per interned locale.
#[cold]
#[inline(never)]
pub(crate) fn perm_place(size: usize, align: usize) -> KResult<PermAlloc> {
    let Ok(align_u16) = u16::try_from(align) else {
        return Err(Errno::EINVAL);
    };
    if !align.is_power_of_two() {
        return Err(Errno::EINVAL);
    }
    let Ok(size_u32) = u32::try_from(size) else {
        return Err(Errno::ENOMEM);
    };
    if size == 0 {
        let Some(addr) = core::num::NonZeroUsize::new(align) else {
            return Err(Errno::EINVAL);
        };
        return Ok(PermAlloc { addr, size: 0, align: align_u16 });
    }
    let _g = PERM_LOCK.lock(&CSys);
    let mask = align.wrapping_sub(1);
    let fits = |next: usize, end: usize| {
        let at = next.checked_add(mask)? & !mask;
        (at.checked_add(size)? <= end).then_some(at)
    };
    let (next, end) = (PERM_NEXT.load(Relaxed), PERM_END.load(Relaxed));
    // No chunk yet (both 0): nothing fits.
    let (at, new_end) = match fits(next, end) {
        Some(at) => (at, None),
        None => {
            let chunk = PERM_CHUNK.load(Relaxed);
            let need = size.checked_add(mask).and_then(|n| n.checked_add(4095)).ok_or(Errno::ENOMEM)? & !4095;
            let len = chunk.max(need);
            let region = CSys.mmap(0, len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, None, 0)?;
            PERM_CHUNK.store(chunk.saturating_mul(2).min(PERM_CHUNK_MAX), Relaxed);
            let base = region.addr();
            let end = base.checked_add(len).ok_or(Errno::ENOMEM)?;
            let at = fits(base, end).ok_or(Errno::ENOMEM)?;
            (at, Some(end))
        }
    };
    if let Some(end) = new_end {
        // Clear `PERM_END` before switching chunks so an interrupted `_Fork` never pairs an old
        // `PERM_NEXT` with the new chunk's `PERM_END`.
        PERM_END.store(0, Release);
        PERM_NEXT.store(at.saturating_add(size), Release);
        PERM_END.store(end, Release);
    } else {
        PERM_NEXT.store(at.saturating_add(size), Relaxed);
    }
    let Some(addr) = core::num::NonZeroUsize::new(at) else {
        return Err(Errno::ENOMEM);
    };
    Ok(PermAlloc { addr, size: size_u32, align: align_u16 })
}

/// `f` with `path` as a kernel path (NUL-terminated in a buffer).
fn with_path<T>(path: &[u8], f: impl FnOnce(KStr<'_>) -> Option<T>) -> Option<T> {
    let mut buf = [0u8; 1024];
    buf.get_mut(..path.len())?.copy_from_slice(path);
    *buf.get_mut(path.len())? = 0;
    f(KStr::from_nul_terminated(buf.get(..=path.len())?).ok()?)
}

/// A file's identity for `global_locale` (D-X.13): device, inode, size, and the modification
/// and change times.
fn identity_of(st: &niji_kernel::uapi::Stat) -> gl::Identity {
    let u = |v: i64| u64::from_ne_bytes(v.to_ne_bytes());
    [st.dev, st.ino, u(st.size), u(st.mtime.sec), u(st.mtime.nsec), u(st.ctime.sec), u(st.ctime.nsec)]
}

/// The kind of locale file at `path`: the archive or one category file.
fn trust_kind(path: &[u8]) -> TrustKind {
    if path.ends_with(b"/locale-archive") { TrustKind::LocaleArchive } else { TrustKind::LocaleFile }
}

/// A file's identity for `global_locale`, from the version the trust code names.
fn identity_from(id: &TrustIdentity) -> gl::Identity {
    let u = |v: i64| u64::from_ne_bytes(v.to_ne_bytes());
    [id.dev, id.ino, id.size, u(id.mtime.0), u(id.mtime.1), u(id.ctime.0), u(id.ctime.1)]
}

/// The version the trust code names, from a file's identity for `global_locale`.
fn trust_identity(id: &gl::Identity) -> TrustIdentity {
    let i = |v: u64| i64::from_ne_bytes(v.to_ne_bytes());
    TrustIdentity { dev: id[0], ino: id[1], size: id[2], mtime: (i(id[3]), i(id[4])), ctime: (i(id[5]), i(id[6])) }
}

/// `len` bytes of the file `fd` mapped read-only (the address), for [`open_judged`].
fn map_view(fd: i32, len: usize) -> Option<usize> {
    crate::raw::mmap(0, len, i32::try_from(PROT_READ).ok()?, i32::try_from(MAP_PRIVATE).ok()?, fd, 0).ok()
}

/// The locale file at `path`, mapped when the shared verdict trusts it (D-X.254, [`open_judged`]):
/// regular, owned by root or, in a process that is not secure, the real user (or the overflow ID
/// no uid_map range covers), not writable by group or others, within the kind's size bounds.
/// One that fails is as the file absent (`ENOENT`: the locale is not installed), and an owner or
/// mode refusal is reported once per file version.
fn map_trusted(path: &[u8]) -> KResult<(usize, usize, gl::Identity)> {
    let mut z = [0u8; 1024];
    z.get_mut(..path.len()).ok_or(Errno::ENAMETOOLONG)?.copy_from_slice(path);
    let kind = trust_kind(path);
    let secure = process::secure();
    let judge = |facts: &Facts| niji::trust_report::judge_file(&CSys, kind, facts, secure, path);
    match open_judged(z.get(..=path.len()).ok_or(Errno::ENAMETOOLONG)?, judge, map_view) {
        Opened::Mapped(file, id) => Ok((file.as_ptr().expose_provenance(), file.len(), identity_from(&id))),
        Opened::Ignored(..) | Opened::Absent => Err(Errno::ENOENT),
        Opened::Unmapped => Err(Errno::ENOMEM),
    }
}

/// Maximum charmap or alias file size copied into anonymous memory instead of file-mapped, so
/// in-place truncation cannot raise `SIGBUS`.
const PLAIN_COPY_LIMIT: usize = 4 << 20;

/// A charmap or the alias table at `path`, copied into read-only anonymous memory up to
/// [`PLAIN_COPY_LIMIT`] bytes (mapped read-only above it), with no verdict. Out of line: only
/// the locale files are on the start path, so these bytes stay out of the hot group.
#[cold]
#[inline(never)]
fn map_plain(path: &[u8]) -> KResult<(usize, usize, gl::Identity)> {
    // A path that does not fit the buffer names no file the kernel would open.
    let fd = with_path(path, |p| Some(CSys.openat(Fd::CWD, p, O_RDONLY | O_NONBLOCK | O_CLOEXEC, 0))).unwrap_or(Err(Errno::ENAMETOOLONG))?;
    let mapped = (|| {
        let st = CSys.fstat(fd)?;
        if st.mode & S_IFMT != S_IFREG {
            return Err(Errno::EINVAL);
        }
        let size = usize::try_from(st.size).map_err(|_| Errno::EFBIG)?;
        if size == 0 {
            return Ok((0, 0, identity_of(&st)));
        }
        let addr = if size <= PLAIN_COPY_LIMIT {
            crate::trusted::copy_exact(fd, size)?
        } else {
            CSys.mmap(0, size, PROT_READ, MAP_PRIVATE, Some(fd), 0)?.addr()
        };
        Ok((addr, size, identity_of(&st)))
    })();
    let _ = CSys.close(fd);
    mapped
}

impl Mapper for Glue<'_> {
    /// A file `map` returned (as version `id`) that is no locale file (bad magic, offsets outside
    /// it): reported once per version, as an ignored file is.
    #[cold]
    #[inline(never)]
    fn rejected(&self, path: &[u8], id: &gl::Identity) {
        let _ = niji::trust_report::report_refused(&CSys, trust_kind(path), &trust_identity(id), path, b"malformed", process::secure());
    }

    fn map(&self, path: &[u8], locale: bool) -> KResult<(usize, usize, gl::Identity)> {
        if locale {
            return map_trusted(path);
        }
        map_plain(path)
    }

    fn unmap(&self, addr: usize, len: usize) {
        // A mapping `map` made a moment ago and nothing has seen (D-7.7).
        let _ = crate::raw::munmap(addr, len);
    }

    #[cold]
    #[inline(never)]
    fn mapping_equals(&self, addr: usize, len: usize, other: &[u8]) -> bool {
        if len != other.len() {
            return false;
        }
        if len == 0 {
            return true;
        }
        conv::with_mapped_bytes(addr, len, |b| b == other)
    }

    fn identity(&self, path: &[u8]) -> Option<gl::Identity> {
        with_path(path, |p| CSys.fstatat(Fd::CWD, p, 0).ok()).map(|st| identity_of(&st))
    }

    fn read_prefix(&self, path: &[u8], buf: &mut [u8]) -> Option<usize> {
        let fd = with_path(path, |p| CSys.openat(Fd::CWD, p, O_RDONLY | O_CLOEXEC, 0).ok())?;
        let n = CSys.read(fd, buf).ok();
        let _ = CSys.close(fd);
        n
    }

    fn list_dir(&self, path: &[u8], f: &mut dyn FnMut(&[u8])) {
        let Some(fd) = with_path(path, |p| CSys.openat(Fd::CWD, p, O_RDONLY | O_DIRECTORY | O_CLOEXEC, 0).ok()) else { return };
        let mut buf = [0u8; 4096];
        while let Ok(n) = CSys.getdents64(fd, &mut buf) {
            if n == 0 {
                break;
            }
            // linux_dirent64: d_ino (8), d_off (8), d_reclen (2), d_type (1), d_name (NUL-terminated).
            let mut at = 0usize;
            while let Some(rec) = buf.get(at..n) {
                let Some(&[lo, hi]) = rec.get(16..18) else { break };
                let len = usize::from(u16::from_le_bytes([lo, hi]));
                let name = rec.get(19..len.min(rec.len())).unwrap_or(&[]);
                f(name.split(|&b| b == 0).next().unwrap_or(&[]));
                if len == 0 {
                    break;
                }
                at = at.saturating_add(len);
            }
        }
        let _ = CSys.close(fd);
    }

    fn locpath(&self) -> Option<&[u8]> {
        if process::secure() {
            return None;
        }
        process::getenv(crate::startup_names::LOCPATH).map(|a| strz::env_value_for_locale(self, a)).filter(|v| !v.is_empty())
    }
}

/// The interned handle a `locale_t` names (`LC_GLOBAL_LOCALE`: the global locale's).
fn handle_of(loc: usize) -> usize {
    view_of(loc).handle()
}

/// The locale a `locale_t` names (`LC_GLOBAL_LOCALE` and an invalid value: the global one).
pub fn of(loc: usize) -> &'static Locale {
    view_of(loc).locale()
}

/// The view of the locale a `locale_t` names (as [`of`]; D-7.13). An object's
/// words 0...12 hold the address of its view (the view is leaked, immutable and never freed,
/// D-7.13), so the common case is one load of the object's first word: no handle, no slot
/// table. `newlocale` over a `base` rewrites the words one atomic store at a time and a
/// reader takes one of them, so it sees the old view or the new one, never a mix; a `locale_t`
/// that `freelocale` released is the caller's error.
#[inline]
pub fn view_of(loc: usize) -> &'static LocaleView {
    if let Some(a) = tb::with_locale_object(loc, |w| w.first().map_or(0, |a| a.load(Acquire)))
        && a != 0
    {
        return tb::view_at(a);
    }
    view_of_special(loc)
}

/// [`view_of`] for `LC_GLOBAL_LOCALE`, a null or an invalid `locale_t`. Inline and call-free:
/// out of line, the call makes every caller save its arguments.
#[inline]
fn view_of_special(loc: usize) -> &'static LocaleView {
    Glue::with(|g| gl::view(g, if loc == GLOBAL || loc == 0 { gl::global_handle() } else { 0 }))
}

/// Whether wide character `c` has a class of `mask` in the calling thread's current locale
/// (`iswalpha`, ...), as the C `int`: the thread block's class-word table (D-5.11), one `%fs`
/// load, then the table's resolved block (D-5.10). A word that reads 0 (not stored yet, or a
/// process the runtime did not start) and a block not resolved yet take the view's path.
#[inline(always)]
pub fn isw(c: u32, mask: Class) -> i32 {
    let w = class_word();
    if w != 0
        && let Some(r) = tb::class_table_at(w).test(c, mask.0)
    {
        return r;
    }
    isw_view(c, mask)
}

/// The calling thread's `wclass` word (0x180) in a process the runtime started; 0 in one it did
/// not start, whatever another library keeps at that offset of its block (D-5.11:
/// the gate is the process's ownership word, as [`view_word`], never a flag in the block). The
/// `and` with a memory operand takes the place of the zero check's `test`. [`store_view`] stores
/// the word with `view`, so a non-zero word is the current view's class table.
#[inline(always)]
fn class_word() -> usize {
    tb::read::<tb::WClass>() & crate::thread::owned_mask()
}

/// `iswctype(c, desc)` in the calling thread's current locale: a standard class's mask (or
/// any value below 2^16) through [`isw`], a locale-defined class through the view.
#[inline(always)]
pub fn iswctype(c: u32, desc: u64) -> i32 {
    match u16::try_from(desc) {
        Ok(m) => isw(c, Class(m)),
        Err(_) => iswctype_defined(c, desc),
    }
}

/// [`iswctype`] for a descriptor of 2^16 or more (a locale-defined class, or no class).
#[cold]
#[inline(never)]
fn iswctype_defined(c: u32, desc: u64) -> i32 {
    ctype_tables::iswctype_view(c, desc, view())
}

/// [`isw`] through the current view (its class table resolves the block).
#[inline(never)]
fn isw_view(c: u32, mask: Class) -> i32 {
    view().isw_int(c, mask)
}

/// The calling thread's current locale view (D-7.13): its `view` word, one `%fs` load
/// ([`view_word`]: 0 in a process the runtime did not start, D-X.58); a word that reads 0 resolves
/// the thread's `uselocale` choice, else the global locale, in one cold call.
#[inline]
pub fn view() -> &'static LocaleView {
    match view_word() {
        0 => unstored_view_cold(),
        w => tb::view_at(w),
    }
}

/// `f` of the calling thread's current locale view ([`view`]), for an entry whose whole result is
/// one use of the view (`iswalpha`, `towupper`, `wcwidth`, `MB_CUR_MAX`, ...). The unstored case
/// (and the foreign one, D-X.58) is a tail call to [`unstored_with_view`], which takes `f` along,
/// so the stored path stays frameless: with [`view`] the cold call returns into the entry's own
/// code and costs every call a `push`/`pop` for the call's stack alignment. Give
/// `f` its arguments by value (`move`): a closure of at most two words travels in registers, so
/// the call stays a jump.
#[inline(always)]
pub fn with_view<R>(f: impl FnOnce(&'static LocaleView) -> R) -> R {
    match view_word() {
        0 => unstored_with_view(f),
        w => f(tb::view_at(w)),
    }
}

/// `iswalpha(wc)` and its siblings: class `mask` of `wc` in the calling thread's locale. Not
/// through [`with_view`]: its closure would be one function shared by the twelve entries, which
/// the compiler then calls instead of inlining; the unstored case is the same tail call.
#[inline(always)]
pub fn isw_int(wc: u32, mask: Class) -> i32 {
    match view_word() {
        0 => unstored_isw_int(wc, mask),
        w => tb::view_at(w).isw_int(wc, mask),
    }
}

/// [`isw_int`] when the `view` word reads 0 ([`unstored_view`]).
#[cold]
#[inline(never)]
fn unstored_isw_int(wc: u32, mask: Class) -> i32 {
    unstored_view().isw_int(wc, mask)
}

/// `towupper(wc)` (`upper`) or `towlower(wc)` in the calling thread's locale (shaped as
/// [`isw_int`]).
#[inline(always)]
pub fn wtrans(wc: u32, upper: bool) -> u32 {
    match view_word() {
        0 => unstored_wtrans(wc, upper),
        w => tb::view_at(w).wtrans(wc, upper),
    }
}

/// [`wtrans`] when the `view` word reads 0 ([`unstored_view`]).
#[cold]
#[inline(never)]
fn unstored_wtrans(wc: u32, upper: bool) -> u32 {
    unstored_view().wtrans(wc, upper)
}

/// [`with_view`] with the view's locale ([`current`]).
#[inline(always)]
pub fn with_current<R>(f: impl FnOnce(&'static Locale) -> R) -> R {
    with_view(move |v| f(v.locale()))
}

/// The calling thread's `view` word in a process the runtime started; 0 in one it did not start
/// (D-X.58), whatever another library keeps at that offset of its block. The word is ANDed with
/// [`owned_mask`](crate::thread::owned_mask): the `and` with a memory operand takes the place of
/// the `test` the zero check costs, so the gate adds no instruction to the stored path. Every
/// caller sends 0 to one cold function ([`unstored_view`]), which tests
/// [`owned`](crate::thread::owned) there: a test of the same word inline would keep the mask in
/// a register for it and cost the hot path a load and a move.
#[inline(always)]
fn view_word() -> usize {
    tb::read::<tb::View>() & crate::thread::owned_mask()
}

/// The view when [`view_word`] reads 0: the `uselocale` choice of a thread whose word is not
/// stored, in a process the runtime started; the registry words' choice in one it did not start
/// (D-X.58). Only cold functions call it.
#[inline(always)]
fn unstored_view() -> &'static LocaleView {
    if crate::thread::owned() { view_of(tb::read::<tb::Locale>()) } else { foreign_view() }
}

/// [`unstored_view`] out of line, for [`view`].
#[cold]
#[inline(never)]
// TIER(locale::view): cold out-of-line lookup when the thread block view pointer is unset.
fn unstored_view_cold() -> &'static LocaleView {
    unstored_view()
}

/// [`with_view`] when the `view` word reads 0 ([`unstored_view`]).
#[cold]
#[inline(never)]
fn unstored_with_view<R, F: FnOnce(&'static LocaleView) -> R>(f: F) -> R {
    f(unstored_view())
}

/// [`view`] in a process the runtime did not start (D-X.58): the thread block's words are not
/// libniji's, so the choice comes from the thread's registry words (no `view` word is kept there).
#[cold]
#[inline(never)]
fn foreign_view() -> &'static LocaleView {
    view_of(crate::thread::with_foreign_words(|b| b.locale.load(Acquire)))
}

/// The calling thread's ctype word `slot` (0 class, 1 `tolower`, 2 `toupper`; `F` its field):
/// one `%fs` load in a process the runtime started, the registry words elsewhere (D-X.58).
#[inline(always)]
fn ctype_word<F: tb::Field>(slot: usize) -> usize {
    // 0 elsewhere: the caller's unstored path (one cold call site, so the hot path keeps no
    // frame) reads the registry word through [`foreign_word_or_zero`].
    // The word ANDed with the ownership mask: the gate rides on the caller's zero test.
    let _ = slot;
    tb::read::<F>() & crate::thread::owned_mask()
}

/// The registry ctype word `slot` in a process the runtime did not start (D-X.58), 0 in one it
/// started (the cold paths of [`byte_class`] and [`case_map`] ask it first: a word a program
/// stored through `__ctype_*_loc` there is honoured as in a block of the runtime's).
#[inline]
fn foreign_word_or_zero(slot: usize) -> usize {
    if crate::thread::owned() { 0 } else { foreign_ctype_word(slot) }
}

/// The word of [`foreign_ctype_slot`].
#[cold]
#[inline(never)]
fn foreign_ctype_word(slot: usize) -> usize {
    crate::thread::with_foreign_words(|b| {
        match slot {
            0 => &b.ctype_b,
            1 => &b.ctype_tolower,
            _ => &b.ctype_toupper,
        }
        .load(Acquire)
    })
}

/// [`ctype_slot`] in a process the runtime did not start: the address of the word in the
/// thread's registry words, filled on first use.
#[cold]
#[inline(never)]
fn foreign_ctype_slot(slot: usize) -> usize {
    crate::thread::with_foreign_words(|b| {
        if b.ctype_b.load(Acquire) == 0 {
            crate::thread::serialized(|| refresh_words(b));
        }
        let w = match slot {
            0 => &b.ctype_b,
            1 => &b.ctype_tolower,
            _ => &b.ctype_toupper,
        };
        core::ptr::from_ref(w).expose_provenance()
    })
}

/// The calling thread's current locale: its `uselocale` choice, else the global locale.
#[inline]
pub fn current() -> &'static Locale {
    view().locale()
}

/// The interned handle of the calling thread's current locale (D-7.8): a value [`by_handle`]
/// turns back into the locale for the rest of the process (a compiled `regex_t` keeps it).
pub fn current_handle() -> usize {
    view().handle()
}

/// The locale an interned handle names (`"C"` for a value that names none).
pub fn by_handle(handle: usize) -> &'static Locale {
    Glue::with(|g| gl::get(g, handle))
}

/// The ABI table pointers of `l`'s `LC_CTYPE` (each at character 0): class masks, `tolower`,
/// `toupper`.
fn tables(l: &Locale) -> [usize; 3] {
    match l.ctype() {
        Ctype::C | Ctype::CUtf8 => [
            C_CLASS.as_ptr().wrapping_add(ZERO).expose_provenance(),
            C_TOLOWER.as_ptr().wrapping_add(ZERO).expose_provenance(),
            C_TOUPPER.as_ptr().wrapping_add(ZERO).expose_provenance(),
        ],
        Ctype::File(f) => [
            f.class_table().as_ptr().wrapping_add(2 * ZERO).expose_provenance(),
            f.tolower_table().as_ptr().wrapping_add(4 * ZERO).expose_provenance(),
            f.toupper_table().as_ptr().wrapping_add(4 * ZERO).expose_provenance(),
        ],
    }
}

// ------------------------------------------------------------------------------ ctype words
//
// D-5.5: a thread block's `ctype_b`, `ctype_tolower` and `ctype_toupper` hold the tables of the
// thread's current locale at all times (the ABI's per-thread cache that `__ctype_b_loc` and its
// siblings expose, and that the byte classification functions read). Writers: `uselocale` (the
// calling thread's), `setlocale` (every thread using the global locale, D-7.8), thread creation
// (the new thread's, when it is listed). Every store of the global locale's tables, and every
// switch between the global locale and an object, runs with the thread-list lock held
// (`thread::serialized`, `thread::each_block`), reading the global handle inside it: `setlocale`
// changes the global locale before it takes the lock, so the last update a thread receives is
// the newest global locale's. A switch between two objects needs no lock: the update skips the
// thread before and after. The tables are statics or read-only file mappings, never written
// and never unmapped (D-7.7), so readers take no lock and need no ordering for their contents.
// A thread the runtime does not list (a test process's or another `ld.so`'s threads, D-22.10)
// fills its words on first use and follows only its own `uselocale` and `setlocale` calls (as
// every thread does in glibc).

/// Store the ctype words of `b` for its current choice (its object, else the global locale).
/// Callers serialise against [`publish_global`] (see above).
pub(crate) fn refresh_words(b: &niji_rt::tls::ThreadBlock) {
    store_words(b, view_of(b.locale.load(Acquire)));
}

/// `b`'s three ctype words for `v` (class, `tolower`, `toupper`: the [`tables`] order) and, in
/// a process the runtime started, its `view` word (D-7.13). Elsewhere (a test process's or
/// another `ld.so`'s threads, D-22.10) a thread may not be listed, so `setlocale` in another
/// thread could not reach its view: the word stays 0 and [`view`] resolves on every call, as
/// before. In a process the runtime started every thread that runs library code is listed.
fn store_words(b: &niji_rt::tls::ThreadBlock, v: &'static LocaleView) {
    let [class, lower, upper] = tables(v.locale());
    b.ctype_b.store(class, Release);
    b.ctype_tolower.store(lower, Release);
    b.ctype_toupper.store(upper, Release);
    // `store_view` makes the ownership test (one test on this start-up path, not two).
    store_view(b, v);
}

/// `b`'s `view` word and, with it, its `wclass` word (D-5.11: the class tests read the table
/// without the view). Every writer of `view` stores both, `wclass` first; each word is replaced
/// whole, so a reader takes the old or the new value of each, both valid tables or views (a
/// word that still reads 0 sends the reader to the view path). In a process the runtime did not
/// start ([`owned`](crate::thread::owned) false) nothing is written: those words are another
/// library's (D-5.11).
fn store_view(b: &niji_rt::tls::ThreadBlock, v: &'static LocaleView) {
    if !crate::thread::owned() {
        return;
    }
    b.wclass.store(core::ptr::from_ref(v.class_table()).expose_provenance(), Release);
    b.view.store(core::ptr::from_ref(v).expose_provenance(), Release);
}

/// After `newlocale` changed the object `loc` in place: the `view` word of every thread that
/// uses it, so [`current`] follows the object as it did when it read the object (D-7.13). The
/// ctype words are left as they were (D-5.5: only `uselocale` and `setlocale` store them).
fn refresh_views_of(loc: usize) {
    if !crate::thread::owned() {
        return;
    }
    crate::thread::each_block(|b| {
        if b.locale.load(Acquire) == loc {
            store_view(b, view_of(loc));
        }
    });
}

/// After the global locale changed: the words of every thread that uses it.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn publish_global() {
    crate::thread::each_block(|b| {
        if b.locale.load(Acquire) == 0 {
            store_words(b, view_of(GLOBAL));
        }
    });
    if let Some(at) = compat_ctype_objects() {
        // UNSAFE(extern) SAFETY: each non-zero target address is the loader's writable COPY relocation of the legacy ctype object.
        unsafe { crate::ffi::compat_ctype_store(&at, &compat_ctype_words(view_of(GLOBAL).locale())) };
    }
}

niji_kernel::phase! { startup(thread), zeroed;
    /// `ld.so`'s note of the program's COPY relocations of the six legacy ctype objects
    /// (`StartInfo::ctype_copies`, set at start): the address of six words in the loader, each that
    /// object's COPY or 0; 0 when the program copies none of them. One word, not the six: it is
    /// start-up data (`niji_kernel::phase!`), and the words are read only by a `setlocale` that needs
    /// them ([`crate::conv::loader_ctype_copies`]).
    pub static LOADER_CTYPE_COPIES: AtomicUsize = AtomicUsize::new(0);
}

/// Where the six legacy ctype objects (`CTYPE_STORE_ORDER` of `xtask/src/compat_objects.rs`) are
/// for [`crate::ffi::compat_ctype_store`]: an old binary's COPY of an object (every reference then
/// binds to it), as `ld.so` noted it while relocating the program, else 0, libc.so.6's own object.
/// No lookup and nothing at start-up beyond keeping the note's address: libc.so.6 holds no symbol
/// relocation for the objects, which the loader would resolve in every program's start-up.
/// `None` in a program `ld.so` did not start (libc.a has no such objects).
#[cold]
#[inline(never)]
fn compat_ctype_objects() -> Option<[usize; 6]> {
    if crate::posix::s27_dynlink::LOADER_DLSYM.load(Acquire) == 0 {
        return None;
    }
    Some(crate::conv::loader_ctype_copies(LOADER_CTYPE_COPIES.load(Acquire)))
}

/// The six words of the legacy ctype objects for the global locale `l` (
/// spec/behaviour/ctype-objects.md): the 16-bit tables [`tables`] gives (`*__ctype_*_loc()`'s),
/// then the 32-bit class, `tolower` and `toupper` tables of code points U+0000…U+00FF, which for
/// a locale file are its own items and otherwise the `"C"` tables (D-5.13: the built-in
/// `"C.UTF-8"` has no 32-bit items). The order is `xtask/src/compat_objects.rs`' `CTYPE_STORE_ORDER`.
fn compat_ctype_words(l: &Locale) -> [usize; 6] {
    let [class, lower, upper] = tables(l);
    let [class32, lower32, upper32] = match l.ctype() {
        Ctype::C | Ctype::CUtf8 => [ctype_tables::C_CLASS32.as_ptr().wrapping_add(ZERO).expose_provenance(), lower, upper],
        Ctype::File(f) => [f.class32_table(), f.tolower32_table(), f.toupper32_table()].map(|t| t.as_ptr().expose_provenance()),
    };
    [class, lower, upper, class32, lower32, upper32]
}

/// The address of the calling thread's pointer `slot` (0 `__ctype_b`, 1 `__ctype_tolower`,
/// 2 `__ctype_toupper`), always current (D-5.5); filled here on first use in a thread the
/// runtime does not list.
#[inline]
pub fn ctype_slot(slot: usize) -> usize {
    // The filled case is one `%fs` load and a test, then the thread pointer plus the word's
    // offset (`__ctype_b_loc` = two loads and an add, no call). The unfilled case returns
    // `ctype_fill`'s result as a tail call, so the filled path keeps no frame (avoids the
    // push/pop of the stack-alignment slot a mid-function call would cost).
    // D-X.58: one cold call site for both slow cases (another library's block, words not yet
    // stored); the word ANDed with the ownership mask is 0 in the first, so the gate rides on
    // the zero test (no `cmpb`, no frame).
    if tb::read::<tb::CtypeB>() & crate::thread::owned_mask() != 0 {
        return ctype_off(slot);
    }
    ctype_slot_slow(slot)
}

/// [`ctype_slot`]'s slow cases: the registry words in a process the runtime did not start,
/// else the words filled on first use.
#[cold]
#[inline(never)]
// TIER(locale::ctype_slot): cold first-use fill or foreign-process lookup for ctype table pointers.
fn ctype_slot_slow(slot: usize) -> usize {
    if crate::thread::owned() { ctype_fill(slot) } else { foreign_ctype_slot(slot) }
}

/// The address of the calling thread's pointer `slot`, the words known to be stored.
#[inline(always)]
fn ctype_off(slot: usize) -> usize {
    let off = match slot {
        0 => core::mem::offset_of!(niji_rt::tls::ThreadBlock, ctype_b),
        1 => core::mem::offset_of!(niji_rt::tls::ThreadBlock, ctype_tolower),
        _ => core::mem::offset_of!(niji_rt::tls::ThreadBlock, ctype_toupper),
    };
    tb::tp().wrapping_add(off)
}

/// [`ctype_slot`]'s first call in a thread whose words are not stored yet.
#[cold]
#[inline(never)]
fn ctype_fill(slot: usize) -> usize {
    tb::with_current(|b| crate::thread::serialized(|| refresh_words(b)));
    ctype_off(slot)
}

/// Run `f` on the table at `word` (the entry for character 0, `ZERO` entries of `UNIT` bytes
/// before it), as the bytes of its 384 entries.
#[inline]
fn with_table_bytes<const UNIT: usize, R>(word: usize, f: impl FnOnce(&[u8]) -> R) -> R {
    // The word holds an address `tables` gave (a static, or a mapped locale file whose byte
    // tables `CtypeFile::parse` checked to be complete), or one a program stored through
    // `__ctype_*_loc`, which the header macros index alike.
    conv::with_mapped_bytes(word.wrapping_sub(UNIT.wrapping_mul(ZERO)), UNIT.wrapping_mul(ctype_tables::LEN), f)
}

/// The byte offset of a C `int` byte argument's entry in a 384-entry table of `UNIT`-byte
/// entries (-128...255), or `None`.
#[inline]
fn entry_offset<const UNIT: usize>(c: i32) -> Option<usize> {
    usize::try_from(c.wrapping_add(128)).ok().filter(|&i| i < ctype_tables::LEN).map(|i| i.wrapping_mul(UNIT))
}

/// [`byte_class`] for a thread whose ctype words are not stored: the locale's answer.
#[cold]
#[inline(never)]
fn class_unstored(c: i32) -> Class {
    match foreign_word_or_zero(0) {
        0 => ctype_tables::class(c, current()),
        w => class_in(w, c),
    }
}

/// [`case_map`] for a thread whose ctype words are not stored: the locale's answer.
#[cold]
#[inline(never)]
fn case_unstored(c: i32, upper: bool) -> i32 {
    let w = foreign_word_or_zero(if upper { 2 } else { 1 });
    if w != 0 {
        return case_in(c, w);
    }
    let l = current();
    if upper { ctype_tables::toupper(c, l) } else { ctype_tables::tolower(c, l) }
}

/// The calling thread's byte classes of `c` (`isalpha`, ...): its `__ctype_b` word's table
/// (D-5.5); none outside -128...255.
#[inline]
pub fn byte_class(c: i32) -> Class {
    let w = ctype_word::<tb::CtypeB>(0);
    if w == 0 {
        return class_unstored(c);
    }
    class_in(w, c)
}

/// The classes of `c` in the table at the class word `w` (non-zero).
#[inline(always)]
fn class_in(w: usize, c: i32) -> Class {
    // The entry's address is the word plus twice the (signed) character: one range test, no
    // rebasing of the word to the table's first entry.
    if entry_offset::<2>(c).is_none() {
        return Class(0);
    }
    let at = w.wrapping_add_signed(isize::try_from(c).unwrap_or(0).wrapping_mul(2));
    conv::with_mapped_bytes(at, 2, |b| b.first_chunk::<2>().map_or(Class(0), |b| Class(u16::from_ne_bytes(*b))))
}

/// `toupper` (`upper`) or `tolower` of `c` through the calling thread's word `w` (D-5.5);
/// values outside -128...255 map to themselves.
#[inline]
fn case_map(c: i32, w: usize, upper: bool) -> i32 {
    if w == 0 {
        return case_unstored(c, upper);
    }
    case_in(c, w)
}

/// `c` through the case table at the word `w` (non-zero); values outside -128...255 map to
/// themselves.
#[inline(always)]
fn case_in(c: i32, w: usize) -> i32 {
    let Some(o) = entry_offset::<4>(c) else { return c };
    with_table_bytes::<4, _>(w, |t| t.get(o..o.wrapping_add(4)).and_then(|b| <[u8; 4]>::try_from(b).ok()).map_or(c, i32::from_ne_bytes))
}

/// The table word (`slot` 13 class, 14 `tolower`, 15 `toupper`) of the object `loc`, or 0 for
/// `LC_GLOBAL_LOCALE`, a null or an invalid `locale_t` (the caller then asks the locale).
#[inline]
fn object_table(loc: usize, slot: usize) -> usize {
    tb::with_locale_object(loc, |w| w.get(slot).map_or(0, |a| a.load(Acquire))).unwrap_or(0)
}

/// The byte classes of `c` in `loc` (`isalpha_l`, ...): the object's `__ctype_b` word's table,
/// as the thread's own word does for [`byte_class`].
#[inline]
pub fn byte_class_l(c: i32, loc: usize) -> Class {
    let w = object_table(loc, 13);
    if w == 0 {
        return class_of_loc(c, loc);
    }
    let Some(o) = entry_offset::<2>(c) else { return Class(0) };
    with_table_bytes::<2, _>(w, |t| t.get(o..o.wrapping_add(2)).and_then(|b| <[u8; 2]>::try_from(b).ok()).map_or(Class(0), |b| Class(u16::from_ne_bytes(b))))
}

/// [`byte_class_l`] for `LC_GLOBAL_LOCALE`, a null or an invalid `locale_t`.
#[cold]
#[inline(never)]
fn class_of_loc(c: i32, loc: usize) -> Class {
    ctype_tables::class(c, of(loc))
}

/// [`case_map_l`] for `LC_GLOBAL_LOCALE`, a null or an invalid `locale_t`.
#[cold]
#[inline(never)]
fn case_of_loc(c: i32, loc: usize, upper: bool) -> i32 {
    let l = of(loc);
    if upper { ctype_tables::toupper(c, l) } else { ctype_tables::tolower(c, l) }
}

/// `toupper_l` (`upper`) or `tolower_l` of `c` through the object's table.
#[inline]
pub fn case_map_l(c: i32, loc: usize, upper: bool) -> i32 {
    let w = object_table(loc, if upper { 15 } else { 14 });
    if w == 0 {
        return case_of_loc(c, loc, upper);
    }
    case_map(c, w, upper)
}

/// `toupper(c)` in the calling thread's locale (D-5.5).
#[inline]
pub fn toupper(c: i32) -> i32 {
    case_map(c, ctype_word::<tb::CtypeToupper>(2), true)
}

/// `tolower(c)` in the calling thread's locale (D-5.5).
#[inline]
pub fn tolower(c: i32) -> i32 {
    case_map(c, ctype_word::<tb::CtypeTolower>(1), false)
}

/// Fill a `locale_t` object for the interned locale `handle`.
fn fill(words: &[AtomicUsize], handle: usize) {
    let v = Glue::with(|g| gl::view(g, handle));
    let l = *v.locale();
    let at = core::ptr::from_ref(v).expose_provenance();
    for w in words.iter().take(13) {
        w.store(at, Release);
    }
    for (w, v) in words.iter().skip(13).zip(tables(&l)) {
        w.store(v, Release);
    }
    // __names: LC_ALL (slot 6) has no category; it repeats LC_CTYPE's.
    for (i, w) in words.iter().skip(16).take(13).enumerate() {
        let name = i32::try_from(i).ok().and_then(Cat::from_number).map_or(l.name(Cat::Ctype), |c| l.name(c));
        w.store(name.as_ptr().expose_provenance(), Release);
    }
}

/// A new `locale_t` for `handle`, or 0 with `ENOMEM`.
fn new_object(al: Alloc<'_>, handle: usize) -> usize {
    let Some(addr) = heap::alloc_words(al, tb::LOCALE_WORDS) else { return 0 };
    tb::with_words64(addr, tb::LOCALE_WORDS, |w| fill(w, handle));
    addr
}

/// `1 << LC_ALL` (bit 6): accepted alone as every category; with any other bit it is `EINVAL`.
const LC_ALL_BIT: i32 = 1 << 6;

/// The categories of an `LC_*_MASK` combination, or `EINVAL` for unknown bits. `1 << LC_ALL`
/// alone means every category (libstdc++ asks for it at start-up), as the reference answers it.
fn categories(mask: i32) -> Result<([Cat; 12], usize), niji::error::Errno> {
    let all = Cat::ALL.iter().fold(0i32, |m, c| m | (1 << c.number()));
    let mask = if mask == LC_ALL_BIT { all } else { mask };
    if mask & !all != 0 {
        return Err(niji::error::Errno::EINVAL);
    }
    let mut out = [Cat::Ctype; 12];
    let mut n = 0usize;
    for c in Cat::ALL {
        if mask & (1 << c.number()) != 0 {
            if let Some(o) = out.get_mut(n) {
                *o = c;
            }
            n = n.saturating_add(1);
        }
    }
    Ok((out, n))
}

/// `newlocale(mask, name, base)`: the new object (or `base`, reused), or 0 and the error.
pub fn newlocale(al: Alloc<'_>, mask: i32, name: Option<&[u8]>, base: usize) -> Result<usize, niji::error::Errno> {
    let (cats, n) = categories(mask)?;
    let name = name.ok_or(niji::error::Errno::EINVAL)?;
    let base_locale = if base == 0 { Locale::C } else { *of(base) };
    let cats = cats.get(..n).unwrap_or(&[]);
    let handle = if name.is_empty() {
        // `""`: each category from the environment, as `setlocale(cat, "")` takes it.
        conv::with_scope(|scope| {
            let getenv = |k: &[u8]| process::getenv(k).map(|a| strz::env_value(scope, a));
            Glue::with(|g| gl::newlocale_env(&CSys, g, cats, &getenv, base_locale))
        })?
    } else {
        Glue::with(|g| gl::newlocale(&CSys, g, cats, name, base_locale))?
    };
    // `base` is consumed: reuse its block (D-7.3).
    if base != 0 && base != GLOBAL
        && tb::with_locale_object(base, |w| fill(w, handle)).is_some()
    {
        refresh_views_of(base);
        return Ok(base);
    }
    match new_object(al, handle) {
        0 => Err(niji::error::Errno::ENOMEM),
        a => Ok(a),
    }
}

/// `duplocale(loc)`: a new object for the same locale.
pub fn duplocale(al: Alloc<'_>, loc: usize) -> Result<usize, niji::error::Errno> {
    match new_object(al, handle_of(loc)) {
        0 => Err(niji::error::Errno::ENOMEM),
        a => Ok(a),
    }
}

/// Release a handle created by `newlocale` or `duplocale`.
pub fn freelocale(loc: usize) {
    if loc != 0 && loc != GLOBAL {
        heap::free_words(loc);
    }
}

/// `uselocale(loc)`: the previous choice (`LC_GLOBAL_LOCALE` for the global locale); `loc` 0
/// only queries.
pub fn uselocale(loc: usize) -> usize {
    if loc == 0 {
        // The query (`ls` asks once per file) is one `%fs` load of the thread's own word.
        let prev = if crate::thread::owned() { tb::read::<tb::Locale>() } else { crate::thread::with_foreign_words(|b| b.locale.load(Relaxed)) };
        return if prev == 0 { GLOBAL } else { prev };
    }
    // D-X.58: the thread's own words (its block only in a process the runtime started).
    crate::thread::with_words(|b| {
        let prev = b.locale.load(Relaxed);
        let new = if loc == GLOBAL { 0 } else { loc };
        if loc != 0 {
            let switch = || {
                b.locale.store(new, Release);
                refresh_words(b);
            };
            if prev != 0 && new != 0 {
                // Object to object: `publish_global` skips this thread before and after (D-5.5).
                switch();
            } else if prev != new || b.ctype_b.load(Relaxed) == 0 {
                crate::thread::serialized(switch);
            }
        }
        if prev == 0 { GLOBAL } else { prev }
    })
}

/// The variables `setlocale(cat, "")` reads (`global_locale::global_setlocale_request`: `LC_ALL`, the
/// category's own, `LANG`), in [`crate::startup_names`]. Their order is
/// `gl::ENV_LC_ALL`'s numbering: `LC_ALL`, the categories in `Cat::ALL` order, `LANG`.
const ENV_KEYS: [&[u8]; 14] = {
    use crate::startup_names as n;
    [
        n::LC_ALL, n::LC_CTYPE, n::LC_NUMERIC, n::LC_TIME, n::LC_COLLATE, n::LC_MONETARY, n::LC_MESSAGES, n::LC_PAPER, n::LC_NAME,
        n::LC_ADDRESS, n::LC_TELEPHONE, n::LC_MEASUREMENT, n::LC_IDENTIFICATION, n::LANG,
    ]
};

/// `setlocale(category, name)`: the name (`'static`, NUL-terminated), or `None`.
pub fn locale_set_name(category: i32, name: Option<&[u8]>) -> Option<&'static [u8]> {
    let cat = if category == 6 { None } else { Some(Cat::from_number(category)?) };
    // A query changes nothing, so it skips the environment table and the change check.
    let Some(name) = name else {
        return Glue::with(|g| gl::global_setlocale_request(&CSys, g, cat, gl::Request::Query));
    };
    // `""` is out of line: its lookups would otherwise set up a frame and
    // locals on every named call too (+7 per call on the "C" and "POSIX" rows when inline).
    if name.is_empty() {
        return setlocale_env(cat);
    }
    let before = gl::global_handle();
    let r = Glue::with(|g| gl::global_setlocale_request(&CSys, g, cat, gl::Request::Name(name)));
    // A changed category may select other message catalogs (§7.7, `_nl_msg_cat_cntr`).
    if gl::global_handle() != before {
        publish_global();
        crate::catalog::locale_changed();
    }
    r
}

/// Variable `k` (`gl::ENV_LC_ALL`'s numbering, which is [`ENV_KEYS`]' order) for
/// [`setlocale_env`]: its value from `found` when `k < known`, else from `getenv`. Out of line
/// so each selection lookup does not duplicate the scanner call and value `strlen` in start-up
/// text (which would add a fault-around window).
#[inline(never)]
fn env_lookup<'a>(scope: &'a conv::Scope<'_>, found: &[Option<usize>; ENV_KEYS.len()], known: usize, k: usize) -> Option<&'a [u8]> {
    let at = if k < known { found.get(k).copied().flatten() } else { process::getenv(ENV_KEYS.get(k)?) };
    at.map(|a| strz::env_value(scope, a))
}

/// `setlocale(cat, "")`: each category's name from the environment, read on every call.
#[inline(never)]
fn setlocale_env(cat: Option<Cat>) -> Option<&'static [u8]> {
    let mut found: [Option<usize>; ENV_KEYS.len()] = [None; ENV_KEYS.len()];
    let mut known = 0;
    let (before, r) = conv::with_scope(|scope| {
        if cat.is_none() {
            if let Some(v) = found.first_mut() {
                *v = process::getenv(crate::startup_names::LC_ALL);
            }
            known = 1;
            if env_lookup(scope, &found, known, gl::ENV_LC_ALL).is_none_or(<[u8]>::is_empty) {
                process::getenv_many(ENV_KEYS.get(1..).unwrap_or_default(), found.get_mut(1..).unwrap_or_default());
                known = ENV_KEYS.len();
            }
        }
        let getenv = |k: usize| env_lookup(scope, &found, known, k);
        let req = gl::Request::Environment(&getenv);
        let before = gl::global_handle();
        // Answered without the lock when every category keeps its name, else the locked path.
        let r = Glue::with(|g| match gl::setlocale_env_kept(g, cat, &getenv) {
            Some(s) => Some(s),
            None => gl::setlocale_locked(&CSys, g, cat, &req),
        });
        (before, r)
    });
    // A changed category may select other message catalogs (§7.7, `_nl_msg_cat_cntr`).
    if gl::global_handle() != before {
        publish_global();
        crate::catalog::locale_changed();
    }
    r
}

/// `niji_locale_invalidate` (D-X.13): the mapped locale files and parsed charmaps are checked
/// against their files before their next use (changed ones are read again), and the global
/// locale is loaded again by its names. `ENOENT` when a name no longer resolves (the global
/// locale is then unchanged).
pub fn invalidate() -> Result<(), niji::error::Errno> {
    let before = gl::global_handle();
    let r = Glue::with(|g| gl::invalidate_and_reload(&CSys, g));
    if gl::global_handle() != before {
        publish_global();
        crate::catalog::locale_changed();
    }
    r
}

/// `nl_langinfo(item)` in the calling thread's current locale: frameless on the stored view
/// path ([`with_view`]).
#[inline(always)]
pub fn langinfo_current(item: i32) -> usize {
    with_view(move |v| langinfo(item, v))
}

/// `nl_langinfo_l(item, loc)`: reads the locale object's view word inline and looks up `item`
/// in its answer table without building a stack frame; special handles (`LC_GLOBAL_LOCALE`,
/// null, invalid) tail-call [`langinfo_l_special`].
#[inline(always)]
pub fn langinfo_l(item: i32, loc: usize) -> usize {
    if let Some(a) = tb::with_locale_object(loc, |w| w.first().map_or(0, |a| a.load(Acquire)))
        && a != 0
    {
        return langinfo(item, tb::view_at(a));
    }
    langinfo_l_special(item, loc)
}

/// [`langinfo_l`] for `LC_GLOBAL_LOCALE`, a null or an invalid `locale_t`.
#[cold]
#[inline(never)]
fn langinfo_l_special(item: i32, loc: usize) -> usize {
    langinfo(item, view_of_special(loc))
}

/// `nl_langinfo(item)` in `l`: the item's address, or for a word item its value (D-7.10). The
/// category's item table answers; a category without one, the name item and an unknown
/// category take [`langinfo_slow`].
#[inline]
pub fn langinfo(item: i32, v: &LocaleView) -> usize {
    // The `nl_item`'s bits as unsigned: category number above 16 bits, item index below. A
    // negative item, a number past the table, `LC_ALL` and the name item (index 0xffff: no table
    // has that many entries) find no entry and take the slow path.
    let key = Key::nl_item(item);
    // The view's answer table (the same words the match below works out),
    // one bounds check and one load. Until a view has decoded `ANSWERS_AFTER` entries below, its
    // table is `NO_ANSWERS` (every lookup misses): building a view costs nothing for it.
    if let Some(a) = tb::answers_at(v.answers()).get(key) {
        return a;
    }
    langinfo_decode(key, v)
}

/// [`langinfo`] without a table answer: decode the entry (and count the call towards the view's
/// table), else [`langinfo_slow`]. Out of line so that the table path stays a leaf: inline, the
/// `note_decoded` call would make every `nl_langinfo` save and restore three registers (+5
/// instructions per call).
#[inline(never)]
fn langinfo_decode(key: Key, v: &LocaleView) -> usize {
    if let Some(entry) = v.entry(key) {
        v.note_decoded();
        return match entry {
            Item::Word(v) => usize::try_from(v).unwrap_or(0),
            Item::Bytes([]) => EMPTY.as_ptr().expose_provenance(),
            Item::Bytes(b) => b.as_ptr().expose_provenance(),
        };
    }
    langinfo_slow(key, v.locale())
}

/// [`langinfo`] for what the item table does not answer: the name item, items past the table,
/// a category read from its file, an unknown category.
#[cold]
#[inline(never)]
// TIER(locale::langinfo): cold fallback for locale-name items and categories outside the fast table.
fn langinfo_slow(key: Key, l: &Locale) -> usize {
    let empty = EMPTY.as_ptr().expose_provenance();
    // `_NL_LOCALE_NAME(category)`: index 0xffff names the category's locale (glibc 2.26).
    if let Some(cat) = key.locale_name() {
        return Glue::with(|g| gl::name_z(&CSys, g, l.name(cat))).map_or(empty, |s| s.as_ptr().expose_provenance());
    }
    // An unknown category reads as empty bytes.
    match l.langinfo(key) {
        Item::Word(v) => usize::try_from(v).unwrap_or(0),
        Item::Bytes([]) => empty,
        Item::Bytes(b) => b.as_ptr().expose_provenance(),
    }
}

/// A string item's address for `struct lconv`; a grouping that begins with 0x7f or 0xff (no
/// grouping) is `""`.
fn lconv_string(l: &Locale, k: Key, grouping: bool) -> usize {
    let s = l.langinfo_string(k);
    if s.is_empty() || (grouping && matches!(s.first(), Some(0x7f | 0xff))) {
        return EMPTY.as_ptr().expose_provenance();
    }
    s.as_ptr().expose_provenance()
}

/// A byte item for `struct lconv`: 0xff (none) is `CHAR_MAX`.
fn lconv_char(l: &Locale, k: Key) -> u8 {
    match l.langinfo(k) {
        Item::Bytes(b) => match b.first() {
            None | Some(0xff) => 127,
            Some(&v) => v,
        },
        Item::Word(_) => 127,
    }
}

/// `localeconv()`: the calling thread's `struct lconv`, filled from its current locale.
pub fn localeconv() -> usize {
    crate::thread::with_words(|b| {
        let w = &b.lconv;
        // The words are worked out once per locale view (D-7.13) and copied into this thread's
        // `struct lconv`, so that a pointer returned earlier keeps its address (D-7.8).
        for (slot, v) in w.iter().zip(view().lconv(lconv_words)) {
            slot.store(v, Relaxed);
        }
        core::ptr::from_ref(w).expose_provenance()
    })
}

/// The twelve words of `struct lconv` for `l`: ten strings, then the 14 chars (`LC_MONETARY`
/// items 7..=14 and 16..=21, packed little-endian).
fn lconv_words(l: &Locale) -> [usize; 12] {
    let strings = [
        (key::RADIXCHAR, false), (key::THOUSEP, false), (key::GROUPING, true),
        (key::INT_CURR_SYMBOL, false), (key::CURRENCY_SYMBOL, false), (key::MON_DECIMAL_POINT, false),
        (key::MON_THOUSANDS_SEP, false), (key::MON_GROUPING, true), (key::POSITIVE_SIGN, false), (key::NEGATIVE_SIGN, false),
    ];
    let mut out = [0usize; 12];
    for (slot, (k, grouping)) in out.iter_mut().zip(strings) {
        *slot = lconv_string(l, k, grouping);
    }
    let mut chars = [0u8; 16];
    for (c, k) in chars.iter_mut().zip(key::LCONV_CHARS) {
        *c = lconv_char(l, k);
    }
    for (slot, bytes) in out.iter_mut().skip(10).zip(chars.as_chunks::<8>().0.iter()) {
        let word: [u8; 8] = *bytes;
        *slot = usize::from_le_bytes(word);
    }
    out
}

/// `setlocale` for C: the name's address, or 0.
pub fn setlocale_c(category: i32, name: niji::error::KResult<Option<&[u8]>>) -> usize {
    match name {
        Ok(n) => locale_set_name(category, n).map_or_else(|| setlocale_failed(category), |s| s.as_ptr().expose_provenance()),
        Err(_) => 0,
    }
}

/// A `setlocale` that returns NULL sets `errno` (`spec/behaviour/setlocale-errno.md`): `EINVAL`
/// for a category number that names no category, otherwise `ENOENT`, the locale data of a name
/// not being available, as `newlocale` reports it (D-7.18). A successful call leaves `errno`
/// alone. Out of line: only failures pay for it.
#[cold]
#[inline(never)]
fn setlocale_failed(category: i32) -> usize {
    let known = category == 6 || Cat::from_number(category).is_some();
    // A known category: the locale's data is not available (`ENOENT`) or memory ran out while
    // loading it (`ENOMEM`; `global_locale` keeps the cause).
    crate::errno::set(if known { gl::last_failure() } else { niji::error::Errno::EINVAL });
    0
}

/// `newlocale` for C (`name` NULL: `EINVAL`).
pub fn newlocale_c(al: Alloc<'_>, mask: i32, name: niji::error::KResult<&[u8]>, base: usize) -> niji::error::KResult<usize> {
    newlocale(al, mask, name.ok(), base)
}

/// The name of category `category` (a C `LC_*` number) of the calling thread's current locale,
/// copied into `out` if it fits whole: its length (the native interface, D-X.10). `LC_ALL` (6)
/// is the composite name `setlocale(LC_ALL, NULL)` would give; an unknown category is `EINVAL`.
pub fn current_name(category: i32, out: &mut [u8]) -> niji::error::KResult<usize> {
    let l = current();
    if category == 6 {
        // Twelve names below `MAX_NAME` bytes, with their category labels, fit in 4 KiB.
        let mut buf = [0u8; 4096];
        let n = niji::locale::name::composite(l.names(), &mut buf).ok_or(niji::error::Errno::ERANGE)?;
        return Ok(conv::copy_out(buf.get(..n).unwrap_or(&[]), out));
    }
    let cat = Cat::from_number(category).ok_or(niji::error::Errno::EINVAL)?;
    Ok(conv::copy_out(l.name(cat), out))
}

/// The radix character of `l`'s `LC_NUMERIC` as bytes, for the narrow `strtod` family (D-8.3).
pub fn radix(l: &Locale) -> &'static [u8] {
    l.decimal_point()
}

/// The wide radix character of `l` (`_NL_NUMERIC_DECIMAL_POINT_WC`), for the `wcstod` family.
pub fn wradix(l: &Locale) -> [i32; 1] {
    [l.wradix()]
}

/// The byte fold of `l` for the case-insensitive functions (`strcasecmp`, `strcasestr`; D-4.4:
/// the locale's byte `tolower` table).
pub fn lower(l: &'static Locale) -> impl Fn(u8) -> u8 + Copy {
    move |b| niji::ctype::to_lower(b, l)
}

/// The wide fold of `l` (`wcscasecmp`): `towlower` on a `wchar_t` unit.
pub fn wlower(l: &'static Locale) -> impl Fn(i32) -> i32 + Copy {
    move |c| u32::try_from(c).map_or(c, |u| i32::try_from(niji::ctype::wtrans(u, niji::ctype::Trans::Lower, l)).unwrap_or(c))
}

/// `rpmatch(response)` (§7.6; D-7.9): 1 when `response` (a C string's address) matches the
/// current locale's `YESEXPR`, 0 when it matches `NOEXPR`, otherwise -1 (also for an expression
/// that does not compile, and for NULL: no response). The expressions are
/// POSIX extended regular expressions, matched with the library's `regcomp`/`regexec`.
pub fn rpmatch(response: usize) -> i32 {
    if response == 0 {
        return -1;
    }
    let l = current();
    for (k, answer) in [(key::YESEXPR, 1), (key::NOEXPR, 0)] {
        let Item::Bytes(expr) = l.langinfo(k) else { continue };
        let expr = expr.split(|&b| b == 0).next().unwrap_or(&[]);
        let mut re = niji_abi::layout::regex_t { buffer: 0, allocated: 0, used: 0, syntax: 0, fastmap: 0, translate: 0, re_nsub: 0, can_be_null: [0] };
        let flags = niji::pattern::regex::cflags::EXTENDED | niji::pattern::regex::cflags::NOSUB;
        if crate::regex::regcomp(Some(&mut re), Ok(expr), flags) != 0 {
            continue;
        }
        let matched = crate::regex::regexec(Some(&re), response, 0, 0, 0) == 0;
        crate::regex::regfree(Some(&mut re));
        if matched {
            return answer;
        }
    }
    -1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// D-5.11 safety (no spec clause: a libniji design rule, records/decisions/D-5/D-5.11.toml):
    /// in a process the runtime did not start (this test process, its threads made by the
    /// system's `ld.so`), the words at 0x138-0x187 (`view`, the cache
    /// line, `wclass`) are never used as pointers or values and never written. The test fills
    /// them with non-canonical addresses (a dereference faults), asks the class tests, the view
    /// and the time zone period, stores a view the way every writer does, and checks the
    /// answers and that the words still hold what the test put there; then restores them.
    #[test]
    #[allow(clippy::unwrap_used)] // a test: a panic in the thread is the failure
    fn foreign_block_words_are_never_read_or_written() {
        std::thread::spawn(|| {
            tb::with_current(|b| {
            if crate::thread::owned() {
                println!("skipped: the runtime started this process, so its blocks are not foreign");
                return;
            }
            let words = || {
                let mut w = [b.view.load(Relaxed), b.wclass.load(Relaxed), 0, 0, 0, 0, 0, 0, 0, 0];
                for (d, s) in w.iter_mut().skip(2).zip(&b.cache) {
                    *d = s.load(Relaxed);
                }
                w
            };
            let saved = words();
            let flags = b.flags.load(Relaxed);
            // Answers before the garbage (the view path: nothing stored for this thread).
            let probe = [0x41u32, 0x7a, 0x30, 0xe9, 0x3b1, 0x4e00, 0x1_0400, 0x11_0000];
            let classes = [Class::ALPHA, Class::DIGIT, Class::SPACE, Class::UPPER, Class::PRINT];
            let want: Vec<i32> = probe.iter().flat_map(|&c| classes.iter().map(move |&m| view().isw_int(c, m))).collect();
            let garbage = |k: usize| 0xdead_0000_0000_1000usize.wrapping_add(k.wrapping_mul(0x40));
            b.view.store(garbage(0), Relaxed);
            b.wclass.store(garbage(1), Relaxed);
            for (k, w) in b.cache.iter().enumerate() {
                w.store(garbage(k.wrapping_add(2)), Relaxed);
            }
            let planted = words();
            let got: Vec<i32> = probe.iter().flat_map(|&c| classes.iter().map(move |&m| isw(c, m))).collect();
            let defined = iswctype(0x41, u64::from(Class::ALPHA.0));
            let v = core::ptr::from_ref(view()).expose_provenance();
            let vw = with_view(|w| core::ptr::from_ref(w).expose_provenance());
            store_view(b, view_of(GLOBAL));
            let fresh = crate::zone::with_period(|p| {
                let seen = *p == niji::time::Period::from_words(&[0; 3]);
                *p = niji::time::Period::from_words(&[1, 2, 3]);
                seen
            });
            let after = words();
            for (d, s) in [&b.view, &b.wclass].into_iter().chain(&b.cache).zip(saved) {
                d.store(s, Relaxed);
            }
            assert_eq!(got, want, "isw answers with garbage words");
            assert_eq!(defined, 1, "iswctype('A', alpha)");
            assert!(v != garbage(0), "view() used the garbage view word");
            assert!(vw != garbage(0), "with_view() used the garbage view word");
            assert!(fresh, "with_period read the garbage cache words");
            assert_eq!(after, planted, "a word at 0x138-0x187 of a foreign block was written");
            assert_eq!(b.flags.load(Relaxed), flags, "the flag word of a foreign block was written");
            });
        })
        .join()
        .unwrap();
    }

    /// The item-table fast path of `nl_langinfo` answers what the per-call path answers,
    /// for the built-in locales over every category number around the valid ones, item indexes
    /// past the tables and negative items.
    #[test]
    #[allow(clippy::unwrap_used)] // a test: a failed build of the view is the failure
    fn langinfo_fast_path_is_the_per_call_path() {
        let c = LocaleView::c();
        let utf8 = LocaleView::new(Locale::c_utf8(b"C.UTF-8"), 1, &|_, _| None).unwrap();
        let mut asked = 0usize;
        let mut hits = 0usize;
        // Two passes: the first decodes until the view builds its answer table,
        // the second answers every entry from the table.
        for v in [&c, &c, &utf8, &utf8] {
            for cat in (-2..16).chain([0x7fff, 0x8000]) {
                for index in (0..300).chain([0xfffe]) {
                    let item = (cat << 16) | index;
                    let want = langinfo_slow(Key::nl_item(item), v.locale());
                    assert_eq!(langinfo(item, v), want, "{:?} item {cat:#x}:{index}", v.locale().name(Cat::Ctype));
                    asked += 1;
                    hits += usize::from(want != EMPTY.as_ptr().expose_provenance());
                }
            }
        }
        for item in [-1, i32::MIN, i32::MAX, 0xffff, (6 << 16) | 3, 13 << 16] {
            assert_eq!(langinfo(item, &c), langinfo_slow(Key::nl_item(item), c.locale()), "item {item:#x}");
        }
        // Not vacuous: plenty of real entries were compared, and both tables were used.
        assert!(asked > 20_000 && hits > 600, "{asked} asked, {hits} non-empty");
        for v in [&c, &utf8] {
            assert!(!core::ptr::eq(v.answers(), &niji::locale::view::NO_ANSWERS), "{:?}: the answer table was built", v.locale().name(Cat::Ctype));
        }
    }

    #[allow(clippy::unwrap_used)]
    fn vma_at(at: usize) -> Option<(String, String)> {
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
        for line in maps.lines() {
            let mut parts = line.split_whitespace();
            let range = parts.next()?;
            let (lo, hi) = range.split_once('-')?;
            let lo = usize::from_str_radix(lo, 16).ok()?;
            let hi = usize::from_str_radix(hi, 16).ok()?;
            if (lo..hi).contains(&at) {
                let perms = parts.next()?.to_owned();
                let _off = parts.next()?;
                let _dev = parts.next()?;
                let inode = parts.next()?.to_owned();
                return Some((perms, inode));
            }
        }
        None
    }

    /// Clauses: no spec clause (in-place truncation hardening for charmap and alias files).
    /// `map_plain` copies regular files up to `PLAIN_COPY_LIMIT` into read-only anonymous memory
    /// so truncating the backing file afterwards cannot raise `SIGBUS`, handles empty files, and
    /// refuses non-regular files cleanly.
    #[test]
    #[allow(clippy::unwrap_used, clippy::expect_used)]
    fn map_plain_copies_into_anonymous_memory_and_refuses_non_regular() {
        let d = std::env::temp_dir().join(format!("niji-locale-map-plain-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("alias");
        let body: Vec<u8> = b"de de_DE.UTF-8\n".iter().copied().cycle().take(8192).collect();
        std::fs::write(&f, &body).unwrap();
        let path = f.as_os_str().as_encoded_bytes();

        let (addr, len, _) = map_plain(path).unwrap();
        assert_eq!(len, body.len());
        let (perms, inode) = vma_at(addr).expect("map_plain mapping present");
        assert_eq!(perms, "r--p", "map_plain mapping must be read-only private");
        assert_eq!(inode, "0", "map_plain mapping must be anonymous, not file-backed");
        // Truncate the backing file in place before touching the returned pages.
        std::fs::write(&f, b"").unwrap();
        assert!(conv::with_mapped_bytes(addr, len, |b| b == body.as_slice()));
        crate::raw::munmap(addr, len).unwrap();

        let (zaddr, zlen, _) = map_plain(path).unwrap();
        assert_eq!((zaddr, zlen), (0, 0));
        assert_eq!(map_plain(d.as_os_str().as_encoded_bytes()), Err(Errno::EINVAL));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn langinfo_l_and_current_match_view_and_special_handles() {
        // Clauses: s7_4_c_2 (nl_langinfo and nl_langinfo_l across real locale_t, LC_GLOBAL_LOCALE,
        // NULL, and misaligned handles).
        let loc_c = conv::addr(crate::posix::s07_locale::newlocale(LC_ALL_BIT, c"C".as_ptr(), core::ptr::null_mut()));
        let loc_u = conv::addr(crate::posix::s07_locale::newlocale(LC_ALL_BIT, c"C.UTF-8".as_ptr(), core::ptr::null_mut()));
        assert_ne!(loc_c, 0);
        assert_ne!(loc_u, 0);
        let items = [0, 14, 0x20000, 0x20001, 0x10000, 0x50000, 0xffff, -1, 0xd_0000];
        for &item in &items {
            assert_eq!(langinfo_current(item), langinfo(item, view()), "current item {item:#x}");
            for loc in [loc_c, loc_u, GLOBAL, 0, 1] {
                assert_eq!(langinfo_l(item, loc), langinfo(item, view_of(loc)), "loc {loc:#x} item {item:#x}");
            }
        }
        freelocale(loc_c);
        freelocale(loc_u);
    }
}
