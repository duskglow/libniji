//! Stdio glue (spec §12; D-12.11): `FILE` objects, the standard streams, and the library
//! services `niji_legacy::stdio_compat` runs on.
//!
//! A stream the library opens lives in a [`Slot`]: its `FILE` words (so the `FILE *` is the
//! slot's address), its lock and its record. Caller-opened slots come from the program's
//! allocator and are freed on `fclose` (deferred while an active cookie callback pins the slot).
//! The standard streams' `FILE` objects are the exported `_IO_2_1_*_` data; their lock and
//! record live in a library slot taken at first use.


use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::{AcqRel, Acquire, Relaxed, Release}};

use niji::error::{Errno, KResult};
use niji::mem::TryBox;
use niji_kernel::fd::Fd;
use niji_kernel::path::KStr;
use niji_kernel::sys::Sys;
use niji_legacy::stdio_compat::{self as sc, word, Env, Ext, Kind, StreamLock, FILE_WORDS};
use niji_rt::cap::Alloc;
use niji_rt::futex::Scope;
use niji_rt::sync::RawMutex;

use crate::sys::CSys;
use crate::{caller_alloc, conv, data, ffi, tb, thread};

mod io;
mod ops;
mod wide;

pub use io::*;
pub use ops::*;
pub use wide::*;

/// One stream's memory.
#[repr(C)]
struct Slot {
    file: [AtomicUsize; FILE_WORDS],
    lock: StreamLock,
    /// Active cookie-operation count (low 31 bits) and deferred-release flag (bit 31).
    /// Fits in the padding between `lock` (12 bytes) and `seal` (8-aligned), keeping `Slot` size unchanged.
    use_state: AtomicU32,
    /// The seal: the address of the `FILE` this record serves, xor the pointer guard (D-12.19).
    seal: AtomicUsize,
    ext: Ext,
    /// The buffer used when one cannot be allocated (T22).
    spare: [u8; sc::SPARE],
}

/// Every process allocates a slot per standard stream it uses: keep it in the <=768-byte heap
/// class (classes above 512 bytes step by 128, D-12.21). An 880-byte slot (with the plan cache
/// inline) costs each process ~2.7k instructions and two page faults; re-measure process start
/// before raising this.
const _: () = assert!(core::mem::size_of::<Slot>() <= 768);

/// Where a slot's spare buffer lies relative to its record.
const SPARE_FROM_EXT: usize = core::mem::offset_of!(Slot, spare) - core::mem::offset_of!(Slot, ext);
/// Where a slot's seal, use state, and lock lie before its record.
const SEAL_BEFORE_EXT: usize = core::mem::offset_of!(Slot, ext) - core::mem::offset_of!(Slot, seal);
const USE_BEFORE_EXT: usize = core::mem::offset_of!(Slot, ext) - core::mem::offset_of!(Slot, use_state);
const LOCK_BEFORE_EXT: usize = core::mem::offset_of!(Slot, ext) - core::mem::offset_of!(Slot, lock);
const _: () = assert!(SEAL_BEFORE_EXT == 8 && USE_BEFORE_EXT == 12 && core::mem::offset_of!(Slot, ext) % 8 == 0);

/// Bit 31 of `Slot::use_state`: `fclose` deferred freeing this caller slot while a cookie
/// operation is still active on it.
const DEFER_RELEASE: u32 = 1 << 31;
/// Active cookie-operation count mask in `Slot::use_state`.
const USE_COUNT_MASK: u32 = !DEFER_RELEASE;

/// The seal of a record serving the `FILE` at `fp` (D-12.19): unforgeable without the
/// process's pointer guard, and different for every `FILE`.
#[inline(always)]
fn seal_of(fp: usize) -> usize {
    fp ^ tb::read::<tb::PointerGuard>()
}

/// Bind the record at `ext` (in a slot) to the `FILE` at `fp`.
fn seal(ext: usize, fp: usize) {
    tb::with_c_word(ext.wrapping_sub(SEAL_BEFORE_EXT), |w| w.store(seal_of(fp), Release));
}

/// The library's side of the stream operations, anchored to a rank-2 borrow scope so `&Glue`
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

#[cfg(test)]
impl<'id> Glue<'id> {
    /// Construct a zero-sized `Glue` witness bound to `scope`'s rank-2 lifetime.
    #[inline(always)]
    pub(crate) fn in_scope(_scope: &conv::Scope<'id>) -> Self {
        Self(core::marker::PhantomData)
    }
}

fn addr_of<T>(r: &T) -> usize {
    core::ptr::from_ref(r).expose_provenance()
}

