//! The calling thread's block (`niji_rt::tls`), reached through the thread pointer.
//!
//! In a process libniji started, the runtime made the block (`crate::runtime`). Under glibc's
//! `ld.so`, or in a test process the host C library started, the thread pointer names glibc's
//! thread descriptor, whose `tcbhead_t` has the same prefix and keeps 0x80–0x280 reserved and
//! zero: libniji's fields fall in that range, and the descriptor is larger than the block.

use core::ffi::c_int;

use core::sync::atomic::{AtomicU32, AtomicU8, AtomicUsize};

use niji_rt::thread::{Thread, KEYS, SLOT_SIZE};
#[cfg(feature = "runtime")]
use niji_rt::tls::ERRNO_OFFSET;
use niji_rt::tls::ThreadBlock;

/// The thread pointer (`%fs:0`): the block's self word (`ThreadBlock::tcb`, which holds the
/// thread pointer in every block, libniji's and glibc's), read with one `%fs`-relative load
/// instead of a call to `niji_machine_tp` (`__errno_location` is this plus an add).
#[inline]
pub fn tp() -> usize {
    read::<Tcb>()
}

/// A field of the calling thread's block that [`read`] loads with one `%fs`-relative `mov`
/// (plan S2 category *tb-field*). Sealed: only the markers `field!`
/// makes (and the two [`Field32`] words) implement it, so a caller names a field, never an
/// offset or a type.
pub trait Field: sealed::Sealed {
    /// The field's offset from the thread pointer (`offset_of!`).
    const OFFSET: usize;
}

mod sealed {
    pub trait Sealed {}
}

/// The length of the array field a projection names (for `field!`'s index check).
const fn words<const N: usize>(_: fn(&ThreadBlock) -> &[AtomicUsize; N]) -> usize {
    N
}

