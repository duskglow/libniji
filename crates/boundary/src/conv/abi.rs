//! Thread memory, C atomic objects, formatted I/O, resolver, regex, glob/wordexp, and floating-point ABI conversions.

use core::ffi::c_void;

use niji_kernel::errno::{Errno, KResult};

use super::mem::{copy_to_uninit, fill_bytes_raw, move_bytes_raw};
use super::sys::{CPod, array_mut};
use super::{
    Scope, buf_uninit, bytes_at, bytes_at_mut, spans_disjoint, with_mut_scope, with_scope, words_at,
};

/// Zero `len` bytes at `addr`, memory the thread runtime mapped and owns (a recycled
/// thread's TLS block, descriptor and key entries). Crate-private contract: nothing else
/// references those bytes while this runs (the thread that used them has exited).
pub(crate) fn zero_mapped(addr: usize, len: usize) {
    if addr == 0 || len == 0 {
        return;
    }
    // UNSAFE(slice): the runtime's own memory, unreferenced (contract above).
    #[allow(unsafe_code)]
    // SAFETY: the contract above.
    unsafe {
        fill_bytes_raw(core::ptr::with_exposed_provenance_mut::<u8>(addr), 0, len);
    }
}

/// Copy `len` bytes from the executable's TLS image at `from` into a new thread's TLS block
/// at `to`. Crate-private contract: `from` is the loaded `PT_TLS` image; `to` is in the
/// creator's fresh mapping.
pub(crate) fn copy_mapped(from: usize, to: usize, len: usize) {
    if from == 0 || to == 0 || len == 0 {
        return;
    }
    // UNSAFE(slice): the image and the new TLS block (contract above).
    #[allow(unsafe_code)]
    // SAFETY: the contract above.
    unsafe {
        move_bytes_raw(core::ptr::with_exposed_provenance_mut(to), core::ptr::with_exposed_provenance(from), len);
    }
}

/// Entry `i` of the NULL-terminated array of C strings at `addr` that an exec or spawn call
/// received (`argv`, spec §18.3–18.4). Crate-private contract: `addr` is the caller's 8-aligned
/// array, readable up to and including its NULL entry for the call, and `i` is at most that
/// entry's index (callers stop at the first 0).
pub(crate) fn exec_array_entry(addr: usize, i: usize) -> usize {
    let Some(at) = i.checked_mul(8).and_then(|o| addr.checked_add(o)) else { return 0 };
    if addr == 0 || at % 8 != 0 {
        return 0;
    }
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: an 8-aligned word of the caller's array, readable for the call (the contract).
    let w = unsafe { core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<usize>(at), 1) };
    w.first().copied().unwrap_or(0)
}

/// Store `words` at `addr` (a new thread's start words, on its fresh stack). Crate-private
/// contract: `addr` is 8-aligned in the creator's fresh mapping. A fixed count, so the stores are
/// straight-line code (a slice length known only after inlining left a copy loop in
/// `pthread_create`).
pub(crate) fn store_words<const N: usize>(addr: usize, words: [usize; N]) {
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: the contract above.
    let w = unsafe { crate::tb::words64_at(addr, N) };
    for (slot, v) in w.iter().zip(words) {
        slot.store(v, core::sync::atomic::Ordering::Relaxed);
    }
}

/// Store `words` at `addr` in a stack a C caller gave `clone` (spec §18.2: the child runs on
/// that stack). Crate-private contract: `addr` is 8-aligned, just below the top of the stack the
/// caller passed, which `clone`'s contract makes writable memory the caller owns.
pub(crate) fn store_words_user<const N: usize>(addr: usize, words: [usize; N]) -> KResult<()> {
    if addr == 0 || !addr.is_multiple_of(8) {
        return Err(Errno::EINVAL);
    }
    store_words(addr, words);
    Ok(())
}

/// Run `f` on a block the library allocated for its own results (a thread's record buffer):
/// the `T` at its start and the disjoint bytes after it up to `len`, with their address, scoping
/// both mutable borrows strictly to `f`. `None` for an address or size that cannot hold a `T`.
///
/// Crate-private contract: `addr` came from `caller_alloc::calloc` with at least `len` bytes
/// (so it is aligned for any C type and initialised), the library still owns it, and nothing
/// else references it during `f`. `T` is plain data, valid for every bit pattern (`CPod`).
#[inline]
pub(crate) fn with_own_record<T: CPod, R>(addr: usize, len: usize, f: impl FnOnce(&mut T, &mut [u8], usize) -> R) -> Option<R> {
    let rest = len.checked_sub(size_of::<T>())?;
    let after = addr.checked_add(size_of::<T>())?;
    let _ = addr.checked_add(len)?;
    if addr == 0 || addr.checked_rem(align_of::<T>()) != Some(0) || isize::try_from(len).is_err() {
        return None;
    }
    // UNSAFE(slice): the library's own block becomes its record for the duration of `f`.
    #[allow(unsafe_code)]
    // SAFETY: the contract above; aligned and non-NULL (checked), `size_of::<T>()` bytes in it.
    let rec = unsafe { &mut *core::ptr::with_exposed_provenance_mut::<T>(addr) };
    // UNSAFE(slice): the rest of the block, disjoint from the record, for the duration of `f`.
    #[allow(unsafe_code)]
    // SAFETY: the contract above; `rest` bytes follow the record inside the block.
    let bytes = unsafe { core::slice::from_raw_parts_mut(core::ptr::with_exposed_provenance_mut::<u8>(after), rest) };
    Some(f(rec, bytes, after))
}