impl Env for Glue<'_> {
    type S = CSys;

    #[inline(always)]
    fn find(&self, s: &[u8], c: u8) -> Option<usize> {
        crate::strz::find_in(s, c)
    }

    /// With AVX2 and at least 32 bytes to scan, one pass ([`crate::hot::delim_copy`]);
    /// else with at least 16, the SSE2 build ([`crate::hot::delim_copy_sse2`]);
    /// else [`sc::find_copy`]'s two passes.
    #[inline(always)]
    fn find_copy(&self, s: &[u8], d: &mut [u8], c: u8) -> Option<usize> {
        let lim = d.len().checked_sub(1)?.min(s.len());
        if lim >= 32 && crate::dispatch::avx2() {
            return crate::hot::delim_copy(s, d, c);
        }
        if lim >= 16 {
            return crate::hot::delim_copy_sse2(s, d, c);
        }
        sc::find_copy(self, s, d, c)
    }

    #[inline(always)]
    fn find_copy_done(&self, n: usize) -> usize {
        // The AVX2 scan stores every whole 32-byte block it compared (`hot::delim_copy`).
        if n >= 32 && crate::dispatch::avx2() { n & !31 } else { 0 }
    }

    fn sys(&self) -> &CSys {
        &CSys
    }

    fn tid(&self) -> u32 {
        u32::try_from(thread::own_tid()).unwrap_or(0)
    }

    fn bytes(&self, addr: usize, len: usize) -> &[u8] {
        tb::stream_bytes_read(self, addr, len)
    }

    fn with_bytes_mut<R>(&self, addr: usize, len: usize, f: impl FnOnce(&mut [u8]) -> R) -> R {
        tb::with_stream_bytes(addr, len, f)
    }

    #[inline(always)]
    fn write_front_bytes(&self, addr: usize, len: usize, at: usize, data: &[u8], short: bool) -> bool {
        let mut scope = Glue(core::marker::PhantomData);
        let Some(dst) = tb::stream_subslice_mut_front(&mut scope, addr, len, at, data.len()) else { return false };
        if short {
            sc::short_copy(dst, data);
        } else {
            sc::front_copy(dst, data);
        }
        true
    }

    fn load_word(&self, addr: usize) -> usize {
        tb::with_c_word(addr, |w| w.load(Relaxed)).unwrap_or(0)
    }

    fn store_word(&self, addr: usize, v: usize) {
        tb::with_c_word(addr, |w| w.store(v, Relaxed));
    }

    fn malloc(&self, n: usize) -> usize {
        caller_alloc::malloc(n).expose_provenance()
    }

    fn spare(&self, ext: usize) -> (usize, usize) {
        // Every record lives in a slot (`new_slot`), its spare buffer after it.
        (ext.saturating_add(SPARE_FROM_EXT), sc::SPARE)
    }

    fn realloc(&self, addr: usize, n: usize) -> usize {
        caller_alloc::realloc(core::ptr::with_exposed_provenance_mut(addr), n).expose_provenance()
    }

    fn free(&self, addr: usize) {
        caller_alloc::free(core::ptr::with_exposed_provenance_mut(addr));
    }

    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    fn call3(&self, f: usize, a: usize, b: usize, c: usize) -> isize {
        let w = |v: usize| i64::from_ne_bytes(v.to_ne_bytes());
        isize::try_from(
            // UNSAFE(extern) SAFETY: target function address and arguments follow the C callback/loader ABI contract.
            unsafe { ffi::niji_machine_call3(f, w(a), w(b), w(c)) }).unwrap_or(-1)
    }

    fn errno(&self) -> i32 {
        crate::errno::get()
    }

    fn set_errno(&self, e: Errno) {
        crate::errno::set(e);
    }

    // TIER(none; trait accessor): returns the global _IO_list_all head pointer, not a second path.
    fn list_head(&self) -> &AtomicUsize {
        &data::_IO_list_all
    }

    fn file_at(&self, addr: usize) -> &[AtomicUsize] {
        tb::file_words_for_stdio(self, addr).unwrap_or(&[])
    }

    /// D-12.19: `ext` must be 8-aligned with the seal before it naming `fp`. The seal lies in
    /// the word before the record; a crafted `ext` is only read (a bad address faults, as any
    /// wild `FILE *` may), never written, before it passes.
    #[inline(always)]
    fn record(&self, fp: usize, ext: usize) -> bool {
        if ext <= SEAL_BEFORE_EXT || !ext.is_multiple_of(8) {
            return false;
        }
        tb::with_c_word(ext.wrapping_sub(SEAL_BEFORE_EXT), |seal| seal.load(Relaxed) == seal_of(fp)).unwrap_or(false)
    }

    fn lock_of(&self, ext: usize) -> &StreamLock {
        tb::stream_lock_at(self, ext.wrapping_sub(LOCK_BEFORE_EXT))
    }

    fn with_ext<R>(&self, addr: usize, f: impl FnOnce(&mut Ext) -> R) -> R {
        tb::with_stream_ext(addr, f)
    }

    fn cookie_enter(&self, ext: usize) {
        slot_enter(ext);
    }

    fn cookie_leave(&self, fp: usize, ext: usize) {
        slot_leave(fp, ext);
    }
}

// ------------------------------------------------------------------------------ slots

niji_kernel::phase! { startup(stdio), zeroed;
    /// Standard-stream slots left over by a lost set-up race, linked through their `_chain` word.
    static FREE: AtomicUsize = AtomicUsize::new(0);
}
niji_kernel::phase! { startup(stdio), zeroed;
    /// Serializes the free list and the standard streams' set-up.
    pub(crate) static SLOTS: RawMutex = RawMutex::new();
}

/// Where a slot's memory comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    /// The program's allocator (`malloc` through the symbol), released by `fclose`: a stream the
    /// program opens, which a program that replaces `malloc` sees made and freed (D-12.31).
    Caller,
    /// The library's heap (or its reserve, T22), kept for the process: a standard stream's
    /// record, which is set up without the program asking for memory (D-12.17).
    Library,
}

/// A new slot, its `FILE` words zero but `_lock` and the record's, pointing at its lock and record.
#[inline(always)]
fn fresh_slot() -> Slot {
    Slot { file: [const { AtomicUsize::new(0) }; FILE_WORDS], lock: StreamLock::new(), use_state: AtomicU32::new(0), seal: AtomicUsize::new(0), ext: Ext::default(), spare: [0; sc::SPARE] }
}