/// A marker for the `AtomicUsize` field `$name`, or for word `$i` of the `AtomicUsize` array
/// field `$name`. The checks are compile-time: the projection does not type-check unless the
/// field (element) is an `AtomicUsize`, an index past the array fails an assertion, and the
/// assertions keep the load one aligned 8-byte `mov` inside the block.
macro_rules! field {
    ($(#[$doc:meta])* $marker:ident = $name:ident[$i:expr]) => {
        field!(@impl $(#[$doc])* $marker, core::mem::offset_of!(ThreadBlock, $name).wrapping_add(($i).wrapping_mul(8)));
        const _: () = assert!($i < words(|b| &b.$name));
    };
    ($(#[$doc:meta])* $marker:ident = $name:ident) => {
        field!(@impl $(#[$doc])* $marker, core::mem::offset_of!(ThreadBlock, $name));
        const _: fn(&ThreadBlock) -> &AtomicUsize = |b| &b.$name;
    };
    (@impl $(#[$doc:meta])* $marker:ident, $offset:expr) => {
        $(#[$doc])*
        pub enum $marker {}
        impl sealed::Sealed for $marker {}
        impl Field for $marker {
            const OFFSET: usize = $offset;
        }
        const _: () = {
            assert!(size_of::<AtomicUsize>() == 8 && align_of::<AtomicUsize>() == 8);
            assert!(<$marker as Field>::OFFSET % 8 == 0);
            assert!(<$marker as Field>::OFFSET + 8 <= niji_rt::tls::BLOCK_SIZE);
        };
    };
}

field! {
    /// `ThreadBlock::dtv`: the dynamic thread vector `ld.so` built (D-27.20).
    Dtv = dtv
}

field! {
    /// `ThreadBlock::locale`: the thread's `uselocale` choice (D-7.8).
    Locale = locale
}

field! {
    /// `ThreadBlock::ctype_b`: the current class table at character 0 (D-5.5).
    CtypeB = ctype_b
}

field! {
    /// `ThreadBlock::ctype_toupper`: the current `toupper` table at character 0 (D-5.5).
    CtypeToupper = ctype_toupper
}

field! {
    /// `ThreadBlock::ctype_tolower`: the current `tolower` table at character 0 (D-5.5).
    CtypeTolower = ctype_tolower
}

field! {
    /// `ThreadBlock::cache[CACHE_TZ_PERIOD]`: word 0 of the thread's `localtime` period (P7).
    TzPeriod0 = cache[niji_rt::tls::CACHE_TZ_PERIOD]
}

field! {
    /// `ThreadBlock::cache[CACHE_TZ_PERIOD + 1]`: word 1 of the thread's `localtime` period.
    TzPeriod1 = cache[niji_rt::tls::CACHE_TZ_PERIOD.wrapping_add(1)]
}

field! {
    /// `ThreadBlock::cache[CACHE_TZ_PERIOD + 2]`: word 2 of the thread's `localtime` period.
    TzPeriod2 = cache[niji_rt::tls::CACHE_TZ_PERIOD.wrapping_add(2)]
}

field! {
    /// `ThreadBlock::tcb`: the block's own address, the thread pointer (`%fs:0`).
    Tcb = tcb
}

field! {
    /// `ThreadBlock::pointer_guard`: the process's pointer-mangling secret (the same in every
    /// thread), which also seals stream records to their `FILE` (D-12.19).
    PointerGuard = pointer_guard
}

field! {
    /// `ThreadBlock::view`: the current locale view (D-7.13).
    View = view
}

field! {
    /// `ThreadBlock::wclass`: the current view's class-word table (D-5.11).
    WClass = wclass
}

field! {
    /// `ThreadBlock::heap_cache`: the address of the thread's heap cache, 0 for none yet (D-3.11).
    HeapCache = heap_cache
}

/// The calling thread's `F` field: `current().<field>.load(Relaxed)` as one `%fs`-relative
/// load, without the call to the thread-pointer primitive. A `field!` marker's offset is an
/// `AtomicUsize` field's, 8-aligned (an aligned 8-byte load: exactly that field's atomic load);
/// a [`Field32`] word's is a 4-aligned `AtomicU32` field's, its 8 bytes inside the block and
/// inside one 64-byte line (assertions at `Field32`), and [`read32`] keeps the low 4 bytes (the
/// field, read whole) and discards the neighbour's.
#[inline]
pub fn read<F: Field>() -> usize {
    let v: usize;
    // UNSAFE(tb-field): Rust has no safe way to address `%fs` (plan S2).
    #[allow(unsafe_code)]
    // UNSAFE(tb-field) SAFETY: `%fs` names the calling thread's block, at least `BLOCK_SIZE` bytes,
    // live while the thread runs (module documentation). `F::OFFSET`'s 8 bytes are inside the
    // block and one cache line (`field!`; `Field32` words: see `read`'s documentation), so the
    // `mov` is one load that never splits: a `Relaxed` atomic load. No write, stack, flags.
    unsafe {
        core::arch::asm!("mov {v}, qword ptr fs:[{off}]", v = lateout(reg) v, off = const F::OFFSET, options(nostack, preserves_flags, readonly)); // ARCH(x86_64): %fs-relative thread-block load; aarch64 reads TPIDR_EL0 (A-4)
    }
    v
}

/// An `AtomicU32` field of the calling thread's block that [`read32`] reads (as [`Field`];
/// sealed, markers below only). `Word` is a [`Field`] marker for the 8 bytes starting at the
/// field (the field in the low 4, `SHIFT` = 0; the bytes stay inside the block and inside one
/// cache line): [`read32`] is that word's one `%fs`-relative load (the single *tb-field* site,
/// [`read`]) truncated, so no second inline-assembly site exists and no shift is needed.
pub trait Field32: sealed::Sealed {
    /// The 8-byte word starting at the field.
    type Word: Field;
    /// The field's bit position inside `Word` (0: the low 4 bytes, little-endian).
    const SHIFT: u32;
}

/// The 8 bytes at `ThreadBlock::tid` (0x2d0; the low 4 are [`Tid`]).
pub enum TidWord {}
impl sealed::Sealed for TidWord {}
impl Field for TidWord {
    const OFFSET: usize = core::mem::offset_of!(ThreadBlock, tid);
}

/// The 8 bytes at `ThreadBlock::flags` (0x9c). There is no reader of the flags themselves: no
/// decision is taken on them (D-X.58: a foreign block holds another library's data there).
pub enum FlagsWord {}
impl sealed::Sealed for FlagsWord {}
impl Field for FlagsWord {
    const OFFSET: usize = core::mem::offset_of!(ThreadBlock, flags);
}

/// `ThreadBlock::tid`: the kernel thread ID (read without the `%fs:0` chain).
pub enum Tid {}
impl sealed::Sealed for Tid {}
impl Field32 for Tid {
    type Word = TidWord;
    const SHIFT: u32 = 0;
}

// The words' layout: each `Field32` a 4-aligned `AtomicU32` at the start of its word (`SHIFT`
// 0), the word's 8 bytes inside the block and inside one 64-byte line of the 64-aligned block.
const _: () = {
    let _: fn(&ThreadBlock) -> &AtomicU32 = |b| &b.tid;
    let _: fn(&ThreadBlock) -> &AtomicU32 = |b| &b.flags;
    assert!(size_of::<AtomicU32>() == 4 && align_of::<AtomicU32>() == 4);
    assert!(align_of::<ThreadBlock>().is_multiple_of(64));
    assert!(<TidWord as Field>::OFFSET % 4 == 0 && <TidWord as Field>::OFFSET % 64 + 8 <= 64);
    assert!(<FlagsWord as Field>::OFFSET % 4 == 0 && <FlagsWord as Field>::OFFSET % 64 + 8 <= 64);
    assert!(<TidWord as Field>::OFFSET + 8 <= niji_rt::tls::BLOCK_SIZE);
    assert!(<FlagsWord as Field>::OFFSET + 8 <= niji_rt::tls::BLOCK_SIZE);
    assert!(<Tid as Field32>::SHIFT == 0);
};

/// The calling thread's `F` field: `current().<field>.load(Relaxed)` as one `%fs`-relative
/// load of the word starting at it (no dependent load of the thread pointer first).
#[inline]
pub fn read32<F: Field32>() -> u32 {
    // The field is the word's `SHIFT`..`SHIFT + 32` bits; the mask makes the conversion
    // infallible, so it folds to the shift (no branch).
    u32::try_from((read::<F::Word>() >> F::SHIFT) & 0xffff_ffff).unwrap_or(0)
}

/// The thread block at `tp` for lifetime `'a`.
///
/// # Safety
/// `tp` is the 64-aligned thread pointer of a thread block (at least `BLOCK_SIZE` bytes) that
/// stays mapped and valid for `'a`.
// UNSAFE(slice): the thread block becomes a reference.
#[allow(unsafe_code)]
pub(crate) unsafe fn at<'a>(tp: usize) -> &'a ThreadBlock {
    // UNSAFE(slice): see the function's contract; every field is atomic, so shared references
    // from several places (and the thread's own `%fs`-relative accesses) are sound.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract; the block is 64-aligned and live for `'a`.
    unsafe {
        &*core::ptr::with_exposed_provenance::<ThreadBlock>(tp)
    }
}

/// The initial thread's TID word, for `set_tid_address(2)` during startup (`runtime.rs`).
///
/// # Safety
/// Must be called only on the initial thread, whose `ThreadBlock` is mapped once at startup and
/// never unmapped or recycled for the lifetime of the process.
#[cfg(feature = "runtime")]
// UNSAFE(slice): returns a `'static` reference to the initial thread's immortal TID word.
#[allow(unsafe_code)]
pub(crate) unsafe fn initial_tid() -> &'static AtomicU32 {
    // UNSAFE(slice): the initial thread's own block lives for the rest of the process.
    #[allow(unsafe_code)]
    // SAFETY: caller guarantees this is the initial thread; its ThreadBlock is never unmapped or recycled.
    let b = unsafe { at(tp()) };
    &b.tid
}

/// Run `f` with a scoped borrow of the calling thread's block (non-main thread blocks are
/// recycled after thread exit, so no `&'static ThreadBlock` is exposed).
#[inline(always)]
pub fn with_current<R>(f: impl FnOnce(&ThreadBlock) -> R) -> R {
    // UNSAFE(slice): the calling thread's own block, bounded to `f`.
    #[allow(unsafe_code)]
    // SAFETY: the calling thread is running for the entire duration of `f`.
    let b = unsafe { at(tp()) };
    f(b)
}

/// The calling thread's block, bounded to `_scope`.
pub(crate) fn current_in<'a>(_scope: &'a crate::conv::Scope<'_>) -> &'a ThreadBlock {
    // UNSAFE(slice): the calling thread's own block, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: the calling thread stays alive for the lifetime of `_scope`.
    unsafe {
        at(tp())
    }
}

/// The calling thread's block, scoped to [`crate::heap::KernelPages`] (`Pages::cache_slot`).
pub(crate) fn current_for_pages<'a>(_scope: &'a crate::heap::KernelPages<'_>) -> &'a ThreadBlock {
    // UNSAFE(slice): the calling thread's own block, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: the calling thread stays alive for the lifetime of `_scope`.
    unsafe {
        at(tp())
    }
}

/// `__errno_location()`: the address of this thread's `errno` (spec §2.1, D-2.1).
/// D-X.60: the block's word only in a process the runtime started; elsewhere 0x80 is another
/// library's word and the thread's `errno` is its registry word (stable for its life). The
/// test is in assembly (machine/tp.S), which in the products is `__errno_location` itself.
#[inline(always)]
pub fn errno_location() -> *mut c_int {
    crate::ffi::niji_machine_errno_location()
}

/// The library's own `errno` stores and loads in the products (`crate::errno`): the same test
/// as machine/tp.S, in Rust (D-X.60). Used only inside `crate::errno`'s two out-of-line entries:
/// inlined at the library's ~1200 `errno` sites, the test and its cold call cost about 23 bytes
/// each and pushed the coreutils-shaped program's text into one more 64 KiB window (51 faults
/// against 50 on Skylake-SP). The two read the same state: [`crate::thread::owned`]'s
/// byte is stored with the one tp.S reads, in `init_initial`.
#[cfg(feature = "runtime")]
#[inline(always)]
pub(crate) fn errno_inline() -> *mut c_int {
    if crate::thread::owned() {
        core::ptr::with_exposed_provenance_mut(tp().wrapping_add(ERRNO_OFFSET))
    } else {
        crate::thread::foreign_errno()
    }
}

/// Store `v` in the `errno` cell [`errno_location`] names (D-X.60 tests: the cell libniji's
/// own `__errno_location` gives, which a test process does not otherwise reach).
pub fn set_own_errno(v: c_int) {
    crate::conv::with_errno_cell(errno_location(), |c| c.store(v, core::sync::atomic::Ordering::Relaxed));
}

/// The value of the `errno` cell [`errno_location`] names (as [`set_own_errno`]).
pub fn own_errno() -> c_int {
    crate::conv::with_errno_cell(errno_location(), |c| c.load(core::sync::atomic::Ordering::Relaxed)).unwrap_or(0)
}

/// The descriptor at `addr` (D-22.9), bounded to `_scope`. Crate-private contract: `addr` is the
/// 64-aligned address of a live thread descriptor that stays mapped for the lifetime of `_scope`.
// UNSAFE(slice): a descriptor in the runtime's own mapping becomes a scoped reference.
#[allow(unsafe_code)]
pub(crate) fn desc_at<'a>(_scope: &'a crate::conv::Scope<'_>, addr: usize) -> &'a Thread {
    // UNSAFE(slice): see the function's contract; every field is atomic.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract, bounded to `_scope`.
    unsafe {
        &*core::ptr::with_exposed_provenance::<Thread>(addr)
    }
}

/// Run `f` on the thread descriptor at `addr`, scoping the borrow strictly to `f`.
#[inline(always)]
pub(crate) fn with_desc_at<R>(addr: usize, f: impl FnOnce(&Thread) -> R) -> R {
    crate::conv::with_scope(|scope| f(desc_at(scope, addr)))
}

/// [`desc_at`] scoped to [`crate::sync::ThreadCtx`] (`Ctx::robust`).
// UNSAFE(slice): the calling thread's descriptor becomes a scoped reference.
#[allow(unsafe_code)]
pub(crate) fn desc_for_sync<'a>(_scope: &'a crate::sync::ThreadCtx<'_>, addr: usize) -> &'a Thread {
    // UNSAFE(slice): see `desc_at`; every field is atomic.
    #[allow(unsafe_code)]
    // SAFETY: the calling thread's descriptor stays mapped for `_scope`.
    unsafe {
        &*core::ptr::with_exposed_provenance::<Thread>(addr)
    }
}

/// The rseq area at `addr`, bounded to `_scope`. Crate-private contract: `addr` is a 32-aligned
/// live rseq area registered for the calling thread, valid for the lifetime of `_scope`.
pub(crate) fn rseq_at<'a>(_scope: &'a crate::conv::Scope<'_>, addr: usize) -> &'a niji_kernel::uapi::Rseq {
    // UNSAFE(slice): the registered rseq area becomes a scoped reference (contract above).
    #[allow(unsafe_code)]
    // SAFETY: a live, 32-byte aligned area valid for `_scope`.
    unsafe {
        &*core::ptr::with_exposed_provenance::<niji_kernel::uapi::Rseq>(addr)
    }
}

/// The result slot at `addr` (`SLOT_SIZE` bytes inside a descriptor's slot area), bounded to
/// `_scope`. Crate-private contract as [`desc_at`].
// UNSAFE(slice): a thread's result slot becomes scoped atomic bytes.
#[allow(unsafe_code)]
pub(crate) fn slot_at<'a>(_scope: &'a crate::conv::Scope<'_>, addr: usize) -> &'a niji_legacy::result_slots::Buf<SLOT_SIZE> {
    // SAFETY: `Buf` is a transparent array of atomic bytes, live for `_scope`.
    unsafe { &*core::ptr::with_exposed_provenance::<niji_legacy::result_slots::Buf<SLOT_SIZE>>(addr) }
}

/// `N` bytes of result slots at `addr`, bounded to `_scope`. Crate-private contract as [`slot_at`].
// UNSAFE(slice): a thread's result slots become scoped atomic bytes.
#[allow(unsafe_code)]
pub(crate) fn area_at<'a, const N: usize>(_scope: &'a crate::conv::Scope<'_>, addr: usize) -> &'a niji_legacy::result_slots::Buf<N> {
    // SAFETY: `Buf` is a transparent array of atomic bytes (alignment 1), live for `_scope`.
    unsafe { &*core::ptr::with_exposed_provenance::<niji_legacy::result_slots::Buf<N>>(addr) }
}

/// The `SLOT_RECORDS` result slot as typed atomics (D-C0.2, D-14.12): word 0 the address of the
/// thread's result table, byte 8 the regex scratch busy flag. Every access to either location
/// goes through this view, so each is only ever accessed at one size (a word and a byte).
#[repr(C)]
pub(crate) struct RecordsSlot {
    /// The thread's result table address (0: none yet).
    pub(crate) table: AtomicUsize,
    /// The regex scratch busy flag (0 free, 1 claimed).
    pub(crate) busy: AtomicU8,
}

/// The records slot at `addr`, bounded to `_scope`, or `None` when `addr` is NULL or not word
/// aligned. Crate-private contract as [`area_at`].
// UNSAFE(slice): a thread's result slot becomes a scoped atomic word and atomic byte.
#[allow(unsafe_code)]
pub(crate) fn records_at<'a>(_scope: &'a crate::conv::Scope<'_>, addr: usize) -> Option<&'a RecordsSlot> {
    if addr == 0 || addr.checked_rem(align_of::<RecordsSlot>()) != Some(0) {
        return None;
    }
    // UNSAFE(slice): the checked slot address becomes a scoped atomic word and atomic byte.
    // SAFETY: the bytes lie in the thread's live slot area for `_scope`; non-null and aligned.
    Some(unsafe { &*core::ptr::with_exposed_provenance::<RecordsSlot>(addr) })
}

/// Run `f` on the records slot at `addr`, scoping the borrow strictly to `f`.
#[inline(always)]
pub(crate) fn with_records_at<R>(addr: usize, f: impl FnOnce(&RecordsSlot) -> R) -> Option<R> {
    crate::conv::with_scope(|scope| records_at(scope, addr).map(f))
}

/// Run `f` on `N` bytes of the calling thread's result block at `addr`, scoping the borrow
/// strictly to `f`. Crate-private contract: `addr` came from `users::block_addr` for at least `N`
/// bytes and stays live during `f`.
#[inline(always)]
// UNSAFE(slice): a thread's result block becomes scoped atomic bytes.
#[allow(unsafe_code)]
pub(crate) fn with_block_buf<const N: usize, R>(addr: usize, f: impl FnOnce(&niji_legacy::result_slots::Buf<N>) -> R) -> R {
    // SAFETY: `Buf` is a transparent array of atomic bytes (alignment 1), live during `f`.
    let b = unsafe { &*core::ptr::with_exposed_provenance::<niji_legacy::result_slots::Buf<N>>(addr) };
    f(b)
}

/// The calling thread's block table at `addr` as `N` words, bounded to `_scope`, or `None` when
/// `addr` is NULL or not word aligned. Crate-private contract: `addr` is the table `users`
/// allocated (at least `N` words), live for `_scope`.
// UNSAFE(slice): a thread's block table becomes scoped atomic words.
#[allow(unsafe_code)]
pub(crate) fn table_words<'a, const N: usize>(_scope: &'a crate::conv::Scope<'_>, addr: usize) -> Option<&'a niji_legacy::result_slots::Words<N>> {
    if addr == 0 || addr.checked_rem(align_of::<niji_legacy::result_slots::Words<N>>()) != Some(0) {
        return None;
    }
    // UNSAFE(slice): the checked table address becomes scoped atomic words.
    // SAFETY: `Words` is a transparent array of atomic words; non-null, aligned, live for `_scope`.
    Some(unsafe { &*core::ptr::with_exposed_provenance::<niji_legacy::result_slots::Words<N>>(addr) })
}

/// Run `f` on the calling thread's block table at `addr`, scoping the borrow strictly to `f`.
#[inline(always)]
pub(crate) fn with_table_words<const N: usize, R>(addr: usize, f: impl FnOnce(&niji_legacy::result_slots::Words<N>) -> R) -> Option<R> {
    crate::conv::with_scope(|scope| table_words::<N>(scope, addr).map(f))
}

/// A selected time zone (D-23.6). Crate-private contract: `addr` is an address
/// `niji_legacy::time_compat` recorded for an entry it leaked; such values are never freed or
/// modified. Always inlined, as `zone::Glue::entry_at`.
#[inline(always)]
pub(crate) fn zone_entry_at(addr: usize) -> &'static niji_legacy::time_compat::Entry {
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: a leaked entry, immutable but for its atomic link, that lives for the rest of the
    // process.
    unsafe {
        &*core::ptr::with_exposed_provenance::<niji_legacy::time_compat::Entry>(addr)
    }
}

/// The key area at `addr` (`2 * KEYS` words), bounded to `_scope`. Crate-private contract as
/// [`desc_at`]: the key area a live descriptor names.
// UNSAFE(slice): a thread's key area becomes scoped atomic words.
#[allow(unsafe_code)]
pub(crate) fn keys_at<'a>(_scope: &'a crate::conv::Scope<'_>, addr: usize) -> &'a [AtomicUsize] {
    // UNSAFE(slice): see the function's contract; every access is atomic.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract, bounded to `_scope`.
    unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<AtomicUsize>(addr), KEYS.saturating_mul(2))
    }
}

/// Run `f` on the key area at `addr`, scoping the borrow strictly to `f`.
#[inline(always)]
pub(crate) fn with_keys_at<R>(addr: usize, f: impl FnOnce(&[AtomicUsize]) -> R) -> R {
    crate::conv::with_scope(|scope| f(keys_at(scope, addr)))
}

/// The `n` 32-bit words at `addr` as atomics: a C synchronisation object (`pthread_mutex_t`
/// and friends, D-22.1), viewed only through atomic operations.
///
/// # Safety
/// `addr` is 4-aligned and `n` words there are readable and writable while the result is used.
// UNSAFE(slice): a C object's words become atomics.
#[allow(unsafe_code)]
pub(crate) unsafe fn words32_at<'a>(addr: usize, n: usize) -> &'a [AtomicU32] {
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<AtomicU32>(addr), n)
    }
}

/// The `n` 64-bit words at `addr` as atomics (thread-runtime memory and C objects).
///
/// # Safety
/// `addr` is 8-aligned and `n` words there are readable and writable while the result is used.
// UNSAFE(slice): memory becomes atomic words.
#[allow(unsafe_code)]
pub(crate) unsafe fn words64_at<'a>(addr: usize, n: usize) -> &'a [AtomicUsize] {
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<AtomicUsize>(addr), n)
    }
}