/// The first `len` bytes of a block the library allocated for its own results, bounded to an
/// exclusive `_scope`. Crate-private contract: as [`with_own_record`].
pub(crate) fn own_bytes<'a>(_scope: &'a mut Scope<'_>, addr: usize, len: usize) -> Option<&'a mut [u8]> {
    if addr == 0 || isize::try_from(len).is_err() {
        return None;
    }
    // UNSAFE(slice): the library's own block becomes a scoped mutable byte slice.
    #[allow(unsafe_code)]
    // SAFETY: the contract above; non-NULL (checked), `len` bytes in the block for `_scope`.
    Some(unsafe { core::slice::from_raw_parts_mut(core::ptr::with_exposed_provenance_mut::<u8>(addr), len) })
}

/// Run `f` on the first `len` bytes of a block the library allocated for its own results,
/// scoping the mutable borrow strictly to `f`. Crate-private contract: as [`with_own_record`].
#[inline]
pub(crate) fn with_own_bytes<R>(addr: usize, len: usize, f: impl FnOnce(&mut [u8]) -> R) -> Option<R> {
    with_mut_scope(|scope| own_bytes(scope, addr, len).map(f))
}

/// The `len` read-only bytes at `addr`, bounded to `_scope`. Crate-private contract: `len` bytes
/// at `addr` are mapped, readable, and unmodified for the lifetime of `_scope`.
pub(crate) fn mapped_bytes<'a>(_scope: &'a Scope<'_>, addr: usize, len: usize) -> &'a [u8] {
    if len == 0 || addr == 0 || isize::try_from(len).is_err() {
        return &[];
    }
    // UNSAFE(slice): the contract above, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: mapped and readable for the lifetime of `_scope`.
    unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<u8>(addr), len)
    }
}

/// Run `f` on `len` read-only bytes at `addr`, scoping the borrow strictly to `f`.
#[inline]
pub(crate) fn with_mapped_bytes<R>(addr: usize, len: usize, f: impl FnOnce(&[u8]) -> R) -> R {
    with_scope(|scope| f(mapped_bytes(scope, addr, len)))
}

/// [`mapped_bytes`] scoped to a [`crate::catalog::Catalogs`] trait receiver (`intl::Host::bytes_at`).
pub(crate) fn mapped_bytes_for_catalog<'a>(_scope: &'a crate::catalog::Catalogs<'_>, addr: usize, len: usize) -> &'a [u8] {
    if len == 0 || addr == 0 || isize::try_from(len).is_err() {
        return &[];
    }
    // UNSAFE(slice): catalog image or leaked string bytes, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: mapped and readable for the lifetime of `_scope`.
    unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<u8>(addr), len)
    }
}

/// Process-lifetime immortal read-only bytes at `addr` (`len` bytes): genuinely never unmapped,
/// freed, or mutated for the rest of the process (recorded `global_locale` file mappings and
/// interned names, and leaked `fmtmsg` severity strings).
pub(crate) fn permanent_bytes(addr: usize, len: usize) -> &'static [u8] {
    if len == 0 || addr == 0 || isize::try_from(len).is_err() {
        return &[];
    }
    // UNSAFE(slice): permanently mapped or leaked read-only bytes.
    #[allow(unsafe_code)]
    // SAFETY: caller's contract: `addr..addr + len` is leaked or permanently mapped read-only
    // and never unmapped or written for the rest of the process.
    unsafe {
        core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<u8>(addr), len)
    }
}

// ------------------------------------------------------------------------------ C objects

/// A C object of type `T` (`pthread_attr_t`, `pthread_mutex_t`, ...) as atomic 64-bit words:
/// `EINVAL` for NULL or a misaligned address (§22: those objects have no `EFAULT`).
///
/// # Safety
/// A non-NULL `p` points to a live `T` the caller owns for the call; the object is viewed only
/// atomically (D-22.1: the objects hold no pointers the library follows without checks).
// UNSAFE(slice): a C object's bytes become atomic words.
#[allow(unsafe_code)]
pub(crate) unsafe fn obj64<'a, T>(p: *const T) -> KResult<&'a [core::sync::atomic::AtomicUsize]> {
    let a = p.expose_provenance();
    if a == 0 || !a.is_multiple_of(8) {
        return Err(Errno::EINVAL);
    }
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract; 8-aligned, `size_of::<T>() / 8` whole words.
    let w = unsafe { crate::tb::words64_at(a, size_of::<T>() / 8) };
    Ok(w)
}

/// [`obj64`] where NULL means "none" (`pthread_create`'s attribute).
///
/// # Safety
/// As [`obj64`].
// UNSAFE(slice): see `obj64`.
#[allow(unsafe_code)]
pub(crate) unsafe fn opt_obj64<'a, T>(p: *const T) -> KResult<Option<&'a [core::sync::atomic::AtomicUsize]>> {
    if p.is_null() {
        return Ok(None);
    }
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    let w = unsafe { obj64(p) };
    w.map(Some)
}