/// A slot for a new stream from `from`, its `FILE` words zeroed and pointing at its lock and
/// record: the slot's address (the `FILE *`).
// Fixed boundary for its start-up/fork hot-text key (off the hot paths: the call is free).
#[inline(never)]
fn new_slot(al: Alloc<'_>, from: Source) -> KResult<usize> {
    fn init_slot(slot: &mut Slot) -> usize {
        let fp = addr_of(&*slot);
        if let (Some(l), Some(e)) = (slot.file.get(word::LOCK), slot.file.get(word::EXT)) {
            l.store(addr_of(&slot.lock), Relaxed);
            e.store(addr_of(&slot.ext), Relaxed);
        }
        seal(addr_of(&slot.ext), fp);
        fp
    }
    if from == Source::Caller {
        return caller_alloc::with_new_value(fresh_slot(), init_slot);
    }
    if let Some(fp) = reuse_slot() {
        return Ok(fp);
    }
    match TryBox::new(fresh_slot()) {
        Ok(b) => Ok(init_slot(b.leak())),
        // Routed and the replacement refused: the reserve (a standard stream's slot, T22).
        Err(_) => conv::with_fresh_value(crate::heap::routed_reserve(al, size_of::<Slot>()), fresh_slot(), init_slot).ok_or(Errno::ENOMEM),
    }
}

/// A library slot from the free list, its `FILE` words zeroed but `_lock` and the record's.
#[cold]
#[inline(never)]
fn reuse_slot() -> Option<usize> {
    Glue::with(|glue| {
        SLOTS.lock_raw(&CSys, Scope::Private);
        let fp = FREE.load(Acquire);
        if fp != 0 {
            let next = glue.file_at(fp).get(word::CHAIN).map_or(0, |w| w.load(Relaxed));
            FREE.store(next, Release);
        }
        SLOTS.unlock(&CSys, Scope::Private);
        if fp == 0 {
            return None;
        }
        let file = glue.file_at(fp);
        const { assert!(word::LOCK < word::EXT) };
        let zero = |words: &[AtomicUsize]| words.iter().for_each(|w| w.store(0, Relaxed));
        zero(file.get(..word::LOCK).unwrap_or(&[]));
        zero(file.get(word::LOCK + 1..word::EXT).unwrap_or(&[]));
        zero(file.get(word::EXT + 1..).unwrap_or(&[]));
        seal(file.get(word::EXT).map_or(0, |w| w.load(Relaxed)), fp);
        Some(fp)
    })
}

/// Give a closed stream's slot back to the program's allocator (`Source::Caller`). Its seal is
/// cleared first so a stale `FILE *` is refused immediately; if an outer cookie operation still
/// pins the slot, the actual free is deferred until the outermost cookie operation returns.
fn release_slot(fp: usize, ext: usize) {
    tb::with_c_word(ext.wrapping_sub(SEAL_BEFORE_EXT), |w| w.store(0, Release));
    if Glue::with(|glue| tb::slot_use_state(glue, ext.wrapping_sub(USE_BEFORE_EXT)).is_some_and(|u| u.load(Acquire) != 0))
        && release_slot_defer(ext)
    {
        return;
    }
    finish_release_slot(fp, ext);
}

/// Mark a pinned slot for deferred release when an active cookie operation holds it.
#[cold]
#[inline(never)]
fn release_slot_defer(ext: usize) -> bool {
    Glue::with(|glue| {
        if let Some(u) = tb::slot_use_state(glue, ext.wrapping_sub(USE_BEFORE_EXT)) {
            let prev = u.fetch_or(DEFER_RELEASE, AcqRel);
            if prev & USE_COUNT_MASK != 0 {
                return true;
            }
        }
        false
    })
}

/// Return a closed slot's `printf` plan cache to the pool and free the slot.
#[inline(never)]
fn finish_release_slot(fp: usize, ext: usize) {
    let plans = tb::with_stream_ext(ext, |e| core::mem::take(&mut e.printf_plans));
    crate::printf::give_back_plans(plans);
    caller_alloc::release(fp);
}

/// Pin a slot across an active cookie operation.
#[cold]
#[inline(never)]
fn slot_enter(ext: usize) {
    Glue::with(|glue| {
        if let Some(u) = tb::slot_use_state(glue, ext.wrapping_sub(USE_BEFORE_EXT)) {
            u.fetch_add(1, Acquire);
        }
    });
}

/// Unpin a slot after a cookie operation, freeing it when `fclose` deferred release.
#[cold]
#[inline(never)]
fn slot_leave(fp: usize, ext: usize) {
    let release = Glue::with(|glue| {
        tb::slot_use_state(glue, ext.wrapping_sub(USE_BEFORE_EXT)).is_some_and(|u| u.fetch_sub(1, AcqRel) == (DEFER_RELEASE | 1))
    });
    if release {
        finish_release_slot(fp, ext);
    }
}

/// `f` under the slot lock, which the `printf` plan-cache pool shares (D-12.31).
pub(crate) fn under_slot_lock<R>(f: impl FnOnce() -> R) -> R {
    SLOTS.lock_raw(&CSys, Scope::Private);
    let r = f();
    SLOTS.unlock(&CSys, Scope::Private);
    r
}

/// Return a standard stream's slot that lost its set-up race (`Source::Library`).
#[cold]
#[inline(never)]
fn recycle(fp: usize) {
    Glue::with(|glue| {
        SLOTS.lock_raw(&CSys, Scope::Private);
        if let Some(w) = glue.file_at(fp).get(word::CHAIN) {
            w.store(FREE.load(Acquire), Relaxed);
        }
        FREE.store(fp, Release);
        SLOTS.unlock(&CSys, Scope::Private);
    });
}