/// The thread block of a thread the runtime lists, bounded to `_scope`. Crate-private contract:
/// `tp` is the thread pointer of a descriptor in the list whose mapping stays live for `_scope`.
pub(crate) fn listed<'a>(_scope: &'a crate::conv::Scope<'_>, tp: usize) -> &'a ThreadBlock {
    // UNSAFE(slice): the contract above, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: a listed thread's block stays live for `_scope`.
    unsafe {
        at(tp)
    }
}

/// Run `f` on a listed thread's block, scoping the borrow strictly to `f`.
#[inline(always)]
pub(crate) fn with_listed<R>(tp: usize, f: impl FnOnce(&ThreadBlock) -> R) -> R {
    crate::conv::with_scope(|scope| f(listed(scope, tp)))
}

/// The thread block of a thread being created, bounded to `_scope`. Crate-private contract: `tp`
/// lies in the creator's fresh or reused mapping with `BLOCK_SIZE` bytes, 64-aligned.
pub(crate) fn fresh<'a>(_scope: &'a crate::conv::Scope<'_>, tp: usize) -> &'a ThreadBlock {
    // UNSAFE(slice): the contract above, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: the creator's own mapping, laid out by `niji_rt::thread::Layout`, valid for `_scope`.
    unsafe {
        at(tp)
    }
}