/// A C object of type `T` as atomic 32-bit words (`pthread_mutex_t`, `sem_t`, `pthread_once_t`):
/// `EINVAL` for NULL or a misaligned address.
///
/// # Safety
/// As [`obj64`].
// UNSAFE(slice): a C object's bytes become atomic words.
#[allow(unsafe_code)]
pub(crate) unsafe fn obj32<'a, T>(p: *const T) -> KResult<&'a [core::sync::atomic::AtomicU32]> {
    let a = p.expose_provenance();
    if a == 0 || !a.is_multiple_of(4) {
        return Err(Errno::EINVAL);
    }
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract; 4-aligned, `size_of::<T>() / 4` whole words.
    let w = unsafe { crate::tb::words32_at(a, size_of::<T>() / 4) };
    Ok(w)
}

/// The stack a `ucontext_t` describes (`uc_stack.ss_sp`, `ss_size`): its lowest 8-aligned
/// address and its words, for `makecontext` to place a return address and arguments in.
///
/// # Safety
/// `uc` points to a `ucontext_t` whose `uc_stack` describes memory the caller owns and gives to
/// the context (spec §21.2: "on the stack in `uc.uc_stack`").
// UNSAFE(slice): the caller's context stack becomes atomic words.
#[allow(unsafe_code)]
pub(crate) unsafe fn ucontext_stack<'a>(uc: *const niji_abi::layout::ucontext_t) -> KResult<(usize, &'a [core::sync::atomic::AtomicUsize])> {
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    let w = unsafe { obj64(uc) }?;
    let load = |i: usize| w.get(i).map_or(0, |x| x.load(core::sync::atomic::Ordering::Relaxed));
    let (sp, size) = (load(2), load(4));
    let base = sp.checked_next_multiple_of(8).ok_or(Errno::EINVAL)?;
    let end = sp.checked_add(size).ok_or(Errno::EINVAL)?;
    if base == 0 || end <= base {
        return Err(Errno::EINVAL);
    }
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract; whole words inside the stack.
    let words = unsafe { crate::tb::words64_at(base, end.saturating_sub(base) / 8) };
    Ok((base, words))
}

/// A mutex (`pthread_mutex_t`, `mtx_t`) as its parts (spec §22.4): the six 32-bit words
/// (`__lock` ... `__elision`), the robust-list links (`__list.__prev`, `__list.__next`, 64-bit,
/// at offset 24), and the address of `__list.__next` (its robust-list entry). The two views
/// cover disjoint bytes. `EINVAL` for NULL or a misaligned address.
///
/// # Safety
/// As [`obj64`]: a live 40-byte object the caller owns for the call.
// UNSAFE(slice): a C mutex's bytes become atomic words.
#[allow(unsafe_code)]
pub(crate) unsafe fn mutex<'a, T>(p: *const T) -> KResult<(&'a [core::sync::atomic::AtomicU32], &'a [core::sync::atomic::AtomicUsize], usize)> {
    let a = p.expose_provenance();
    // Two predicted branches to a cold EINVAL (avoids LLVM merging the tests into a
    // setcc/or chain on every lock and unlock).
    if a == 0 || size_of::<T>() < 40 {
        cold();
        return Err(Errno::EINVAL);
    }
    if !a.is_multiple_of(8) {
        cold();
        return Err(Errno::EINVAL);
    }
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract; bytes 0..24.
    let words = unsafe { crate::tb::words32_at(a, 6) };
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract; bytes 24..40, disjoint from the words above.
    let links = unsafe { crate::tb::words64_at(a.wrapping_add(24), 2) };
    Ok((words, links, a.wrapping_add(32)))
}

/// Marks the path that calls it unlikely (an empty cold function: the branch weight without
/// moving the result through memory).
#[cold]
#[inline(never)]
// TIER(conv::cold): empty cold marker giving unlikely branch weight without spilling results.
fn cold() {}

/// [`obj32`] where NULL means "none" (an attribute argument).
///
/// # Safety
/// As [`obj64`].
// UNSAFE(slice): see `obj32`.
#[allow(unsafe_code)]
pub(crate) unsafe fn opt_obj32<'a, T>(p: *const T) -> KResult<Option<&'a [core::sync::atomic::AtomicU32]>> {
    if p.is_null() {
        return Ok(None);
    }
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    let w = unsafe { obj32(p) };
    w.map(Some)
}

// ------------------------------------------------------------------------------ formatted I/O

/// Helper for `printf_text*`: read a `%s` argument up to its NUL or `max` bytes.
///
/// # Safety
/// `addr` is 0 or points to a readable C string (or `max` readable bytes) unmodified for `'a`.
// UNSAFE(slice): converts a printf `%s` argument address into a bounded byte slice.
#[allow(unsafe_code)]
unsafe fn printf_text_raw<'a>(addr: usize, max: Option<usize>) -> &'a [u8] {
    let p = core::ptr::with_exposed_provenance::<i8>(addr);
    let r = match max {
        // UNSAFE(slice): the contract above.
        #[allow(unsafe_code)]
        // SAFETY: the C caller's contract for the argument.
        Some(n) => unsafe { crate::strz::strz_n(p, n) },
        // UNSAFE(slice): the contract above.
        #[allow(unsafe_code)]
        // SAFETY: the C caller's contract for the argument.
        None => unsafe { crate::strz::strz(p) },
    };
    r.unwrap_or(&[])
}