/// The descriptor of a standard stream's `FILE` (`None` for any other).
fn standard_fd(fp: usize) -> Option<i32> {
    [(addr_of(&data::_IO_2_1_stdin_), 0), (addr_of(&data::_IO_2_1_stdout_), 1), (addr_of(&data::_IO_2_1_stderr_), 2)].iter().find(|(a, _)| *a == fp).map(|(_, fd)| *fd)
}

/// Set up a standard stream at first use (once, whichever thread comes first). Its slot comes
/// from the heap, or with the heap exhausted from the library's reserve (`heap`, T22), so a
/// program out of memory can still report (D-12.17).
fn set_up_standard(glue: &Glue<'_>, al: Alloc<'_>, fp: usize, file: &[AtomicUsize], fd: i32) -> KResult<()> {
    SLOTS.lock_raw(&CSys, Scope::Private);
    let done = sc::parts(glue, file).is_some();
    SLOTS.unlock(&CSys, Scope::Private);
    if done {
        return Ok(());
    }
    let slot = new_slot(al, Source::Library)?;
    let slot_file = glue.file_at(slot);
    let (lock, ext) = (slot_file.get(word::LOCK).map_or(0, |w| w.load(Relaxed)), slot_file.get(word::EXT).map_or(0, |w| w.load(Relaxed)));
    SLOTS.lock_raw(&CSys, Scope::Private);
    let raced = sc::parts(glue, file).is_some();
    if !raced {
        seal(ext, fp);
        tb::with_stream_ext(ext, |e| sc::setup_standard(glue, file, e, fd));
        if let (Some(l), Some(e)) = (file.get(word::LOCK), file.get(word::EXT)) {
            l.store(lock, Relaxed);
            e.store(ext, Release);
        }
    }
    SLOTS.unlock(&CSys, Scope::Private);
    if raced {
        recycle(slot);
    } else {
        sc::link(glue, fp, file);
    }
    Ok(())
}

/// A stream's words, lock and record address (a standard stream is set up at first use).
/// Inlined into [`with`] and the open/close paths (the call would be ~10 of its ~44
/// instructions per operation); a standard stream's first use is out of line.
#[inline(always)]
fn parts<'a>(glue: &'a Glue<'_>, fp: usize) -> KResult<(&'a [AtomicUsize], &'a StreamLock, usize)> {
    let file = tb::file_words_for_stdio(glue, fp).ok_or(Errno::EINVAL)?;
    if let Some((lock, ext)) = sc::parts(glue, file) {
        return Ok((file, lock, ext));
    }
    // A standard stream's slot is made at its first use, by whichever operation comes first.
    parts_first_use(glue, crate::heap::grant(), fp, file)
}

/// [`parts`] of a stream not set up: a standard stream is set up now, anything else is `EBADF`.
#[cold]
#[inline(never)]
fn parts_first_use<'a>(glue: &'a Glue<'_>, al: Alloc<'_>, fp: usize, file: &'a [AtomicUsize]) -> KResult<(&'a [AtomicUsize], &'a StreamLock, usize)> {
    let fd = standard_fd(fp).ok_or(Errno::EBADF)?;
    set_up_standard(glue, al, fp, file, fd)?;
    sc::parts(glue, file).map(|(l, e)| (file, l, e)).ok_or(Errno::EBADF)
}

/// Whether an operation takes the stream's lock (the plain forms) or the caller holds it (the
/// `_unlocked` forms).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Locking {
    /// The operation locks, unless the caller took over locking (`__fsetlocking`).
    Locked,
    /// The caller holds the lock.
    Unlocked,
}

/// Run `f` on the stream `fp`, with its lock held as `how` says.
pub fn with<T>(fp: usize, how: Locking, f: impl for<'a, 'id> FnOnce(&'a Glue<'id>, &'a [AtomicUsize], &'a mut Ext) -> T) -> KResult<T> {
    Glue::with(|glue| {
        let (file, lock, ext) = parts(glue, fp)?;
        // The only thread (the mode `Alone`) needs no stream lock: its own `flockfile` is recursive.
        // Read the thread id only when the lock is taken.
        let take = how == Locking::Locked && !sc::by_caller(file) && !matches!(niji_rt::thread::mode::now(), niji_rt::thread::mode::Now::Alone(_));
        let me = if take { acquire_stream_lock(lock) } else { 0 };
        if tb::with_stream_ext(ext, |e| matches!(e.kind, Kind::Cookie(_))) {
            return Ok(with_cookie_call(fp, ext, take, me, f));
        }
        let r = tb::with_stream_ext(ext, |e| f(glue, file, e));
        if take {
            release_stream_lock(lock, me);
        }
        Ok(r)
    })
}

/// Acquire a stream lock for the calling thread and return its TID.
#[inline(never)]
fn acquire_stream_lock(lock: &StreamLock) -> u32 {
    let me = Glue::with(|g| g.tid());
    lock.lock(&CSys, me);
    me
}

/// Release a stream lock held by `me`.
#[inline(never)]
fn release_stream_lock(lock: &StreamLock, me: u32) {
    lock.unlock(&CSys, me);
}

/// Run `f` on a `Kind::Cookie` stream using a stack-local `Ext` copy and pinning the slot
/// across callbacks, then write back (unless closed), unlock if `take`, and unpin.
#[cold]
#[inline(never)]
fn with_cookie_call<T>(
    fp: usize,
    ext: usize,
    take: bool,
    me: u32,
    f: impl for<'a, 'id> FnOnce(&'a Glue<'id>, &'a [AtomicUsize], &'a mut Ext) -> T,
) -> T {
    let mut local = cookie_enter_local(ext);
    let r = Glue::with(|glue| {
        let file = tb::file_words_trusted_for_stdio(glue, fp);
        f(glue, file, &mut local)
    });
    cookie_leave_local(fp, ext, &local, take, me);
    r
}