/// A chunk of the foreign-thread registry (D-X.58). Crate-private contract: `addr` is an
/// anonymous mapping of at least `size_of::<ShadowChunk>()` bytes that `thread::shadow_entry`
/// made (zero-filled by the kernel, a valid value of every field: all atomics) and never unmaps.
// UNSAFE(slice): the registry's own mapping becomes a reference.
#[allow(unsafe_code)]
pub(crate) fn shadow_chunk_at(addr: usize) -> &'static crate::thread::ShadowChunk {
    // UNSAFE(slice): see the function's contract; every field is atomic.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract; the mapping is page-aligned (64-aligned) and permanent.
    unsafe {
        &*core::ptr::with_exposed_provenance::<crate::thread::ShadowChunk>(addr)
    }
}

/// View the static [`crate::thread::Spare`] (D-X.58) as a process-lifetime [`ThreadBlock`].
/// Taking `&'static Spare` proves the backing storage is genuinely `'static`, 64-aligned, and
/// `BLOCK_SIZE` bytes of atomics.
// UNSAFE(slice): a static of atomic words becomes a block-shaped reference.
#[allow(unsafe_code)]
pub(crate) fn spare_at(spare: &'static crate::thread::Spare) -> &'static ThreadBlock {
    const _: () = assert!(size_of::<crate::thread::Spare>() == niji_rt::tls::BLOCK_SIZE);
    const _: () = assert!(align_of::<crate::thread::Spare>() >= align_of::<ThreadBlock>());
    // UNSAFE(slice): `Spare` has identical size, compatible alignment, and all-atomic fields.
    #[allow(unsafe_code)]
    // SAFETY: `spare` is a `'static` reference to `BLOCK_SIZE` bytes of aligned atomic words.
    unsafe {
        &*core::ptr::from_ref(spare).cast::<ThreadBlock>()
    }
}

/// An interned locale's view (D-7.8, D-7.13). Crate-private contract: `addr` is an address
/// `niji_legacy::global_locale` recorded for a view it leaked (also as stored in a thread
/// block's `view` word); such values are never freed or modified.
pub(crate) fn view_at(addr: usize) -> &'static niji::locale::view::LocaleView {
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: a leaked, immutable `LocaleView` that lives for the rest of the process.
    unsafe {
        &*core::ptr::with_exposed_provenance::<niji::locale::view::LocaleView>(addr)
    }
}

/// A class-word table (D-5.11). Crate-private contract: `addr` is the address of a
/// [`ClassTable`](niji::locale::classes::ClassTable) a view's
/// [`class_table`](niji::locale::view::LocaleView::class_table) returned (as stored in a thread
/// block's `wclass` word): a static, never freed or moved.
#[inline(always)]
pub(crate) fn class_table_at(addr: usize) -> &'static niji::locale::classes::ClassTable {
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: a `ClassTable` in a static that lives for the rest of the process; it is only
    // read and written through atomics.
    unsafe {
        &*core::ptr::with_exposed_provenance::<niji::locale::classes::ClassTable>(addr)
    }
}

/// A view's `nl_langinfo` answer table. Crate-private contract: `p` is
/// what [`LocaleView::answers`](niji::locale::view::LocaleView::answers) returned: the static
/// `NO_ANSWERS` or a table the view leaked and published whole (Release/Acquire), never freed
/// or modified.
#[inline]
pub(crate) fn answers_at(p: *const niji::locale::view::Answers) -> &'static niji::locale::view::Answers {
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: a static, or a leaked, immutable `Answers` that lives for the rest of the process.
    unsafe {
        &*p
    }
}

/// A spill chunk of the locale tables (`niji_legacy::global_locale`). Crate-private contract:
/// `addr` and `len` are an address and length `global_locale` recorded for a chunk it leaked;
/// chunks are never freed or moved.
pub(crate) fn locale_slots_at(addr: usize, len: usize) -> &'static [niji_legacy::global_locale::Slot] {
    // UNSAFE(slice): the contract above; every field of an entry is atomic, so shared access is
    // sound while the module writes entries.
    #[allow(unsafe_code)]
    // SAFETY: a leaked slice of `len` entries that lives for the rest of the process.
    unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<niji_legacy::global_locale::Slot>(addr), len)
    }
}

/// A loaded charmap (D-6.8). Crate-private contract: `addr` is an address
/// `niji_legacy::global_locale` recorded for a charmap it leaked; such values are never freed
/// or modified.
pub(crate) fn charmap_at(addr: usize) -> &'static niji::charmap::Charmap {
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: a leaked, immutable `Charmap` that lives for the rest of the process.
    unsafe {
        &*core::ptr::with_exposed_provenance::<niji::charmap::Charmap>(addr)
    }
}

/// Run `f` on the words of a live `locale_t` object (`struct __locale_struct`, 29 words),
/// scoping the borrow strictly to `f` (`freelocale` frees the block). `None` for NULL or
/// misaligned `addr`.
#[inline]
pub(crate) fn with_locale_object<R>(addr: usize, f: impl FnOnce(&[AtomicUsize]) -> R) -> Option<R> {
    if addr == 0 || !addr.is_multiple_of(8) {
        return None;
    }
    // UNSAFE(slice): a live locale object becomes scoped atomic words for `f`.
    #[allow(unsafe_code)]
    // SAFETY: a live locale object of 29 words, valid for the duration of `f`.
    let w = unsafe { words64_at(addr, LOCALE_WORDS) };
    Some(f(w))
}

/// The words of a `FILE` (§12), bounded to `_scope`. Crate-private contract: `addr` is a
/// `FILE *` a C caller passed (anything but an open stream or a standard stream is caller UB) or
/// one from the open-streams list: an 8-aligned object of `FILE_WORDS` words. Caller-opened
/// slots are freed by `fclose`, so the borrow is scoped within `_scope`.
pub(crate) fn file_words<'a>(_scope: &'a crate::conv::Scope<'_>, addr: usize) -> Option<&'a [AtomicUsize]> {
    if addr == 0 || !addr.is_multiple_of(8) {
        return None;
    }
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: a live FILE object of FILE_WORDS words for `_scope`.
    let w = unsafe { words64_at(addr, niji_legacy::stdio_compat::FILE_WORDS) };
    Some(w)
}