/// Helper for `printf_wide*`: read a `%ls` argument up to its NUL or `max` units.
///
/// # Safety
/// `addr` is 0 or points to a readable wide string (or `max` readable units) unmodified for `'a`.
// UNSAFE(slice): converts a printf `%ls` argument address into a bounded wide slice.
#[allow(unsafe_code)]
unsafe fn printf_wide_raw<'a>(addr: usize, max: Option<usize>) -> &'a [i32] {
    let p = core::ptr::with_exposed_provenance::<i32>(addr);
    let r = match max {
        // UNSAFE(slice): the contract above.
        #[allow(unsafe_code)]
        // SAFETY: the C caller's contract for the argument.
        Some(n) => unsafe { crate::strz::wcsz_n(p, n) },
        // UNSAFE(slice): the contract above.
        #[allow(unsafe_code)]
        // SAFETY: the C caller's contract for the argument.
        None => unsafe { crate::strz::wcsz(p) },
    };
    r.unwrap_or(&[])
}

/// The text a `%s` argument points at (§12.6), bounded to `_scope`: up to its NUL, at most `max`
/// bytes. Crate-private contract: `addr` is the non-NULL pointer the format's argument gave, valid
/// for the lifetime of `_scope`.
pub(crate) fn printf_text<'a>(_scope: &'a Scope<'_>, addr: usize, max: Option<usize>) -> &'a [u8] {
    // UNSAFE(slice): the contract above.
    #[allow(unsafe_code)]
    // SAFETY: the C caller's contract for the argument, bounded to `_scope`.
    unsafe {
        printf_text_raw(addr, max)
    }
}

/// [`printf_text`] scoped to a [`crate::printf::Env`] trait receiver (`pf::Env::text`).
pub(crate) fn printf_text_for_env<'a>(_scope: &'a crate::printf::Env<'_>, addr: usize, max: Option<usize>) -> &'a [u8] {
    // UNSAFE(slice): the contract of `printf_text`, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: the C caller's contract for the argument, bounded to `_scope`.
    unsafe {
        printf_text_raw(addr, max)
    }
}

/// The wide string a `%ls` argument points at, scoped to [`crate::printf::Env`].
pub(crate) fn printf_wide_for_env<'a>(_scope: &'a crate::printf::Env<'_>, addr: usize, max: Option<usize>) -> &'a [i32] {
    // UNSAFE(slice): the contract of `printf_text`, for a wide string bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: the C caller's contract for the argument, bounded to `_scope`.
    unsafe {
        printf_wide_raw(addr, max)
    }
}

/// [`printf_text`] scoped to a [`crate::printf::LazyEnv`] trait receiver (`pf::Env::text`).
pub(crate) fn printf_text_for_lazy<'a>(_scope: &'a crate::printf::LazyEnv<'_>, addr: usize, max: Option<usize>) -> &'a [u8] {
    // UNSAFE(slice): the contract of `printf_text`, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: the C caller's contract for the argument, bounded to `_scope`.
    unsafe {
        printf_text_raw(addr, max)
    }
}

/// The wide string a `%ls` argument points at, scoped to [`crate::printf::LazyEnv`].
pub(crate) fn printf_wide_for_lazy<'a>(_scope: &'a crate::printf::LazyEnv<'_>, addr: usize, max: Option<usize>) -> &'a [i32] {
    // UNSAFE(slice): the contract of `printf_text`, for a wide string bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: the C caller's contract for the argument, bounded to `_scope`.
    unsafe {
        printf_wide_raw(addr, max)
    }
}

/// Store `value` in the `size`-byte integer at `addr` (`%n`, scanf's conversions). Crate-
/// private contract: `addr` is the pointer the format's argument gave, which the C caller's
/// contract makes a writable object of that size.
pub(crate) fn store_int(addr: usize, size: usize, value: i64) {
    if addr == 0 {
        return;
    }
    let bytes = value.to_ne_bytes();
    let n = size.min(8);
    if let Some(src) = bytes.get(..n) {
        // UNSAFE(slice): the contract above.
        #[allow(unsafe_code)]
        // SAFETY: the C caller's contract for the argument.
        if let Ok(dst) = unsafe { buf_uninit(core::ptr::with_exposed_provenance_mut(addr), n) } {
            copy_to_uninit(dst, src);
        }
    }
}

/// Run `f` with `len` writable bytes of a caller's output buffer at `addr` (`sprintf`, `scanf`),
/// scoping the mutable borrow strictly to `f`. Crate-private contract: the C caller's contract
/// makes `len` bytes at `addr` writable and exclusively accessible for `f`.
#[inline]
pub(crate) fn with_out_bytes<R>(addr: usize, len: usize, f: impl FnOnce(&mut [u8]) -> R) -> R {
    let dst = if isize::try_from(len).is_err() {
        &mut []
    } else {
        // UNSAFE(slice): the contract above.
        #[allow(unsafe_code)]
        // SAFETY: the C caller's contract for the destination, bounded to `f`.
        unsafe { bytes_at_mut(addr, len) }
    };
    f(dst)
}