/// Pin a cookie slot and copy `Slot::ext` by value so the caller never borrows `Slot::ext`.
#[cold]
#[inline(never)]
fn cookie_enter_local(ext: usize) -> Ext {
    slot_enter(ext);
    tb::with_stream_ext(ext, |e| *e)
}

/// Write back a cookie stream's local `Ext` unless closed, unlock if `take`, and unpin the slot.
#[cold]
#[inline(never)]
fn cookie_leave_local(fp: usize, ext: usize, local: &Ext, take: bool, me: u32) {
    tb::with_stream_ext(ext, |slot| {
        if slot.kind != Kind::Closed {
            *slot = *local;
        }
    });
    if take {
        Glue::with(|glue| glue.lock_of(ext).unlock(&CSys, me));
    }
    slot_leave(fp, ext);
}

/// Inline byte-output front path (D-12.19): writes directly into an open sealed write window,
/// returning [`Front::Locked`] when locking is needed (handled out-of-line in `put_front_locked`)
/// or [`Front::General`] for unbuffered/line-buffered/wide/full streams.
#[inline(always)]
fn put_front(fp: usize, how: Locking, data: &[u8]) -> Front {
    put_front_ext(fp, how, data).0
}

/// [`put_front`] with the record it accepted (meaningful with [`Front::Locked`]): the locked
/// paths take the lock in that record without reading and checking it again.
/// Kept closure-free so LLVM inlines the leaf directly into `fwrite_unlocked` without a frame.
#[inline(always)]
fn put_front_ext(fp: usize, how: Locking, data: &[u8]) -> (Front, usize) {
    let glue = Glue(core::marker::PhantomData);
    let Some(file) = tb::file_words_for_stdio(&glue, fp) else { return (Front::General, 0) };
    let Some(p) = sc::window_room(file, data.len()) else { return (Front::General, 0) };
    let ext = sc::ext_word(file);
    if !glue.record(fp, ext) {
        return (Front::General, 0);
    }
    // The mode first: in a process with one thread the flags word is not loaded at all.
    if how == Locking::Unlocked || matches!(niji_rt::thread::mode::now(), niji_rt::thread::mode::Now::Alone(_)) || sc::by_caller(file) {
        let e = tb::stream_ext_ref(&glue, ext);
        let done = sc::put_front(&glue, file, e, data, p);
        return (if done { Front::Done } else { Front::General }, ext);
    }
    (Front::Locked, ext)
}

/// What [`put_front`] did.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Front {
    /// The bytes are in the window.
    Done,
    /// Try again under the stream's lock ([`put_front_locked`]).
    Locked,
    /// The general path.
    General,
}

/// What [`delim_front`] did when it did not finish the record.
#[derive(Clone, Copy, PartialEq, Eq)]
enum DelimMiss {
    /// Try again under the stream's lock ([`delim_locked`]).
    Locked,
    /// The general path.
    General,
    /// The general path, the first `.0` bytes of the record already in `*lineptr` ([`sc::Partial`]).
    Missed(usize),
}

/// [`put_front`], then [`put_front_locked`] when the lock is needed: whether the bytes went in.
#[inline(always)]
fn front_done(fp: usize, how: Locking, data: &[u8]) -> bool {
    match put_front_ext(fp, how, data) {
        (Front::Done, _) => true,
        (Front::Locked, ext) => put_front_locked_at(fp, ext, data),
        (Front::General, _) => false,
    }
}

/// [`put_front`] under the stream's lock (another thread may use the stream): the record read
/// and checked, then [`front_locked`].
#[inline(never)]
fn put_front_locked(fp: usize, data: &[u8]) -> bool {
    Glue::with(|glue| {
        let Some(file) = tb::file_words_for_stdio(glue, fp) else { return false };
        let ext = sc::ext_word(file);
        glue.record(fp, ext) && front_locked(fp, ext, data)
    })
}

/// [`front_locked`] out of line, for a record [`put_front_ext`] accepted.
#[inline(never)]
fn put_front_locked_at(fp: usize, ext: usize, data: &[u8]) -> bool {
    front_locked(fp, ext, data)
}

/// The front path under the lock of `ext` (a record [`Glue::record`] accepted for `fp`): the
/// uncontended form [`front_lock_fast`], else [`front_under_lock`] out of line.
#[inline(always)]
fn front_locked(fp: usize, ext: usize, data: &[u8]) -> bool {
    front_lock_fast(fp, ext, data).unwrap_or_else(|| front_locked_full(fp, ext, data))
}

/// [`front_under_lock`] out of line: the lock held by another thread, or no thread block TID.
#[cold]
#[inline(never)]
fn front_locked_full(fp: usize, ext: usize, data: &[u8]) -> bool {
    front_under_lock(fp, ext, data)
}

/// Front path under an uncontended lock, as [`putc_lock_c`] does it (the thread block's TID,
/// [`StreamLock::lock_fast`], the window, the copy, [`StreamLock::unlock_held`]; the wake out of
/// line): whether the bytes went in, or `None` with nothing taken when the lock is another
/// thread's or the TID is not the thread block's (then [`front_under_lock`]). Avoids routing
/// multithreaded `fputs` through `fputs_slow` and re-validating the record and window.
#[inline(always)]
// TIER(stdio::front_under_lock): inline uncontended locked write fronting fputs_slow/fwrite_slow.
fn front_lock_fast(fp: usize, ext: usize, data: &[u8]) -> Option<bool> {
    match front_lock_try(fp, ext, data) {
        Held::Done => Some(true),
        Held::Missed => Some(false),
        Held::Wake(done) => {
            Glue::with(|glue| front_wake(glue.lock_of(ext)));
            Some(done)
        }
        Held::Full => None,
    }
}