/// Run `f` with the words of a `FILE` at `addr`, scoping the borrow strictly to `f`.
#[inline]
pub(crate) fn with_file_words<R>(addr: usize, f: impl FnOnce(&[AtomicUsize]) -> R) -> Option<R> {
    crate::conv::with_scope(|scope| file_words(scope, addr).map(f))
}

/// [`file_words`] scoped to a [`crate::stdio::Glue`] trait receiver (`stdio_compat::Env::file_at`).
#[inline]
pub(crate) fn file_words_for_stdio<'a>(_scope: &'a crate::stdio::Glue<'_>, addr: usize) -> Option<&'a [AtomicUsize]> {
    if addr == 0 || !addr.is_multiple_of(8) {
        return None;
    }
    // UNSAFE(slice): the contract of `file_words`, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: a live FILE object of FILE_WORDS words for `_scope`.
    let w = unsafe { words64_at(addr, niji_legacy::stdio_compat::FILE_WORDS) };
    Some(w)
}

/// [`file_words`] with no null or alignment test, for the `getc`/`putc` front paths, bounded to
/// `_scope`. Contract: `addr` is a `FILE *` the caller holds, as [`file_words`] requires; a null
/// or misaligned pointer is the caller's undefined behaviour and faults on the first window load.
#[inline(always)]
pub(crate) fn file_words_trusted<'a>(_scope: &'a crate::conv::Scope<'_>, addr: usize) -> &'a [AtomicUsize] {
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: a live FILE object of FILE_WORDS words for `_scope`.
    unsafe {
        words64_at(addr, niji_legacy::stdio_compat::FILE_WORDS)
    }
}

/// [`file_words_trusted`] scoped to a [`crate::stdio::Glue`] receiver.
#[inline(always)]
pub(crate) fn file_words_trusted_for_stdio<'a>(_scope: &'a crate::stdio::Glue<'_>, addr: usize) -> &'a [AtomicUsize] {
    // UNSAFE(slice): the contract of `file_words_trusted`, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: a live FILE object of FILE_WORDS words for `_scope`.
    unsafe {
        words64_at(addr, niji_legacy::stdio_compat::FILE_WORDS)
    }
}

/// Run `f` with [`file_words_trusted`], scoping the borrow strictly to `f`.
#[inline]
pub(crate) fn with_file_words_trusted<R>(addr: usize, f: impl FnOnce(&[AtomicUsize]) -> R) -> R {
    crate::conv::with_scope(|scope| f(file_words_trusted(scope, addr)))
}

/// A stream's lock. Crate-private contract: `addr` is a `_lock` word `crate::stdio` stored in a
/// live slot (or a standard stream's slot), kept alive for the lifetime of `_scope`.
pub(crate) fn stream_lock_at<'a>(_scope: &'a crate::stdio::Glue<'_>, addr: usize) -> &'a niji_legacy::stdio_compat::StreamLock {
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: a live StreamLock for the lifetime of `_scope`; shared access only.
    unsafe {
        &*core::ptr::with_exposed_provenance::<niji_legacy::stdio_compat::StreamLock>(addr)
    }
}

/// A stream slot's active-callback use counter. Crate-private contract: `addr` is the 4-aligned
/// address of `Slot::use_state` in a live stream slot, kept alive for the lifetime of `_scope`.
pub(crate) fn slot_use_state<'a>(_scope: &'a crate::stdio::Glue<'_>, addr: usize) -> Option<&'a AtomicU32> {
    if addr == 0 || !addr.is_multiple_of(4) {
        return None;
    }
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: a live, 4-aligned `AtomicU32` inside an open or pinned stream slot.
    let w = unsafe { words32_at(addr, 1) };
    w.first()
}

/// Run `f` with exclusive access to a stream's record, scoping the `&mut Ext` borrow strictly
/// to `f` (never `'static`). Crate-private contract: `addr` is an `_codecvt` word `crate::stdio`
/// stored in a live slot, and the caller holds that stream's lock (or the C caller does for
/// `_unlocked` forms) with no other live reference to the record (cookie callbacks run on a
/// stack-local copy, never holding this reference).
#[inline(always)]
pub(crate) fn with_stream_ext<R>(addr: usize, f: impl FnOnce(&mut niji_legacy::stdio_compat::Ext) -> R) -> R {
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: a live stream slot's Ext, accessed exclusively for the duration of `f`.
    let ext = unsafe { &mut *core::ptr::with_exposed_provenance_mut::<niji_legacy::stdio_compat::Ext>(addr) };
    f(ext)
}

/// Shared read-only view of a live stream's `Ext` record, bounded to `_scope`, for the
/// closure-free `put_front_ext` leaf path.
#[inline(always)]
pub(crate) fn stream_ext_ref<'a>(_scope: &'a crate::stdio::Glue<'_>, addr: usize) -> &'a niji_legacy::stdio_compat::Ext {
    // UNSAFE(slice): as `with_stream_ext`, read-only and bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: a live stream slot's Ext, read-only for the duration of `_scope`.
    unsafe { &*core::ptr::with_exposed_provenance::<niji_legacy::stdio_compat::Ext>(addr) }
}

/// Run `f` with exclusive access to a leaked value at `addr`, scoping the `&mut T` strictly to `f`.
/// Crate-private contract: `addr` is a leaked `T` guarded by its lock for the duration of `f`.
#[inline(always)]
pub(crate) fn with_leaked_at<T, R>(addr: usize, f: impl FnOnce(&mut T) -> R) -> R {
    // UNSAFE(slice): the contract above, bounded to `f`.
    #[allow(unsafe_code)]
    // SAFETY: a leaked `T`, accessed exclusively for the duration of `f`.
    let r = unsafe { &mut *core::ptr::with_exposed_provenance_mut::<T>(addr) };
    f(r)
}

/// Read-only view of memory a stream owns or a caller gave it (a buffer, an `fmemopen` buffer,
/// a growing buffer). Crate-private contract: `len` bytes at `addr` stay valid and unchanged for
/// the lifetime of `_scope`.
pub(crate) fn stream_bytes_read<'a>(_scope: &'a crate::stdio::Glue<'_>, addr: usize, len: usize) -> &'a [u8] {
    if len == 0 || addr == 0 || isize::try_from(len).is_err() {
        return &[];
    }
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: `addr..addr + len` is valid, readable stream memory for `_scope`.
    unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<u8>(addr), len)
    }
}

/// Run `f` with exclusive writable access to `len` bytes of stream memory at `addr` (a buffer,
/// an `fmemopen` buffer, a growing buffer), scoping the `&mut [u8]` borrow strictly to `f`.
/// Crate-private contract: `len` bytes at `addr` stay valid, writable, and unaliased for `f`.
#[inline]
pub(crate) fn with_stream_bytes<R>(addr: usize, len: usize, f: impl FnOnce(&mut [u8]) -> R) -> R {
    let s = if len == 0 || addr == 0 || isize::try_from(len).is_err() {
        &mut []
    } else {
        // UNSAFE(slice): the contract above.
        #[allow(unsafe_code)]
        // SAFETY: `addr..addr + len` is valid, writable stream memory with no aliasing borrow for `f`.
        unsafe { core::slice::from_raw_parts_mut(core::ptr::with_exposed_provenance_mut::<u8>(addr), len) }
    };
    f(s)
}