/// Mutable output buffer slice scoped to `&mut ToBuffer` (`Out::room`).
pub(crate) fn out_bytes_for_buf<'a>(_scope: &'a mut crate::printf::ToBuffer<'_>, addr: usize, len: usize) -> &'a mut [u8] {
    if isize::try_from(len).is_err() {
        return &mut [];
    }
    // UNSAFE(slice): the contract of `with_out_bytes`, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: the C caller's contract for the destination, exclusively borrowed via `_scope`.
    unsafe {
        bytes_at_mut(addr, len)
    }
}

// ------------------------------------------------------------------------------ resolver (§16.4)
//
// The resolver's C structures hold pointers the library follows: `struct __res_state`'s
// `dnsrch` strings and `_u._ext.nsaddrs` socket addresses, `ns_msg`'s message bounds, a
// `dnptrs` array's message start, `struct res_sym`'s names. By the C contract of each structure
// those pointers are NULL or name valid memory of the given kind; the helpers below make them
// slices under that contract (crate-private: the callers pass only pointers read from such a
// structure, or from a C argument the function's contract gives the same meaning).

/// The C string at `addr` that a resolver structure names, bounded to `_scope`; `None` for NULL.
pub(crate) fn named_text<'a>(_scope: &'a Scope<'_>, addr: usize) -> Option<&'a [u8]> {
    if addr == 0 {
        return None;
    }
    // UNSAFE(slice): the contract of the structure that names the string (see above).
    #[allow(unsafe_code)]
    // SAFETY: a non-NULL pointer of a resolver structure names a C string valid for `_scope`.
    unsafe { crate::strz::strz(core::ptr::with_exposed_provenance::<i8>(addr)) }.ok()
}

/// The `n` bytes at `addr` that a resolver structure or argument names, bounded to `_scope`.
pub(crate) fn named_bytes<'a>(_scope: &'a Scope<'_>, addr: usize, n: usize) -> Option<&'a [u8]> {
    if addr == 0 || isize::try_from(n).is_err() {
        return None;
    }
    // UNSAFE(slice): the contract of the structure or argument (see above).
    #[allow(unsafe_code)]
    // SAFETY: the C contract: `n` readable bytes at `addr`, bounded to `_scope`.
    Some(unsafe { bytes_at(addr, n) })
}

/// Run `f` on `n` writable bytes at `addr` that a resolver argument names, scoping the mutable
/// borrow strictly to `f`.
#[inline]
pub(crate) fn with_named_bytes_mut<R>(addr: usize, n: usize, f: impl FnOnce(&mut [u8]) -> R) -> Option<R> {
    if addr == 0 || isize::try_from(n).is_err() {
        return None;
    }
    // UNSAFE(slice): the contract of the argument (see above).
    #[allow(unsafe_code)]
    // SAFETY: the C contract: `n` writable bytes at `addr`, used exclusively for `f`.
    let b = unsafe { bytes_at_mut(addr, n) };
    Some(f(b))
}

/// The environment contract table's `n` slots at `addr` as atomics, bounded to `_scope` (D-1.12).
/// Crate-private contract: `addr` is 0 or an 8-aligned block of `n` words allocated for the table.
pub(crate) fn env_table_words<'a>(_scope: &'a Scope<'_>, addr: usize, n: usize) -> &'a [core::sync::atomic::AtomicUsize] {
    if addr == 0 || !addr.is_multiple_of(8) || n.checked_mul(8).is_none_or(|b| isize::try_from(b).is_err()) {
        return &[];
    }
    // UNSAFE(slice): the contract above, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: an 8-aligned block of `n` words valid for `_scope`.
    unsafe {
        crate::tb::words64_at(addr, n)
    }
}

/// The `n` 64-bit words at `addr` as atomics, bounded to `_scope`: a `struct gaicb`, `struct aiocb`,
/// or `pthread_attr_t` while its request is pending. `None` for NULL, misaligned, or oversized.
pub(crate) fn named_words<'a>(_scope: &'a Scope<'_>, addr: usize, n: usize) -> Option<&'a [core::sync::atomic::AtomicUsize]> {
    if addr == 0 || !addr.is_multiple_of(8) || n.checked_mul(8).is_none_or(|b| isize::try_from(b).is_err()) {
        return None;
    }
    // UNSAFE(slice): the contract above, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: an 8-aligned object of `n` words, valid for `_scope`.
    Some(unsafe { crate::tb::words64_at(addr, n) })
}

/// The `n` 32-bit words at `addr` as atomics, bounded to `_scope`: an io_uring instance's rings or
/// submission entries (unmapped in a `fork` child). `None` for 0, misaligned, or oversized.
pub(crate) fn ring_words<'a>(_scope: &'a Scope<'_>, addr: usize, n: usize) -> Option<&'a [core::sync::atomic::AtomicU32]> {
    if addr == 0 || !addr.is_multiple_of(4) || n.checked_mul(4).is_none_or(|b| isize::try_from(b).is_err()) {
        return None;
    }
    // UNSAFE(slice): a kernel-shared mapping becomes atomic words, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: a live, 4-aligned shared mapping of `n` words valid for `_scope`.
    Some(unsafe { crate::tb::words32_at(addr, n) })
}