/// What [`front_lock_try`] did.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    /// The bytes are in the window and the lock is released.
    Done,
    /// The front path did not apply (a closed or full window, or no record words); the lock
    /// is released: the general path, which takes the lock again.
    Missed,
    /// The lock is released and another thread waits for it: wake it ([`StreamLock::wake`]),
    /// then go on as [`Held::Done`] (true) or [`Held::Missed`] (false).
    Wake(bool),
    /// Nothing taken: the lock is another thread's, or the thread block holds no TID
    /// ([`front_under_lock`]).
    Full,
}

/// Uncontended locked front path with no call in it (the TID, the lock, the window, the copy,
/// the release; the copy is inline when the caller bounds `data` to 1..=[`sc::FRONT_INLINE`]
/// bytes, see [`front_bounded`]). Every case it cannot finish is an answer, so the caller ends
/// each in one tail call and its locked leaf needs no stack frame or callee-saved registers.
#[inline(always)]
fn front_lock_try(fp: usize, ext: usize, data: &[u8]) -> Held {
    Glue::with(|glue| {
        let Some(file) = tb::file_words_for_stdio(glue, fp) else { return Held::Missed };
        let Some(me) = thread::own_tid_fast() else { return Held::Full };
        let lock = glue.lock_of(ext);
        if !lock.lock_fast(me) {
            return Held::Full;
        }
        // The short form for data within the leaves' bound (inline, no call); longer data as before.
        let put = |p| {
            tb::with_stream_ext(ext, |e| {
                if front_bounded(data) { sc::put_front_short(glue, file, e, data, p) } else { sc::put_front(glue, file, e, data, p) }
            })
        };
        let done = sc::window_room(file, data.len()).is_some_and(put);
        if lock.unlock_held() {
            return Held::Wake(done);
        }
        if done { Held::Done } else { Held::Missed }
    })
}

/// Whether `data` is within the leaves' bound (1 to [`sc::FRONT_INLINE`] bytes). The locked
/// leaves test it again before [`front_lock_try`]: they are called only with such data, and the
/// test lets the compiler drop the copy's `memcpy` call (and with it the stack frame).
#[inline(always)]
fn front_bounded(data: &[u8]) -> bool {
    data.len().wrapping_sub(1) < sc::FRONT_INLINE
}

/// [`front_lock_fast`]'s unlock freed a lock another thread waits for: wake it.
#[cold]
#[inline(never)]
fn front_wake(lock: &StreamLock) {
    lock.wake(&CSys);
}

/// The front path under the lock of `ext`, a record [`Glue::record`] accepted for `fp` (the
/// record stays the stream's while the `FILE` is open: `freopen` sets it up again in place):
/// the window and the buffer are read again under the lock. Inlined into the out-of-line locked
/// paths ([`putc_lock_c`] stores one byte without a call or a copy dispatch).
#[inline(always)]
fn front_under_lock(fp: usize, ext: usize, data: &[u8]) -> bool {
    Glue::with(|glue| {
        let Some(file) = tb::file_words_for_stdio(glue, fp) else { return false };
        let lock = glue.lock_of(ext);
        let me = glue.tid();
        lock.lock(&CSys, me);
        let done = sc::window_room(file, data.len()).is_some_and(|p| tb::with_stream_ext(ext, |e| sc::put_front(glue, file, e, data, p)));
        lock.unlock(&CSys, me);
        done
    })
}

/// The current `stdin`, `stdout`, `stderr` (the variables; programs may assign them).
pub fn stdin() -> usize {
    data::stdin.load(Relaxed).expose_provenance()
}

/// See [`stdin`].
pub fn stdout() -> usize {
    data::stdout.load(Relaxed).expose_provenance()
}

/// See [`stdin`].
pub fn stderr() -> usize {
    data::stderr.load(Relaxed).expose_provenance()
}

// ------------------------------------------------------------------------------ open, close

/// A new stream on `kind`: its `FILE *`.
fn open_stream(al: Alloc<'_>, kind: Kind, mode: &sc::Mode, fd: i32) -> KResult<usize> {
    let fp = new_slot(al, Source::Caller)?;
    Glue::with(|glue| {
        let (file, _, ext) = parts(glue, fp)?;
        tb::with_stream_ext(ext, |e| sc::setup(glue, file, e, kind, mode, fd));
        sc::link(glue, fp, file);
        Ok(fp)
    })
}

/// A write-only append stream (`a`, which POSIX opens "for writing at end-of-file") starts at
/// the end of the file, as of opening; `a+` reads from the start (D-12.16). A descriptor that
/// cannot seek keeps its position.
fn start_at_end(fd: Fd, m: &sc::Mode) {
    if m.append && !m.read {
        let _ = CSys.lseek(fd, 0, niji_kernel::uapi::SEEK_END);
    }
}