/// Exclusive writable subslice `[addr + at, addr + at + n)` of a `len`-byte stream buffer,
/// bounded to `_scope`, for the closure-free `fwrite`/`fputs` front leaf. Checking `n` directly
/// lets LLVM fold `n <= isize::MAX` and `n != 0` from the bounded slice length and keeps the
/// fast path completely frameless (no callee-saved spills) without bloating `printf`.
#[inline(always)]
pub(crate) fn stream_subslice_mut_front<'a>(
    _scope: &'a mut crate::stdio::Glue<'_>,
    addr: usize,
    len: usize,
    at: usize,
    n: usize,
) -> Option<&'a mut [u8]> {
    if addr == 0 || n == 0 || isize::try_from(n).is_err() {
        return None;
    }
    let rem = len.checked_sub(at)?;
    if n > rem {
        return None;
    }
    // UNSAFE(slice): as `with_stream_bytes`, exclusively bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: `addr..addr + len` is valid, writable stream memory; `at <= len` and `0 < n <= len - at`
    // place `[addr + at, addr + at + n)` strictly within it with `n <= isize::MAX` and no alias for `_scope`.
    Some(unsafe { core::slice::from_raw_parts_mut(core::ptr::with_exposed_provenance_mut::<u8>(addr.wrapping_add(at)), n) })
}

/// The byte at `_IO_read_ptr` of an open published read window (D-12.19).
/// Crate-private contract: `addr` is a `_IO_read_ptr` word below its `_IO_read_end`. The library
/// publishes such a window only over its own stream buffer (`stdio_compat::store` and `refill`
/// bound both words by the buffer when it is filled, after the seal, bounds and orientation
/// checks); a program that rewrites the window words of its own `FILE` names its own memory, as
/// header-inline `getc` reads it.
#[inline(always)]
pub(crate) fn window_byte(addr: usize) -> u8 {
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: the contract above: one readable byte at `addr`.
    unsafe {
        core::ptr::with_exposed_provenance::<u8>(addr).read()
    }
}

/// Store `b` at `_IO_write_ptr` of an open published write window (D-12.19).
/// Crate-private contract: `addr` is a `_IO_write_ptr` word below its
/// `_IO_write_end`; the library opens that window only over its own stream buffer (`store`
/// bounds it by the buffer at the flush that opens it), and a program that rewrites the words
/// names its own memory, as header-inline `putc` would write it.
#[inline(always)]
pub(crate) fn window_set_byte(addr: usize, b: u8) {
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: the contract above: one writable byte at `addr`.
    unsafe {
        core::ptr::with_exposed_provenance_mut::<u8>(addr).write(b);
    }
}

/// Scoped slices over `[p, p + len)` of an open published read window and `[dst, dst + room)`
/// of a caller's `getdelim` buffer (D-12.19).
/// Crate-private contract: `[p, p + len)` is an open published read window (`0 < len <= isize::MAX`),
/// `[dst, dst + room)` is a non-NULL caller line buffer (`2 <= room <= isize::MAX`), and the
/// regions do not overlap.
#[inline(always)]
// UNSAFE(slice): views a trusted published read window and caller line buffer as scoped slices.
#[allow(unsafe_code)]
pub(crate) fn with_delim_window<R>(
    p: usize,
    len: usize,
    dst: *mut u8,
    room: usize,
    f: impl FnOnce(&[u8], &mut [u8]) -> R,
) -> R {
    // UNSAFE(slice) SAFETY: `[p, p + len)` is readable stream buffer memory from an open
    // published read window (`0 < len <= isize::MAX`), immutable for the duration of `f`.
    let src = unsafe { core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<u8>(p), len) };
    // UNSAFE(slice) SAFETY: `[dst, dst + room)` is writable caller line buffer memory
    // (`2 <= room <= isize::MAX`), distinct from the stream's internal buffer and exclusive for `f`.
    let out = unsafe { core::slice::from_raw_parts_mut(dst, room) };
    f(src, out)
}

/// A directory-stream or `fts` slot (§13.2, §13.3), bounded to `_scope`. Crate-private contract:
/// `addr` is a non-NULL slot address `crate::dirtree` leaked. Shared access only.
pub(crate) fn dir_slot_at<'a, T>(_scope: &'a crate::conv::Scope<'_>, addr: usize) -> Option<&'a T> {
    if addr == 0 || addr.checked_rem(align_of::<T>()) != Some(0) {
        return None;
    }
    // UNSAFE(slice): the contract above, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: a live slot valid for `_scope`; shared access only.
    unsafe {
        Some(&*core::ptr::with_exposed_provenance::<T>(addr))
    }
}

/// Run `f` with exclusive access to a directory or `fts` slot's state, scoping `&mut T` strictly
/// to `f` (never `&'static mut`). Crate-private contract: the caller holds the slot's lock.
#[inline(always)]
pub(crate) fn with_dir_state<T, R>(addr: usize, f: impl FnOnce(&mut T) -> R) -> R {
    // UNSAFE(slice): the contract above, bounded to `f`.
    #[allow(unsafe_code)]
    // SAFETY: a live state value accessed exclusively under its slot's lock for `f`.
    let st = unsafe { &mut *core::ptr::with_exposed_provenance_mut::<T>(addr) };
    f(st)
}

/// An `FTSENT` block `crate::dirtree` allocated, bounded exclusively to `_scope`. Crate-private
/// contract: `len` bytes at `addr` belong to a live block owned by the locked `FTS` stream.
pub(crate) fn walk_block<'a>(_scope: &'a mut crate::dirtree::Blocks<'_>, addr: usize, len: usize) -> &'a mut [u8] {
    if addr == 0 || isize::try_from(len).is_err() {
        return &mut [];
    }
    // UNSAFE(slice): the contract above, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: `addr..addr + len` is a live exclusive block for the lifetime of `_scope`.
    unsafe {
        crate::conv::bytes_at_mut(addr, len)
    }
}

/// Copy `len` bytes between two `FTSENT` blocks (`from = (base, off)`, `to = (base, off)`) without
/// forming aliasing mutable references.
pub(crate) fn copy_walk_block(from: (usize, usize), to: (usize, usize), len: usize) {
    if from.0 == 0 || to.0 == 0 || len == 0 {
        return;
    }
    let (Some(src), Some(dst)) = (from.0.checked_add(from.1), to.0.checked_add(to.1)) else {
        return;
    };
    // UNSAFE(slice): copying between live `FTSENT` blocks via `copy_at` (overlap-safe).
    #[allow(unsafe_code)]
    // SAFETY: `FtsMem::copy`'s contract guarantees `len` readable bytes at `src` and writable bytes at `dst`.
    unsafe {
        crate::conv::copy_at(src, dst, len);
    }
}

/// A C variable of one word, bounded to `_scope`, or `None` when NULL or misaligned.
pub(crate) fn c_word<'a>(_scope: &'a crate::conv::Scope<'_>, addr: usize) -> Option<&'a AtomicUsize> {
    if addr == 0 || !addr.is_multiple_of(8) {
        return None;
    }
    // UNSAFE(slice): the contract above, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: a live, aligned word of the caller's, valid for `_scope`.
    unsafe { words64_at(addr, 1) }.first()
}

/// Run `f` on a C word variable at `addr`, scoping the borrow strictly to `f`.
#[inline(always)]
pub(crate) fn with_c_word<R>(addr: usize, f: impl FnOnce(&AtomicUsize) -> R) -> Option<R> {
    crate::conv::with_scope(|scope| c_word(scope, addr).map(f))
}

/// Run `f` on a C `int` variable at `addr`, scoping the borrow strictly to `f`. `None` for NULL
/// or misaligned `addr`.
#[inline]
pub(crate) fn with_c_int<R>(addr: usize, f: impl FnOnce(&AtomicU32) -> R) -> Option<R> {
    if addr == 0 || !addr.is_multiple_of(4) {
        return None;
    }
    // UNSAFE(slice): a live, aligned `int` of the caller's, bounded to `f`.
    #[allow(unsafe_code)]
    // SAFETY: a live, aligned `int` of the caller's, valid for `f`.
    let w = unsafe { words32_at(addr, 1) };
    w.first().map(f)
}

/// Run `f` on the words of a live `iconv_t` descriptor, scoping the borrow strictly to `f`
/// (`iconv_close` frees the block). `None` for NULL, `-1`, or misaligned `addr`.
#[inline]
pub(crate) fn with_iconv_object<R>(addr: usize, f: impl FnOnce(&[AtomicUsize]) -> R) -> Option<R> {
    if addr == 0 || addr == usize::MAX || !addr.is_multiple_of(8) {
        return None;
    }
    // UNSAFE(slice): a live descriptor becomes scoped atomic words for `f`.
    #[allow(unsafe_code)]
    // SAFETY: a live descriptor of `ICONV_WORDS` words, valid for `f`.
    let w = unsafe { words64_at(addr, ICONV_WORDS) };
    Some(f(w))
}