/// The wire name at `addr` (labels up to the zero byte; at most 256 bytes read), bounded to `_scope`.
pub(crate) fn named_wire<'a>(scope: &'a Scope<'_>, addr: usize) -> Option<&'a [u8]> {
    if addr == 0 {
        return None;
    }
    let mut at = 0usize;
    loop {
        let b = *named_bytes(scope, addr.checked_add(at)?, 1)?.first()?;
        if b == 0 || b & 0xc0 != 0 {
            // The end, or not a plain label (the caller reports the error).
            return named_bytes(scope, addr, at.checked_add(1)?);
        }
        at = at.checked_add(usize::from(b))?.checked_add(1)?;
        if at > 255 {
            return named_bytes(scope, addr, 256);
        }
    }
}

/// The floating value a printf handler's first argument points at (`printf_size`,
/// `__printf_fp`, spec §12.11): a `double`'s bits, or a `long double`'s 80 bits. Crate-private
/// contract: `args` is the argument array a handler receives (`const void *const *`), whose
/// first entry points at a value of that type; NULL reads as 0.
pub(crate) fn printf_float_arg(args: usize, long_double: bool) -> u128 {
    let word = |b: &[u8]| b.iter().rev().fold(0u128, |v, &x| (v << 8) | u128::from(x));
    // UNSAFE(slice): the contract above: the array's first entry.
    #[allow(unsafe_code)]
    // SAFETY: the C caller's contract for the handler arguments.
    let p = word(unsafe { bytes_at(args, 8) });
    let at = usize::try_from(p).unwrap_or(0);
    // UNSAFE(slice): the contract above: the value it points at.
    #[allow(unsafe_code)]
    // SAFETY: the C caller's contract for the handler arguments.
    let v = unsafe { bytes_at(at, if long_double { 10 } else { 8 }) };
    word(v)
}

// ------------------------------------------------------------------------------ regular expressions (§14.9)
//
// The regex functions receive the addresses the C caller passed (`crate::regex`): the
// compiled block a `regex_t` names, the subject, the `pmatch` array, the arrays of a
// `struct re_registers`, a fastmap. Crate-private contract of each helper below: `addr` is
// what the C caller passed for that argument (or what `regcomp`/`re_compile_pattern`/
// `re_search` stored in the structure), and the function's C contract makes `n` elements there
// valid for the call (POSIX `regexec`: `pmatch` has `nmatch` elements; the GNU interface:
// `string` has `length` bytes, the register arrays `num_regs` entries, a fastmap 256 bytes);
// NULL gives `None`.

impl CPod for niji_abi::layout::regmatch_t {}
impl CPod for i32 {}
impl CPod for u64 {}
impl CPod for usize {}

/// The `n` bytes of a compiled regex block or of a subject of known length, bounded to `_scope`.
pub(crate) fn regex_bytes<'a>(_scope: &'a Scope<'_>, addr: usize, n: usize) -> Option<&'a [u8]> {
    if addr == 0 || isize::try_from(n).is_err() {
        return None;
    }
    // UNSAFE(slice): the contract above, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: the C contract: `n` readable bytes at `addr`, unmodified for `_scope`.
    Some(unsafe { bytes_at(addr, n) })
}

/// The NUL-terminated subject at `addr` (without its terminator), bounded to `_scope`.
pub(crate) fn regex_subject_z<'a>(_scope: &'a Scope<'_>, addr: usize) -> Option<&'a [u8]> {
    // UNSAFE(slice): the contract above, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: the C contract: a NUL-terminated string valid for `_scope` (NULL is refused by `strz`).
    unsafe { crate::strz::strz(core::ptr::with_exposed_provenance::<i8>(addr)) }.ok()
}

/// Run `f` on `n` writable bytes of a fastmap, scoping the mutable borrow strictly to `f`.
#[inline]
pub(crate) fn with_regex_bytes_mut<R>(addr: usize, n: usize, f: impl FnOnce(&mut [u8]) -> R) -> Option<R> {
    if addr == 0 || isize::try_from(n).is_err() {
        return None;
    }
    // UNSAFE(slice): the contract above, bounded to `f`.
    #[allow(unsafe_code)]
    // SAFETY: the C contract: `n` writable bytes at `addr`, used exclusively for `f`.
    let b = unsafe { bytes_at_mut(addr, n) };
    Some(f(b))
}

/// The `n` elements of a thread-local scratch block (`regexec`'s DFA store), bounded exclusively
/// to `_claim`.
pub(crate) fn own_array<'a, T: CPod>(_claim: &'a mut crate::users::ScratchClaim<'_>, addr: usize, n: usize) -> Option<&'a mut [T]> {
    let n = i64::try_from(n).ok()?;
    if addr == 0 {
        return None;
    }
    // UNSAFE(slice): the contract above, bounded to `_claim`.
    #[allow(unsafe_code)]
    // SAFETY: the calling thread's own claimed scratch block of at least `n` elements, exclusively
    // held by `_claim`.
    unsafe { array_mut(core::ptr::with_exposed_provenance_mut::<c_void>(addr), n) }.ok()
}