/// Open a filesystem path as a buffered `FILE` stream.
pub fn fopen(al: Alloc<'_>, path: KResult<KStr<'_>>, mode: KResult<&[u8]>) -> KResult<usize> {
    let mode = mode?;
    let m = sc::parse_mode(mode)?;
    // `,ccs=CHARSET`: wide-oriented on that charset (an unknown one fails, as `iconv_open`).
    let codec = match sc::mode_charset(mode) {
        Some(name) => Some(crate::iconv::codec_named(name)?),
        None => None,
    };
    let fd = CSys.openat(Fd::CWD, path?, sc::open_flags(&m), 0o666)?;
    start_at_end(fd, &m);
    let fp = open_stream(al, Kind::Fd(fd.raw()), &m, fd.raw()).inspect_err(|_| {
        let _ = CSys.close(fd);
    })?;
    if let Some(c) = codec {
        with(fp, Locking::Locked, |_, file, ext| sc::set_wide(file, ext, sc::Codec::charset(c)))?;
    }
    Ok(fp)
}

/// `fdopen(fd, mode)`: the mode must fit the descriptor's access mode. `a`/`a+` set `O_APPEND`
/// on the descriptor when it lacks it (every write then lands at the end atomically, through the
/// stream or any descriptor sharing the open file description) and keep its offset, which
/// becomes the stream's position (POSIX fdopen; D-12.16).
pub fn fdopen(al: Alloc<'_>, fd: i32, mode: KResult<&[u8]>) -> KResult<usize> {
    use niji_kernel::ops::FcntlInt;
    use niji_kernel::uapi::{O_APPEND, O_RDONLY, O_RDWR, O_WRONLY};
    let m = sc::parse_mode(mode?)?;
    let flags = CSys.fcntl_int(Fd::new(fd), FcntlInt::GetFl, 0)?;
    let acc = u32::try_from(flags).map_err(|_| Errno::EBADF)? & (O_RDONLY | O_WRONLY | O_RDWR);
    if (m.read && acc == O_WRONLY) || (m.write && acc == O_RDONLY) {
        return Err(Errno::EINVAL);
    }
    if m.append && u32::try_from(flags).unwrap_or(0) & O_APPEND == 0 {
        CSys.fcntl_int(Fd::new(fd), FcntlInt::SetFl, flags | i64::from(O_APPEND))?;
    }
    open_stream(al, Kind::Fd(fd), &m, fd)
}

/// `fclose(fp)`: the stream leaves the list, is closed and its slot freed (a standard stream's
/// `FILE` stays, closed). The list walkers (`fflush(NULL)`, `exit`) hold the list lock while they
/// reach a stream, so none can reach the slot once it has left the list.
pub fn fclose(fp: usize) -> KResult<()> {
    let (ext, r) = Glue::with(|glue| -> KResult<(usize, KResult<()>)> {
        let (file, lock, ext) = parts(glue, fp)?;
        sc::unlink(glue, fp);
        let me = glue.tid();
        // The only thread takes and releases the lock without atomics. The mode is read again for
        // the release: the close may run a cookie function that creates a thread.
        niji_rt::with_mode!(m => lock.lock_in(m, &CSys, me));
        if tb::with_stream_ext(ext, |e| matches!(e.kind, Kind::Cookie(_))) {
            return Ok((0, fclose_cookie(fp, ext, me)));
        }
        let r = tb::with_stream_ext(ext, |e| sc::close(glue, file, e));
        niji_rt::with_mode!(m => lock.unlock_in(m, &CSys, me));
        Ok((ext, r))
    })?;
    if ext != 0 && standard_fd(fp).is_none() {
        release_slot(fp, ext);
    }
    r
}

/// [`fclose`] for a `Kind::Cookie` stream: pin the slot and run on a stack-local `Ext` copy so
/// callbacks neither alias `Slot::ext` nor UAF `Slot` on re-entrant `fclose`.
#[cold]
#[inline(never)]
fn fclose_cookie(fp: usize, ext: usize, me: u32) -> KResult<()> {
    slot_enter(ext);
    let r = Glue::with(|glue| {
        let file = tb::file_words_trusted_for_stdio(glue, fp);
        let mut local = tb::with_stream_ext(ext, |e| *e);
        let r = sc::close(glue, file, &mut local);
        tb::with_stream_ext(ext, |slot| *slot = local);
        niji_rt::with_mode!(m => glue.lock_of(ext).unlock_in(m, &CSys, me));
        r
    });
    if standard_fd(fp).is_none() {
        release_slot(fp, ext);
    }
    slot_leave(fp, ext);
    r
}

/// `fcloseall`: close every stream. 0, or `EOF` if a close failed.
pub fn fcloseall() -> KResult<()> {
    let mut result = Ok(());
    Glue::with(|glue| {
        sc::close_every(glue, &mut |fp| {
            if let Err(e) = fclose(fp) {
                result = Err(e);
            }
        });
    });
    result
}

/// `freopen(path, mode, fp)`: the stream's backing is closed (errors ignored) and the same
/// `FILE` reopened on `path`, on the same descriptor number when the old backing had one
/// (`dup3`). A NULL path reopens the same descriptor with the new mode.
pub fn freopen(path: KResult<Option<KStr<'_>>>, mode: KResult<&[u8]>, fp: usize) -> KResult<usize> {
    let m = sc::parse_mode(mode?)?;
    let path = path?;
    Glue::with(|glue| {
        let (file, lock, ext_addr) = parts(glue, fp)?;
        let me = glue.tid();
        lock.lock(&CSys, me);
        if tb::with_stream_ext(ext_addr, |e| matches!(e.kind, Kind::Cookie(_))) {
            return freopen_cookie(path, &m, fp, ext_addr, me);
        }
        let result = tb::with_stream_ext(ext_addr, |ext| freopen_body(glue, path, &m, fp, file, ext));
        lock.unlock(&CSys, me);
        result
    })
}