/// The words of an `iconv_t` descriptor: a tag, then `niji::iconv::Conv::to_words`.
pub(crate) const ICONV_WORDS: usize = 7;

/// The words in `struct __locale_struct` (13 + 3 + 13).
pub(crate) const LOCALE_WORDS: usize = 29;

/// Maximum number of 8-byte words whose byte size fits in `isize::MAX`.
const MAX_WORDS64: usize = usize::MAX >> 4;
const _: () = assert!(size_of::<AtomicUsize>() == 8);

/// The `n` 64-bit atomic words at `addr` owned by the runtime or heap, bounded to `_scope`.
/// Returns empty for NULL, misaligned, or oversized `n`.
pub(crate) fn words64<'a>(_scope: &'a crate::conv::Scope<'_>, addr: usize, n: usize) -> &'a [AtomicUsize] {
    if n == 0 || addr == 0 || !addr.is_multiple_of(8) || n > MAX_WORDS64 {
        return &[];
    }
    // UNSAFE(slice): the library's own live memory, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: an 8-aligned live allocation of `n` words for the lifetime of `_scope`.
    unsafe {
        words64_at(addr, n)
    }
}

/// Run `f` on `n` 64-bit atomic words at `addr`, scoping the borrow strictly to `f`.
#[inline]
pub(crate) fn with_words64<R>(addr: usize, n: usize, f: impl FnOnce(&[AtomicUsize]) -> R) -> R {
    crate::conv::with_scope(|scope| f(words64(scope, addr, n)))
}

/// [`words64`] scoped to [`crate::heap::BlockMem`] (`Mem::words`).
pub(crate) fn words64_for_mem<'a>(_scope: &'a crate::heap::BlockMem<'_>, addr: usize, n: usize) -> &'a [AtomicUsize] {
    if n == 0 || addr == 0 || !addr.is_multiple_of(8) || n > MAX_WORDS64 {
        return &[];
    }
    // UNSAFE(slice): heap debug metadata words, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: live 8-aligned metadata words for the lifetime of `_scope`.
    unsafe {
        words64_at(addr, n)
    }
}

/// [`words64`] scoped to [`crate::sync::ThreadCtx`] (`Ctx::links`).
pub(crate) fn words64_for_sync<'a>(_scope: &'a crate::sync::ThreadCtx<'_>, addr: usize, n: usize) -> &'a [AtomicUsize] {
    if n == 0 || addr == 0 || !addr.is_multiple_of(8) || n > MAX_WORDS64 {
        return &[];
    }
    // UNSAFE(slice): robust-list entry links, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: live 8-aligned atomic link words for the lifetime of `_scope`.
    unsafe {
        words64_at(addr, n)
    }
}

/// [`words64`] scoped to [`crate::catalog::Catalogs`] (`intl::Host::words_at`).
pub(crate) fn words64_for_catalog<'a>(_scope: &'a crate::catalog::Catalogs<'_>, addr: usize, n: usize) -> &'a [AtomicUsize] {
    if n == 0 || addr == 0 || !addr.is_multiple_of(8) || n > MAX_WORDS64 {
        return &[];
    }
    // UNSAFE(slice): catalog record words, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: live 8-aligned atomic record words for the lifetime of `_scope`.
    unsafe {
        words64_at(addr, n)
    }
}

/// Process-lifetime immortal 64-bit atomic words at `addr`: strictly for grow-only / never-freed
/// atomic pools and leaked tables (`global_locale`, `sync::NAMED_MORE`, `fork` atfork nodes, and
/// the grow-only recycled node pools of `aio`, `mqueue`, `timer`, and `stacks`).
pub(crate) fn permanent_words64(addr: usize, n: usize) -> &'static [AtomicUsize] {
    if n == 0 || addr == 0 || !addr.is_multiple_of(8) || n > MAX_WORDS64 {
        return &[];
    }
    // UNSAFE(slice): genuinely permanent leaked atomic table.
    #[allow(unsafe_code)]
    // SAFETY: caller's contract: `addr` is a leaked, never-freed 8-aligned table of `n` words.
    unsafe {
        words64_at(addr, n)
    }
}

/// `n` elements of fresh permanent memory for `T` from the never-unmapped locale arena.
/// Consuming the linear [`crate::locale::PermAlloc`] token ensures each allocation is converted
/// into `&'static mut` at most once and verifies size and alignment.
pub(crate) fn permanent_uninit_slice<T>(alloc: crate::locale::PermAlloc, n: usize) -> Option<&'static mut [core::mem::MaybeUninit<T>]> {
    let need = n.checked_mul(size_of::<T>())?;
    if isize::try_from(need).is_err() || alloc.size() < need || alloc.align() < align_of::<T>() {
        return None;
    }
    if n == 0 {
        return Some(&mut []);
    }
    if alloc.addr() & align_of::<T>().wrapping_sub(1) != 0 {
        return None;
    }
    // UNSAFE(slice): unique permanent arena slice consumed linearly from `PermAlloc`.
    #[allow(unsafe_code)]
    // SAFETY: `PermAlloc` comes exclusively from `locale::perm_place` (never-unmapped RW mapping,
    // handed out once), consumed by value so no second `&mut` can be formed; size and alignment checked.
    Some(unsafe {
        core::slice::from_raw_parts_mut(core::ptr::with_exposed_provenance_mut::<core::mem::MaybeUninit<T>>(alloc.addr()), n)
    })
}

/// Fresh permanent memory for one `T` from the never-unmapped locale arena, consuming the linear
/// [`crate::locale::PermAlloc`] token once.
pub(crate) fn permanent_uninit<T>(alloc: crate::locale::PermAlloc) -> Option<&'static mut core::mem::MaybeUninit<T>> {
    if alloc.size() < size_of::<T>() || alloc.align() < align_of::<T>() {
        return None;
    }
    if alloc.addr() & align_of::<T>().wrapping_sub(1) != 0 {
        return None;
    }
    // UNSAFE(slice): unique permanent arena slot consumed linearly from `PermAlloc`.
    #[allow(unsafe_code)]
    // SAFETY: as `permanent_uninit_slice` for one `T`.
    Some(unsafe {
        &mut *core::ptr::with_exposed_provenance_mut::<core::mem::MaybeUninit<T>>(alloc.addr())
    })
}

/// `fresh` as `T`s once every element is written, preserving the input lifetime `'a`.
/// Crate-private contract: the caller wrote each element of `fresh`.
pub(crate) fn filled<T>(fresh: &mut [core::mem::MaybeUninit<T>]) -> &mut [T] {
    let (p, n) = (fresh.as_mut_ptr().cast::<T>(), fresh.len());
    // UNSAFE(slice): the contract above, preserving `'a`.
    #[allow(unsafe_code)]
    // SAFETY: the same `n` elements, all initialised; `fresh` was moved in, so this is the only
    // reference to them for `'a`.
    unsafe {
        core::slice::from_raw_parts_mut(p, n)
    }
}

/// Run `f` on the `n` words of a registered cancellation cleanup buffer on the calling thread's
/// stack, scoping the borrow strictly to `f`.
#[inline(always)]
pub(crate) fn with_registered<R>(addr: usize, n: usize, f: impl FnOnce(&[AtomicUsize]) -> R) -> R {
    let w = if n == 0 || addr == 0 || !addr.is_multiple_of(8) || n > MAX_WORDS64 {
        &[]
    } else {
        // UNSAFE(slice): a registered cleanup buffer lives in a live stack frame during `f`.
        #[allow(unsafe_code)]
        // SAFETY: the caller's contract: `addr` is registered and live for `f`.
        unsafe { words64_at(addr, n) }
    };
    f(w)
}