/// Four pairwise-disjoint mutable scratch slices returned by [`own_array_quad`].
pub(crate) type OwnArrayQuad<'a, T0, T1, T2, T3> = (&'a mut [T0], &'a mut [T1], &'a mut [T2], &'a mut [T3]);

/// Four pairwise-disjoint thread-local scratch slices (`regexec`'s search scratch), bounded
/// exclusively to `_claim`. Returns `None` if any address is NULL, misaligned, oversized, or if
/// any two non-empty spans overlap.
pub(crate) fn own_array_quad<'a, T0: CPod, T1: CPod, T2: CPod, T3: CPod>(
    _claim: &'a mut crate::users::ScratchClaim<'_>,
    a0: (usize, usize),
    a1: (usize, usize),
    a2: (usize, usize),
    a3: (usize, usize),
) -> Option<OwnArrayQuad<'a, T0, T1, T2, T3>> {
    if a0.0 == 0 || a1.0 == 0 || a2.0 == 0 || a3.0 == 0 {
        return None;
    }
    let spans = [
        (a0.0, a0.1.checked_mul(size_of::<T0>())?),
        (a1.0, a1.1.checked_mul(size_of::<T1>())?),
        (a2.0, a2.1.checked_mul(size_of::<T2>())?),
        (a3.0, a3.1.checked_mul(size_of::<T3>())?),
    ];
    for i in 0usize..4 {
        for j in i.saturating_add(1)..4 {
            let &(sa, sl) = spans.get(i)?;
            let &(sb, tl) = spans.get(j)?;
            if !spans_disjoint(sa, sl, sb, tl) {
                return None;
            }
        }
    }
    let (n0, n1, n2, n3) = (i64::try_from(a0.1).ok()?, i64::try_from(a1.1).ok()?, i64::try_from(a2.1).ok()?, i64::try_from(a3.1).ok()?);
    // UNSAFE(slice): claimed scratch slice 0, pairwise disjoint from slices 1..=3.
    #[allow(unsafe_code)]
    // SAFETY: non-NULL, aligned and size-checked by `array_mut`, disjoint and bounded to `_claim`.
    let s0 = unsafe { array_mut::<T0>(core::ptr::with_exposed_provenance_mut::<c_void>(a0.0), n0) }.ok()?;
    // UNSAFE(slice): claimed scratch slice 1, pairwise disjoint from slices 0, 2, 3.
    #[allow(unsafe_code)]
    // SAFETY: as above.
    let s1 = unsafe { array_mut::<T1>(core::ptr::with_exposed_provenance_mut::<c_void>(a1.0), n1) }.ok()?;
    // UNSAFE(slice): claimed scratch slice 2, pairwise disjoint from slices 0, 1, 3.
    #[allow(unsafe_code)]
    // SAFETY: as above.
    let s2 = unsafe { array_mut::<T2>(core::ptr::with_exposed_provenance_mut::<c_void>(a2.0), n2) }.ok()?;
    // UNSAFE(slice): claimed scratch slice 3, pairwise disjoint from slices 0..=2.
    #[allow(unsafe_code)]
    // SAFETY: as above.
    let s3 = unsafe { array_mut::<T3>(core::ptr::with_exposed_provenance_mut::<c_void>(a3.0), n3) }.ok()?;
    Some((s0, s1, s2, s3))
}

/// The `n` entries of a `pmatch` array, bounded to an exclusive `_scope`.
pub(crate) fn regmatch_array<'a>(_scope: &'a mut Scope<'_>, addr: usize, n: usize) -> Option<&'a mut [niji_abi::layout::regmatch_t]> {
    let n = i64::try_from(n).ok()?;
    if addr == 0 {
        return None;
    }
    // UNSAFE(slice): the contract above, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: the C contract: `n` writable `regmatch_t` at `addr` (NULL, misalignment and size checked).
    unsafe { array_mut(core::ptr::with_exposed_provenance_mut::<c_void>(addr), n) }.ok()
}

/// Run `f` on the disjoint `(start, end)` `regoff_t` arrays of `n` entries, scoping both mutable
/// borrows strictly to `f`. Returns `None` if either address is NULL, misaligned, oversized, or if
/// the two non-empty arrays overlap.
#[inline]
pub(crate) fn with_regoff_pair<R>(start: usize, end: usize, n: usize, f: impl FnOnce(&mut [i32], &mut [i32]) -> R) -> Option<R> {
    if start == 0 || end == 0 {
        return None;
    }
    let bytes = n.checked_mul(size_of::<i32>())?;
    if !spans_disjoint(start, bytes, end, bytes) {
        return None;
    }
    let count = i64::try_from(n).ok()?;
    // UNSAFE(slice): the `start` register array, verified disjoint from `end` above.
    #[allow(unsafe_code)]
    // SAFETY: the C contract: `n` writable `regoff_t` at `start` (NULL, alignment, size, disjointness checked).
    let starts = unsafe { array_mut::<i32>(core::ptr::with_exposed_provenance_mut::<c_void>(start), count) }.ok()?;
    // UNSAFE(slice): the `end` register array, verified disjoint from `start` above.
    #[allow(unsafe_code)]
    // SAFETY: the C contract: `n` writable `regoff_t` at `end` (NULL, alignment, size, disjointness checked).
    let ends = unsafe { array_mut::<i32>(core::ptr::with_exposed_provenance_mut::<c_void>(end), count) }.ok()?;
    Some(f(starts, ends))
}