/// [`freopen`] on a `Kind::Cookie` stream: pin the slot and flush on a stack-local `Ext` copy.
#[cold]
#[inline(never)]
fn freopen_cookie(
    path: Option<KStr<'_>>,
    m: &sc::Mode,
    fp: usize,
    ext_addr: usize,
    me: u32,
) -> KResult<usize> {
    slot_enter(ext_addr);
    let r = Glue::with(|glue| {
        let file = tb::file_words_trusted_for_stdio(glue, fp);
        let mut local = tb::with_stream_ext(ext_addr, |e| *e);
        let r = freopen_body(glue, path, m, fp, file, &mut local);
        tb::with_stream_ext(ext_addr, |slot| {
            if slot.kind != Kind::Closed {
                *slot = local;
            }
        });
        glue.lock_of(ext_addr).unlock(&CSys, me);
        r
    });
    slot_leave(fp, ext_addr);
    r
}

/// Core `freopen` work with the stream's lock held.
fn freopen_body(
    glue: &Glue<'_>,
    path: Option<KStr<'_>>,
    m: &sc::Mode,
    fp: usize,
    file: &[AtomicUsize],
    ext: &mut Ext,
) -> KResult<usize> {
    let old_fd = match ext.kind {
        Kind::Fd(fd) => Some(fd),
        _ => None,
    };
    let fd = match path {
        Some(p) => freopen_path(glue, p, m, old_fd, file, ext)?,
        None => freopen_null(glue, m, old_fd, file, ext)?,
    };
    start_at_end(Fd::new(fd), m);
    if ext.buf_owned && ext.buf != 0 {
        glue.free(ext.buf);
    }
    sc::setup(glue, file, ext, Kind::Fd(fd), m, fd);
    Ok(fp)
}

/// Reopen on a new path, reusing `old_fd` via `dup3` when present.
fn freopen_path(glue: &Glue<'_>, p: KStr<'_>, m: &sc::Mode, old_fd: Option<i32>, file: &[AtomicUsize], ext: &mut Ext) -> KResult<i32> {
    let _ = sc::flush(glue, file, ext);
    if ext.kind == Kind::Closed {
        return Err(Errno::EBADF);
    }
    let new = CSys.openat(Fd::CWD, p, sc::open_flags(m), 0o666)?;
    let fd = match old_fd {
        Some(o) if o != new.raw() => {
            let cloexec = if m.cloexec { niji_kernel::uapi::O_CLOEXEC } else { 0 };
            let r = CSys.dup3(new, Fd::new(o), cloexec);
            let _ = CSys.close(new);
            r?.raw()
        }
        _ => new.raw(),
    };
    if let Some(o) = old_fd.filter(|&o| o != fd) {
        let _ = CSys.close(Fd::new(o));
    }
    Ok(fd)
}

/// `freopen(NULL, mode, fp)`: update descriptor flags in place.
fn freopen_null(glue: &Glue<'_>, m: &sc::Mode, old_fd: Option<i32>, file: &[AtomicUsize], ext: &mut Ext) -> KResult<i32> {
    use niji_kernel::ops::FcntlInt;
    use niji_kernel::uapi::{O_APPEND, O_RDONLY, O_RDWR, O_WRONLY};
    let o = old_fd.ok_or(Errno::EBADF)?;
    let flags = CSys.fcntl_int(Fd::new(o), FcntlInt::GetFl, 0)?;
    let f = u32::try_from(flags).map_err(|_| Errno::EBADF)?;
    let acc = f & (O_RDONLY | O_WRONLY | O_RDWR);
    if (m.read && acc == O_WRONLY) || (m.write && acc == O_RDONLY) {
        return Err(Errno::EBADF);
    }
    let _ = sc::flush(glue, file, ext);
    let want = if m.append { f | O_APPEND } else { f & !O_APPEND };
    if want != f {
        CSys.fcntl_int(Fd::new(o), FcntlInt::SetFl, i64::from(want))?;
    }
    if m.cloexec {
        CSys.fcntl_int(Fd::new(o), FcntlInt::SetFd, 1)?;
    }
    Ok(o)
}

/// `fileno(fp)`: the descriptor, or `EBADF` for a stream without one.
pub fn fileno(fp: usize, how: Locking) -> KResult<i32> {
    with(fp, how, |_, _, ext| match ext.kind {
        Kind::Fd(fd) => Ok(fd),
        _ => Err(Errno::EBADF),
    })?
}

/// `fflush(fp)`; `fflush(NULL)` flushes every stream.
pub fn fflush(fp: usize, how: Locking) -> KResult<()> {
    if fp == 0 {
        return Glue::with(|glue| sc::flush_all(glue));
    }
    with(fp, how, |g, file, ext| sc::flush(g, file, ext))?
}

/// At `exit`: every stream's pending output is written (§12.1).
pub fn flush_at_exit() {
    let _ = Glue::with(|glue| sc::flush_all(glue));
}

/// `__libc_freeres`: the buffers the library allocated for streams go back when they hold
/// nothing (`sc::release_buffers`).
#[cold]
#[inline(never)]
pub(crate) fn release_buffers() {
    Glue::with(|glue| sc::release_buffers(glue));
}

/// In a `fork` child: free vanished threads' stream locks and remap `parent_tid` to the child.
pub fn after_fork_in_child(parent_tid: u32) {
    Glue::with(|glue| sc::reset_locks_in_child(glue, parent_tid));
}

/// In a threaded parent's `fork` child: the formatting locks a gone thread held, freed (D-22.38).
pub(crate) fn free_gone_holders() {
    crate::printf::free_gone_holders();
}