/// Run `f` on the 32-bit atomic word at `addr` (a live `pthread_once_t` during its cleanup),
/// scoping the borrow strictly to `f`. `None` for NULL or misaligned `addr`.
#[inline]
pub(crate) fn with_words32_of<R>(addr: usize, f: impl FnOnce(&AtomicU32) -> R) -> Option<R> {
    if addr == 0 || !addr.is_multiple_of(4) {
        return None;
    }
    // UNSAFE(slice): a live once object becomes a scoped atomic word for `f`.
    #[allow(unsafe_code)]
    // SAFETY: a live once object valid during `f`.
    let w = unsafe { words32_at(addr, 1) };
    w.first().map(f)
}

/// Run `f` on the saved program counter (`uc_mcontext.gregs[REG_RIP]`, offset 168) of a signal
/// frame's `ucontext_t`, scoping the borrow strictly to `f`. `None` for NULL or misaligned `ctx`.
#[inline]
pub(crate) fn with_saved_pc<R>(ctx: usize, f: impl FnOnce(&AtomicUsize) -> R) -> Option<R> {
    if ctx == 0 || !ctx.is_multiple_of(8) {
        return None;
    }
    let pc = ctx.checked_add(168)?;
    // UNSAFE(slice): the kernel's signal frame on this thread's stack, valid during the handler.
    #[allow(unsafe_code)]
    // SAFETY: the kernel's signal frame, live for `f`.
    let w = unsafe { words64_at(pc, 1) };
    w.first().map(f)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions)]
mod tests {
    use core::mem::MaybeUninit;
    use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

    use super::*;

    #[test]
    fn bounded_tb_helpers_enforce_null_alignment_and_size() {
        // Clauses: no spec clause (bounded-lifetime thread/object view helpers in `tb`).

        // `with_c_word`: null and misaligned rejected; aligned atomic word updated.
        let word = AtomicUsize::new(11);
        let wa = core::ptr::from_ref(&word).expose_provenance();
        assert!(with_c_word(0, |_| ()).is_none());
        assert!(with_c_word(wa.wrapping_add(1), |_| ()).is_none());
        with_c_word(wa, |w| w.store(42, Relaxed)).unwrap();
        assert_eq!(word.load(Relaxed), 42);

        // `with_c_int` & `with_words32_of`: null and misaligned rejected; aligned updated.
        let iword = AtomicU32::new(3);
        let ia = core::ptr::from_ref(&iword).expose_provenance();
        assert!(with_c_int(0, |_| ()).is_none());
        assert!(with_c_int(ia.wrapping_add(1), |_| ()).is_none());
        with_c_int(ia, |w| w.store(77, Relaxed)).unwrap();
        assert_eq!(iword.load(Relaxed), 77);
        assert!(with_words32_of(0, |_| ()).is_none());
        assert!(with_words32_of(ia.wrapping_add(2), |_| ()).is_none());
        assert_eq!(with_words32_of(ia, |w| w.load(Relaxed)), Some(77));

        // `with_saved_pc`: offset 168 (word index 21), null/misaligned rejected.
        let uctx: [AtomicUsize; 24] = core::array::from_fn(|i| AtomicUsize::new(i * 100));
        let ua = uctx.as_ptr().expose_provenance();
        assert!(with_saved_pc(0, |_| ()).is_none());
        assert!(with_saved_pc(ua.wrapping_add(4), |_| ()).is_none());
        assert!(with_saved_pc(usize::MAX & !7, |_| ()).is_none());
        assert_eq!(with_saved_pc(ua, |pc| pc.load(Relaxed)), Some(2100));

        // `with_locale_object` & `with_iconv_object`: null, sentinel, and misaligned rejected.
        let loc_buf: [AtomicUsize; LOCALE_WORDS] = core::array::from_fn(AtomicUsize::new);
        let la = loc_buf.as_ptr().expose_provenance();
        assert!(with_locale_object(0, |_| ()).is_none());
        assert!(with_locale_object(la.wrapping_add(1), |_| ()).is_none());
        assert_eq!(with_locale_object(la, |w| w[LOCALE_WORDS - 1].load(Relaxed)), Some(LOCALE_WORDS - 1));

        let ic_buf: [AtomicUsize; ICONV_WORDS] = core::array::from_fn(|i| AtomicUsize::new(i + 5));
        let ica = ic_buf.as_ptr().expose_provenance();
        assert!(with_iconv_object(0, |_| ()).is_none());
        assert!(with_iconv_object(usize::MAX, |_| ()).is_none());
        assert!(with_iconv_object(ica.wrapping_add(2), |_| ()).is_none());
        assert_eq!(with_iconv_object(ica, |w| w[0].load(Relaxed)), Some(5));

        // `with_words64`: null, misaligned, oversized return empty slice; aligned reads words.
        assert_eq!(with_words64(0, 2, |w| w.len()), 0);
        assert_eq!(with_words64(la.wrapping_add(4), 2, |w| w.len()), 0);
        assert_eq!(with_words64(la, usize::MAX, |w| w.len()), 0);
        assert_eq!(with_words64(la, 4, |w| w[3].load(Relaxed)), 3);

        // `filled`: preserves initialized slice values and lifetime.
        let mut raw = [MaybeUninit::<u32>::uninit(); 3];
        raw[0].write(10);
        raw[1].write(20);
        raw[2].write(30);
        let init = filled(&mut raw);
        assert_eq!(init, &[10, 20, 30]);

        // `permanent_uninit_slice` & `permanent_uninit`: reject insufficient size/align, accept valid `PermAlloc`.
        let small_slice = crate::locale::perm_place(8, 8).unwrap();
        assert!(permanent_uninit_slice::<u64>(small_slice, 2).is_none());
        let small_one = crate::locale::perm_place(4, 8).unwrap();
        assert!(permanent_uninit::<u64>(small_one).is_none());
        let ok_slice = crate::locale::perm_place(24, 8).unwrap();
        let s = permanent_uninit_slice::<u64>(ok_slice, 3).unwrap();
        s[0].write(111);
        s[1].write(222);
        s[2].write(333);
        assert_eq!(filled(s), &[111, 222, 333]);
        let ok_one = crate::locale::perm_place(8, 8).unwrap();
        let slot = permanent_uninit::<u64>(ok_one).unwrap();
        slot.write(999);
        assert_eq!(filled(core::slice::from_mut(slot)), &[999]);

        // `with_file_words`: null and misaligned rejected; aligned FILE words read.
        let file_buf: [AtomicUsize; niji_legacy::stdio_compat::FILE_WORDS] = core::array::from_fn(AtomicUsize::new);
        let fa = file_buf.as_ptr().expose_provenance();
        assert!(with_file_words(0, |_| ()).is_none());
        assert!(with_file_words(fa.wrapping_add(1), |_| ()).is_none());
        assert_eq!(with_file_words(fa, |w| w[1].load(Relaxed)), Some(1));

        // `with_registered`: null, misaligned, oversized rejected; aligned reads words.
        assert_eq!(with_registered(0, 4, |w| w.len()), 0);
        assert_eq!(with_registered(la.wrapping_add(4), 4, |w| w.len()), 0);
        assert_eq!(with_registered(la, usize::MAX, |w| w.len()), 0);
        assert_eq!(with_registered(la, 4, |w| w[2].load(Relaxed)), 2);

        // `stream_bytes_read` & `with_stream_bytes`: null and oversized (> isize::MAX) rejected.
        let mut sbuf = [1u8, 2, 3, 4];
        let sa = sbuf.as_mut_ptr().expose_provenance();
        crate::conv::with_scope(|scope| {
            let glue = crate::stdio::Glue::in_scope(scope);
            assert!(stream_bytes_read(&glue, 0, 4).is_empty());
            assert!(stream_bytes_read(&glue, sa, usize::MAX).is_empty());
            assert_eq!(stream_bytes_read(&glue, sa, 4), &[1, 2, 3, 4]);
        });
        assert_eq!(with_stream_bytes(0, 4, |b| b.len()), 0);
        assert_eq!(with_stream_bytes(sa, usize::MAX, |b| b.len()), 0);
        assert_eq!(
            with_stream_bytes(sa, 4, |b| {
                b[1] = 42;
                b.len()
            }),
            4
        );
        assert_eq!(sbuf, [1, 42, 3, 4]);
    }
}