// ------------------------------------------------------------------------------ glob and wordexp (§14.8, §14.10)
//
// `glob` and `wordexp` keep their results in vectors of string pointers they allocated from the
// caller's heap (`crate::caller_alloc`), which the caller's `glob_t`/`wordexp_t` names until
// `globfree`/`wordfree` (POSIX: the structure is passed back as the earlier call left it); with
// `GLOB_ALTDIRFUNC`, `gl_readdir` returns the caller's `struct dirent`. Crate-private contract of
// the helpers below: `addr` is what such a structure or callback holds or returned.

/// Run `f` on the `n` pointer words of a result vector an earlier `glob` or `wordexp` call
/// allocated, scoping the borrow strictly to `f`. `None` for NULL, misaligned, or oversized.
#[inline]
pub(crate) fn with_result_vector<R>(addr: usize, n: usize, f: impl FnOnce(&[u64]) -> R) -> Option<R> {
    if addr == 0 || !addr.is_multiple_of(8) || n.checked_mul(8).is_none_or(|b| isize::try_from(b).is_err()) {
        return None;
    }
    // UNSAFE(slice): the contract above, bounded to `f`.
    #[allow(unsafe_code)]
    // SAFETY: a vector this library allocated with at least `n` 8-aligned words, live during `f`.
    let words = unsafe { words_at(addr, n) };
    Some(f(words))
}

/// Run `f` on the `d_type` and name of the `struct dirent` a `gl_readdir` callback returned,
/// scoping the borrow strictly to `f`. `None` for NULL.
#[inline]
pub(crate) fn with_alt_dirent<R>(addr: usize, f: impl FnOnce(u8, &[u8]) -> R) -> Option<R> {
    let (kind_at, name_at) = (addr.checked_add(18)?, addr.checked_add(19)?);
    if addr == 0 {
        return None;
    }
    // UNSAFE(slice): the contract above (`d_type` at offset 18, spec Appendix C).
    #[allow(unsafe_code)]
    // SAFETY: the callback's contract: a readable `struct dirent` at `addr` during `f`.
    let kind = unsafe { bytes_at(kind_at, 1) }.first().copied()?;
    // UNSAFE(slice): the contract above (`d_name` at offset 19).
    #[allow(unsafe_code)]
    // SAFETY: the callback's contract: `d_name` is a NUL-terminated string valid during `f`.
    let name = unsafe { crate::strz::strz(core::ptr::with_exposed_provenance::<i8>(name_at)) }.ok()?;
    Some(f(kind, name))
}

/// A `const fenv_t *` or `const femode_t *` argument (spec §10.6): an object, or one of the
/// predefined environments the header encodes as the addresses −1 (`FE_DFL_ENV`,
/// `FE_DFL_MODE`) and −2 (`FE_NOMASK_ENV`).
pub(crate) enum FeArg<'a, T> {
    /// The caller's object.
    Object(&'a T),
    /// The default environment or modes.
    Default,
    /// All exception traps enabled (`FE_NOMASK_ENV`).
    NoMask,
    /// NULL.
    Null,
}

/// The `fenv_t`/`femode_t` argument at `p`.
///
/// # Safety
/// `p` is NULL, one of the predefined addresses, or the address of a readable object of type
/// `T` (the contract of `fesetenv`, `feupdateenv`, `fesetmode`, §10.6).
// UNSAFE(slice): a pointer argument becomes a reference to its object.
#[allow(unsafe_code)]
pub(crate) unsafe fn fe_arg<'a, T>(p: *const T) -> FeArg<'a, T> {
    match p.addr() {
        usize::MAX => FeArg::Default,
        a if a == usize::MAX - 1 => FeArg::NoMask,
        _ if !p.is_aligned() => FeArg::Null,
        // UNSAFE(slice): the caller's object.
        #[allow(unsafe_code)]
        // SAFETY: aligned (checked); `as_ref` checks NULL; validity is the caller's contract.
        _ => unsafe { p.as_ref() }.map_or(FeArg::Null, FeArg::Object),
    }
}

/// An old condition-variable block (`pthread_cond_*@GLIBC_2.2.5`, sync.rs) of `n` words as
/// (reference word, condition variable), bounded to `_scope`. Only sync.rs calls it, with an
/// address its own `old_block` allocated (`n` words, heap-aligned) and has not freed while
/// `_scope` lives.
pub(crate) fn old_cond_block<'a>(_scope: &'a Scope<'_>, p: usize, n: usize) -> KResult<(&'a core::sync::atomic::AtomicU32, &'a [core::sync::atomic::AtomicU32])> {
    const MAX_WORDS32: usize = usize::MAX >> 3;
    if p == 0 || !p.is_multiple_of(4) || n > MAX_WORDS32 {
        return Err(Errno::EINVAL);
    }
    // UNSAFE(slice): see the function's contract, bounded to `_scope`.
    #[allow(unsafe_code)]
    // SAFETY: a live block of `n` words that sync.rs allocated for the lifetime of `_scope`.
    let b = unsafe { crate::tb::words32_at(p, n) };
    b.split_last().ok_or(Errno::EINVAL)
}
