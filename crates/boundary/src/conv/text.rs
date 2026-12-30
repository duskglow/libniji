//! Text, wide-string, `CDest`, `CText`, `iconv`, `argz`, and `argv` conversions.

use core::ffi::c_void;
use core::mem::MaybeUninit;

use niji::bytes;
use niji_kernel::errno::{Errno, KResult};
use niji_legacy::cstring::Dest;

use crate::ffi;

use super::mem::{copy_to_uninit, fill_uninit};
use super::{buf, buf_mut, buf_uninit, env_find};

/// `n` readable `wchar_t` units at `p`.
///
/// # Safety
/// As for [`buf`], in units of four bytes.
// UNSAFE(slice): a C wide array becomes a slice.
#[allow(unsafe_code)]
#[allow(dead_code)]
pub(crate) unsafe fn buf_w<'a>(p: *const i32, n: usize) -> KResult<&'a [i32]> {
    if n == 0 {
        return Ok(&[]);
    }
    if p.is_null() || !p.is_aligned() || n.checked_mul(4).is_none_or(|b| isize::try_from(b).is_err()) {
        return Err(Errno::EFAULT);
    }
    // UNSAFE(slice): see the function's safety contract.
    #[allow(unsafe_code)]
    // SAFETY: non-NULL, aligned, size checked; validity is the caller's contract.
    unsafe {
        Ok(core::slice::from_raw_parts(p, n))
    }
}

/// `n` writable `wchar_t` units at `p`; a misaligned address is `EFAULT`.
///
/// # Safety
/// As for [`buf_mut`], in units of four bytes.
// UNSAFE(slice): a C wide array becomes a mutable slice.
#[allow(unsafe_code)]
#[allow(dead_code)]
pub(crate) unsafe fn buf_w_mut<'a>(p: *mut i32, n: usize) -> KResult<&'a mut [i32]> {
    if n == 0 {
        return Ok(&mut []);
    }
    if p.is_null() || !p.is_aligned() || n.checked_mul(4).is_none_or(|b| isize::try_from(b).is_err()) {
        return Err(Errno::EFAULT);
    }
    // UNSAFE(slice): see the function's safety contract.
    #[allow(unsafe_code)]
    // SAFETY: non-NULL, aligned, size checked; validity is the caller's contract.
    unsafe {
        Ok(core::slice::from_raw_parts_mut(p, n))
    }
}

/// `n` writable, possibly uninitialized `wchar_t` units at `p`; a misaligned address is `EFAULT`.
///
/// # Safety
/// `p` is NULL with `n == 0`, or points to `n` writable `i32` units not otherwise referenced
/// for `'a`.
// UNSAFE(slice): a write-only C wide buffer becomes a `MaybeUninit<i32>` slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn buf_w_uninit<'a>(p: *mut i32, n: usize) -> KResult<&'a mut [MaybeUninit<i32>]> {
    if n == 0 {
        return Ok(&mut []);
    }
    if p.is_null() || !p.is_aligned() || n.checked_mul(4).is_none_or(|b| isize::try_from(b).is_err()) {
        return Err(Errno::EFAULT);
    }
    // UNSAFE(slice): see the function's safety contract.
    #[allow(unsafe_code)]
    // SAFETY: non-NULL, aligned, size checked; `MaybeUninit<i32>` has no init requirement.
    unsafe {
        Ok(core::slice::from_raw_parts_mut(p.cast::<MaybeUninit<i32>>(), n))
    }
}

/// `n` elements of `size` bytes at `p` as one byte slice (`qsort`, `bsearch`, `lfind`).
///
/// # Safety
/// `p` is valid for reading and writing `n * size` bytes, not otherwise referenced.
// UNSAFE(slice): a C array of opaque elements becomes a byte slice.
#[allow(unsafe_code)]
#[allow(dead_code)]
pub(crate) unsafe fn elements_mut<'a>(p: *mut c_void, n: usize, size: usize) -> KResult<&'a mut [u8]> {
    let bytes = n.checked_mul(size).ok_or(Errno::EINVAL)?;
    // SAFETY: the caller's contract, for `bytes` bytes.
    unsafe { buf_mut(p, bytes) }
}

/// A C address as an integer (for the storage traits of `niji::search`).
pub(crate) fn addr<T>(p: *const T) -> usize {
    p.expose_provenance()
}

/// `(unsigned char)c`: the byte a C `int` argument denotes (`memchr`, `memset`, `strchr`).
pub(crate) fn byte(c: i32) -> u8 {
    c.to_le_bytes()[0]
}

/// A C destination whose length the operation decides ([`Dest`]), optionally limited by a
/// fortify size (D-C0.5): a request beyond the limit calls `__chk_fail`.
pub(crate) struct CDest<T> {
    p: *mut T,
    limit: Option<usize>,
}

/// A destination at `p`, in units of `T` (`char` pointers are viewed as bytes).
///
/// # Safety
/// `p` is valid for writing every length the export's contract lets the operation request,
/// and nothing else references those units meanwhile.
// UNSAFE(slice): constructing a destination whose later views rely on the C contract.
#[allow(unsafe_code)]
pub(crate) unsafe fn dest<T, P>(p: *mut P) -> CDest<T> {
    CDest { p: p.cast::<T>(), limit: None }
}

/// A fortified destination: at most `destlen_units` units (`usize::MAX`: unknown size).
///
/// # Safety
/// As for [`dest`], within `destlen_units`.
// UNSAFE(slice): as for `dest`, bounded by the compiler-known object size.
#[allow(unsafe_code)]
pub(crate) unsafe fn dest_chk<T, P>(p: *mut P, destlen_units: usize) -> CDest<T> {
    CDest { p: p.cast::<T>(), limit: (destlen_units != usize::MAX).then_some(destlen_units) }
}

impl<T> Dest<T> for CDest<T> {
    fn get(&mut self, n: usize) -> KResult<&mut [T]> {
        if self.limit.is_some_and(|l| n > l) {
            crate::ret::chk_fail();
        }
        if n == 0 {
            return Ok(&mut []);
        }
        if self.p.is_null() || !self.p.is_aligned() || n.checked_mul(size_of::<T>()).is_none_or(|b| isize::try_from(b).is_err()) {
            return Err(Errno::EFAULT);
        }
        // UNSAFE(slice): the destination's units become a slice when the operation asks.
        #[allow(unsafe_code)]
        // SAFETY: non-NULL, aligned, size checked; the constructor's contract covers `n` units.
        unsafe {
            Ok(core::slice::from_raw_parts_mut(self.p, n))
        }
    }
}

/// A fortify check for a count-delimited call (`__memcpy_chk`): `n` units must fit in
/// `destlen_units`; otherwise `__chk_fail`.
#[inline(always)]
pub(crate) fn chk(n: usize, destlen_units: usize) -> usize {
    // One compare for the fits(n, destlen, 1) rule: `usize::MAX` (size unknown) always fits.
    if n > destlen_units {
        crate::ret::chk_fail();
    }
    n
}

/// Text at C addresses, for operations that hold positions as addresses across calls (the
/// tokenizers' cursors), branded so it cannot satisfy `'static` or constant-promote.
pub(crate) struct CText<'id>(core::marker::PhantomData<fn(&'id ()) -> &'id ()>);

/// Run `f` with access to C text by address, scoped so `CText<'id>` cannot satisfy `'static`
/// or escape `f`.
///
/// # Safety
/// Every address the operation passes is one the export's C contract makes a valid, writable,
/// NUL-terminated string (the argument, or a position inside it saved by an earlier call).
#[inline(always)]
// UNSAFE(slice): text reached through saved addresses relies on the C contract.
#[allow(unsafe_code)]
pub(crate) unsafe fn with_ctext<R>(f: impl for<'id> FnOnce(CText<'id>) -> R) -> R {
    f(CText(core::marker::PhantomData))
}

/// Run `f` with a scoped [`CText`] and an in-contract byte-copy callback (for `obstack_newchunk`).
///
/// # Safety
/// As [`with_ctext`], plus every `(from, to, len)` passed to the copy callback names valid,
/// non-overlapping byte spans owned by the C contract.
#[inline(always)]
// UNSAFE(slice): text and byte copies reached through saved addresses rely on the C contract.
#[allow(unsafe_code)]
pub(crate) unsafe fn with_ctext_copy<R>(f: impl for<'id> FnOnce(CText<'id>, fn(usize, usize, usize)) -> R) -> R {
    let copy: fn(usize, usize, usize) = |from, to, len| {
        // UNSAFE(slice): see `with_ctext_copy`.
        #[allow(unsafe_code)]
        // SAFETY: upheld by the caller of `with_ctext_copy`.
        unsafe {
            copy_at(from, to, len)
        }
    };
    f(CText(core::marker::PhantomData), copy)
}

impl niji_legacy::string_compat::TextAt<u8> for CText<'_> {
    type Text<'t>
        = crate::strz::ZText<'t, u8>
    where
        Self: 't;

    fn text_at(&mut self, addr: usize) -> Option<crate::strz::ZText<'_, u8>> {
        // UNSAFE(slice): see `ctext`.
        #[allow(unsafe_code)]
        // SAFETY: the constructor's contract.
        let t = unsafe { crate::strz::byte_text(core::ptr::with_exposed_provenance(addr)) };
        t.ok()
    }

    fn cut(&mut self, addr: usize) {
        // UNSAFE(slice): see `ctext`.
        #[allow(unsafe_code)]
        // SAFETY: the constructor's contract: `addr` is a byte of a writable string before its
        // terminator (the tokenizer read it through the cursor).
        unsafe { core::ptr::with_exposed_provenance_mut::<u8>(addr).write(0) }
    }
}

impl niji_legacy::string_compat::TextAt<i32> for CText<'_> {
    type Text<'t>
        = crate::strz::ZText<'t, i32>
    where
        Self: 't;

    fn text_at(&mut self, addr: usize) -> Option<crate::strz::ZText<'_, i32>> {
        // UNSAFE(slice): see `ctext`.
        #[allow(unsafe_code)]
        // SAFETY: the constructor's contract.
        let t = unsafe { crate::strz::wide_text(core::ptr::with_exposed_provenance(addr)) };
        t.ok()
    }

    fn cut(&mut self, addr: usize) {
        // UNSAFE(slice): see `ctext`.
        #[allow(unsafe_code)]
        // SAFETY: the constructor's contract: `addr` is a unit of a writable wide string before
        // its terminator (the tokenizer read it through the cursor); unaligned as the caller's.
        unsafe { core::ptr::with_exposed_provenance_mut::<i32>(addr).write_unaligned(0) }
    }
}

/// The address of a C variable the library reads and updates later through it (`getline`'s
/// `*lineptr` and `*n`, `open_memstream`'s `*ptr` and `*size`); NULL is `EINVAL`.
pub(crate) fn var<T>(v: Option<&mut T>) -> KResult<usize> {
    v.map(|r| core::ptr::from_mut(r).expose_provenance()).ok_or(Errno::EINVAL)
}

/// A C pointer variable (`char **`) as an address cell (`strtok_r`'s `saveptr`, `strsep`'s
/// `stringp`); NULL is `EFAULT` (D-X.8: the variable arrives as `Option<&mut *mut T>`).
pub(crate) fn cell<T>(v: Option<&mut *mut T>) -> KResult<PtrCell<'_, T>> {
    v.map(PtrCell).ok_or(Errno::EFAULT)
}

/// An optional end pointer (`strtol`'s `endptr`) as an address cell.
pub(crate) fn end<T>(v: Option<&mut *mut T>) -> Option<PtrCell<'_, T>> {
    v.map(PtrCell)
}

/// A C `const T *` variable (`mbsrtowcs`'s `src`) as an address cell; NULL is `EFAULT`.
pub(crate) fn const_cell<T>(v: Option<&mut *const T>) -> KResult<ConstCell<'_, T>> {
    v.map(ConstCell).ok_or(Errno::EFAULT)
}

/// See [`const_cell`].
pub(crate) struct ConstCell<'a, T>(&'a mut *const T);

impl<T> niji_legacy::string_compat::Cursor for ConstCell<'_, T> {
    fn get(&self) -> usize {
        self.0.expose_provenance()
    }
    fn set(&mut self, addr: usize) {
        *self.0 = core::ptr::with_exposed_provenance(addr);
    }
}

/// See [`cell`].
pub(crate) struct PtrCell<'a, T>(&'a mut *mut T);

impl<T> PtrCell<'_, T> {
    /// The address of the C variable itself (`tdelete` reports it when the tree empties).
    pub(crate) fn var_addr(&self) -> usize {
        core::ptr::from_ref::<*mut T>(self.0).expose_provenance()
    }
}

impl<T> niji_legacy::string_compat::Cursor for PtrCell<'_, T> {
    fn get(&self) -> usize {
        self.0.expose_provenance()
    }
    fn set(&mut self, addr: usize) {
        *self.0 = core::ptr::with_exposed_provenance_mut(addr);
    }
}

/// `iconv`'s arguments, by what the call does.
pub(crate) enum IconvArgs<'a> {
    /// No input and no output buffer: back to the initial state.
    Reset,
    /// No input, an output buffer: write what returns the target to its initial state, then
    /// reset.
    Flush(IconvOut<'a>),
    /// Convert the input into the output.
    Convert(IconvIn<'a>, IconvOut<'a>),
}

/// `iconv`'s input: `*inbuf` and `*inbytesleft`.
pub(crate) struct IconvIn<'a> {
    ptr: &'a mut *mut i8,
    left: &'a mut usize,
    data: &'a [u8],
}

impl IconvIn<'_> {
    /// The bytes left to convert.
    pub(crate) fn bytes(&self) -> &[u8] {
        self.data
    }

    /// Record that `n` bytes were consumed.
    pub(crate) fn advance(&mut self, n: usize) {
        *self.ptr = self.ptr.wrapping_add(n);
        *self.left = self.left.saturating_sub(n);
    }
}

/// `iconv`'s output: `*outbuf` and `*outbytesleft` (absent: no room).
pub(crate) struct IconvOut<'a> {
    cells: Option<(&'a mut *mut i8, &'a mut usize)>,
    data: &'a mut [u8],
}

impl IconvOut<'_> {
    /// The room left.
    pub(crate) fn room(&mut self) -> &mut [u8] {
        self.data
    }

    /// Record that `n` bytes were written.
    pub(crate) fn advance(&mut self, n: usize) {
        if let Some((p, left)) = self.cells.as_mut() {
            **p = p.wrapping_add(n);
            **left = left.saturating_sub(n);
        }
    }
}

/// The buffers `iconv`'s pointer and count variables describe (spec §6.4): a NULL `inbuf` or
/// `*inbuf` is a reset, or a flush when an output buffer is given.
///
/// # Safety
/// `*inbuf` points to `*inbytesleft` readable bytes and `*outbuf` to `*outbytesleft` writable
/// bytes, distinct, not otherwise referenced during the call (the iconv contract).
// UNSAFE(slice): the caller's conversion buffers become slices.
#[allow(unsafe_code)]
pub(crate) unsafe fn iconv_args<'a>(inbuf: Option<&'a mut *mut i8>, inleft: Option<&'a mut usize>, outbuf: Option<&'a mut *mut i8>, outleft: Option<&'a mut usize>) -> KResult<IconvArgs<'a>> {
    let out_given = outbuf.as_ref().is_some_and(|p| !p.is_null());
    let input = match inbuf {
        Some(p) if !p.is_null() => p,
        _ if !out_given => return Ok(IconvArgs::Reset),
        _ => {
            // UNSAFE(slice): see the function's safety contract.
            #[allow(unsafe_code)]
            // SAFETY: the caller's contract.
            let out = unsafe { iconv_out(outbuf, outleft)? };
            return Ok(IconvArgs::Flush(out));
        }
    };
    let left = inleft.ok_or(Errno::EFAULT)?;
    // UNSAFE(slice): see the function's safety contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    let data = unsafe { buf((*input).cast_const().cast::<c_void>(), *left)? };
    // UNSAFE(slice): see the function's safety contract.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    let out = unsafe { iconv_out(outbuf, outleft)? };
    Ok(IconvArgs::Convert(IconvIn { ptr: input, left, data }, out))
}

/// `iconv`'s output buffer (no room when either pointer is NULL).
///
/// # Safety
/// As [`iconv_args`]: `*outbuf` points to `*outbytesleft` writable bytes.
// UNSAFE(slice): the caller's output buffer becomes a slice.
#[allow(unsafe_code)]
#[inline(always)]
unsafe fn iconv_out<'a>(outbuf: Option<&'a mut *mut i8>, outleft: Option<&'a mut usize>) -> KResult<IconvOut<'a>> {
    Ok(match (outbuf, outleft) {
        (Some(p), Some(n)) if !p.is_null() => {
            // UNSAFE(slice): see the function's safety contract.
            #[allow(unsafe_code)]
            // SAFETY: the caller's contract.
            let data = unsafe { buf_mut((*p).cast::<c_void>(), *n)? };
            IconvOut { cells: Some((p, n)), data }
        }
        _ => IconvOut { cells: None, data: &mut [] },
    })
}

/// An argz vector held in a caller's `(char *argz, size_t len)` variables.
pub(crate) struct ArgzVar<'a> {
    argz: &'a mut *mut i8,
    len: &'a mut usize,
}

/// The argz vector in `*argz`/`*len`.
///
/// # Safety
/// `*argz` is NULL with `*len == 0`, or a buffer of `*len` readable bytes from this allocator
/// (the argz contract), not otherwise referenced meanwhile. The variables themselves arrive as
/// references (D-X.8); the buffer they describe is what this view relies on.
// UNSAFE(slice): the caller's argz buffer becomes a slice; replacing it frees the old one.
#[allow(unsafe_code)]
pub(crate) unsafe fn argz<'a>(argz: Option<&'a mut *mut i8>, len: Option<&'a mut usize>) -> KResult<ArgzVar<'a>> {
    match (argz, len) {
        (Some(argz), Some(len)) => Ok(ArgzVar { argz, len }),
        _ => Err(Errno::EFAULT),
    }
}

/// The output variables of `argz_create`/`argz_create_sep` (their old contents are ignored).
pub(crate) struct ArgzOut<'a> {
    argz: &'a mut *mut i8,
    len: &'a mut usize,
}

/// See [`ArgzOut`] (the variables arrive as references, D-X.8).
pub(crate) fn argz_out<'a>(argz: Option<&'a mut *mut i8>, len: Option<&'a mut usize>) -> KResult<ArgzOut<'a>> {
    match (argz, len) {
        (Some(argz), Some(len)) => Ok(ArgzOut { argz, len }),
        _ => Err(Errno::EFAULT),
    }
}

impl ArgzOut<'_> {
    /// Store a new vector (a fresh caller-owned buffer; NULL when empty).
    pub(crate) fn set(self, new: &[u8]) -> KResult<()> {
        let fresh = if new.is_empty() { 0 } else { crate::caller_alloc::dup_bytes(new)? };
        *self.argz = core::ptr::with_exposed_provenance_mut(fresh);
        *self.len = new.len();
        Ok(())
    }
}

/// A caller's `mbstate_t` as its ABI bytes; `None` for NULL (the hidden-state forms).
pub(crate) fn state(ps: Option<&mut niji_abi::ctypes::mbstate_t>) -> Option<&mut [u8; 8]> {
    ps.map(|m| &mut m.bytes)
}

/// A read-only `mbstate_t` (`mbsinit`).
pub(crate) fn state_ref(ps: Option<&niji_abi::ctypes::mbstate_t>) -> Option<&[u8; 8]> {
    ps.map(|m| &m.bytes)
}

/// A required fixed-size C object (D-X.8: `Option<&mut T>`); NULL is `EFAULT`, which the
/// calls without an error channel turn into a diagnostic (S6).
pub(crate) fn req<T>(o: Option<T>) -> KResult<T> {
    o.ok_or(Errno::EFAULT)
}

/// A C truth value.
pub(crate) fn flag(v: i32) -> bool {
    v != 0
}

/// A `ssize_t` count; negative counts are empty (`swab`).
pub(crate) fn count(n: isize) -> usize {
    usize::try_from(n).unwrap_or(0)
}

/// `if_set` when the address is not NULL, else `if_null` (`setbuf`: a buffer means fully
/// buffered, NULL unbuffered).
pub(crate) fn flag_mode(addr: usize, if_set: i32, if_null: i32) -> i32 {
    if addr != 0 { if_set } else { if_null }
}

/// A fortify check for an element transfer (`__fread_chk`): `n` elements of `size` bytes must
/// fit in `destlen` bytes; otherwise `__chk_fail`.
pub(crate) fn chk_elements(n: usize, size: usize, destlen: usize) -> usize {
    match n.checked_mul(size) {
        Some(b) if b <= destlen => n,
        _ => crate::ret::chk_fail(),
    }
}

/// A C `int` count; negative counts are empty.
pub(crate) fn nonneg(n: i32) -> usize {
    usize::try_from(n).unwrap_or(0)
}

/// A `char` argument as a byte.
pub(crate) fn byte_c(c: i8) -> u8 {
    c.to_le_bytes()[0]
}

impl ArgzVar<'_> {
    /// The current bytes.
    pub(crate) fn bytes(&self) -> &[u8] {
        if self.argz.is_null() || *self.len == 0 || isize::try_from(*self.len).is_err() {
            return &[];
        }
        // UNSAFE(slice): see `argz`.
        #[allow(unsafe_code)]
        // SAFETY: the constructor's contract.
        unsafe {
            core::slice::from_raw_parts(self.argz.cast::<u8>(), *self.len)
        }
    }

    /// The buffer's address.
    pub(crate) fn base(&self) -> usize {
        self.argz.expose_provenance()
    }

    /// Replace the vector with `new` (a fresh caller-owned buffer; the old one is freed).
    pub(crate) fn replace(self, new: &[u8]) -> KResult<()> {
        let fresh = if new.is_empty() { 0 } else { crate::caller_alloc::dup_bytes(new)? };
        crate::caller_alloc::release(self.argz.expose_provenance());
        *self.argz = core::ptr::with_exposed_provenance_mut(fresh);
        *self.len = new.len();
        Ok(())
    }

    /// Replace with a vector built from the current bytes and base address.
    pub(crate) fn update(self, f: impl FnOnce(&[u8], usize) -> KResult<alloc::vec::Vec<u8>>) -> KResult<()> {
        let new = f(self.bytes(), self.base())?;
        self.replace(&new)
    }

}

/// A NULL-terminated array of C strings (`argz_create`'s `argv`) as texts.
///
/// # Safety
/// `argv` points to a NULL-terminated array of valid NUL-terminated strings.
// UNSAFE(slice): a C `char *const *` array and its strings become slices.
#[allow(unsafe_code)]
pub(crate) unsafe fn argv<'a>(argv: *const *mut i8) -> KResult<alloc::vec::Vec<&'a [u8]>> {
    let mut v = alloc::vec::Vec::new();
    if argv.is_null() || !argv.is_aligned() {
        return Err(Errno::EFAULT);
    }
    let mut i = 0usize;
    loop {
        // UNSAFE(slice): reading the array one entry at a time.
        #[allow(unsafe_code)]
        // SAFETY: entries up to the NULL terminator are readable (contract).
        let p = unsafe { argv.wrapping_add(i).read() };
        if p.is_null() {
            return Ok(v);
        }
        v.try_reserve(1).map_err(|_| Errno::ENOMEM)?;
        // UNSAFE(slice): each entry's text.
        #[allow(unsafe_code)]
        // SAFETY: each entry is a valid string (contract).
        let text = unsafe { crate::strz::strz(p.cast_const())? };
        // Capacity was reserved above, so this cannot allocate (S8).
        #[allow(clippy::disallowed_methods)]
        v.push(text);
        i = i.saturating_add(1);
    }
}

/// A writable array of `n` pointers (`argz_extract`'s `argv`).
///
/// # Safety
/// `p` is valid for writing `n` pointers.
// UNSAFE(slice): a C pointer array becomes a slice of addresses.
#[allow(unsafe_code)]
pub(crate) unsafe fn ptrs_mut(p: *mut *mut i8) -> CDest<usize> {
    CDest { p: p.cast::<usize>(), limit: None }
}

/// `n` writable `wchar_t` units at `p`, `None` for NULL (a measuring call).
///
/// # Safety
/// As for [`buf_w_mut`] when `p` is not NULL.
// UNSAFE(slice): as for `buf_w_mut`.
#[allow(unsafe_code)]
pub(crate) unsafe fn opt_buf_w_mut<'a>(p: *mut i32, n: usize) -> KResult<Option<&'a mut [i32]>> {
    if p.is_null() {
        return Ok(None);
    }
    // UNSAFE(slice): the caller's C contract covers this view.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    unsafe { buf_w_mut(p, n) }.map(Some)
}

/// `n` writable bytes at `p`, `None` for NULL (a measuring call).
///
/// # Safety
/// As for [`buf_mut`] when `p` is not NULL.
// UNSAFE(slice): as for `buf_mut`.
#[allow(unsafe_code)]
pub(crate) unsafe fn opt_buf_mut<'a>(p: *mut i8, n: usize) -> KResult<Option<&'a mut [u8]>> {
    if p.is_null() {
        return Ok(None);
    }
    // UNSAFE(slice): the caller's C contract covers this view.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    unsafe { buf_mut(p.cast(), n) }.map(Some)
}

/// A destination at `p`, `None` for NULL (the multibyte encoders' reset form).
///
/// # Safety
/// As for [`dest`].
// UNSAFE(slice): as for `dest`.
#[allow(unsafe_code)]
pub(crate) unsafe fn opt_dest<T, P>(p: *mut P) -> Option<CDest<T>> {
    (!p.is_null()).then_some(CDest { p: p.cast::<T>(), limit: None })
}

/// A fortified destination at `p` (at most `limit` units), `None` for NULL.
///
/// # Safety
/// As for [`dest_chk`].
// UNSAFE(slice): as for `dest_chk`.
#[allow(unsafe_code)]
pub(crate) unsafe fn opt_dest_chk<T, P>(p: *mut P, limit: usize) -> Option<CDest<T>> {
    (!p.is_null()).then_some(CDest { p: p.cast::<T>(), limit: Some(limit) })
}

/// A `wchar_t` argument as a code point (negative values become an invalid one).
pub(crate) fn wc(c: i32) -> u32 {
    u32::try_from(c).unwrap_or(u32::MAX)
}

impl niji_legacy::mb_compat::ReadAt<u8> for CText<'_> {
    fn read_at(&mut self, addr: usize, limit: usize) -> Option<&[u8]> {
        // One byte (`environ::getenv_many`'s first-byte test, once per environment entry): read it
        // directly, the byte `strz_n` would read first, instead of a `strnlen` call (~20
        // instructions per entry).
        if limit == 1 && addr != 0 {
            // UNSAFE(slice): see `ctext`.
            #[allow(unsafe_code)]
            // SAFETY: the constructor's contract (read-only here): `addr` is a string, so its
            // first byte (its NUL when it is empty) is readable.
            let b = unsafe { core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<u8>(addr), 1) };
            return b.get(..usize::from(b.first() != Some(&0)));
        }
        // UNSAFE(slice): see `ctext`.
        #[allow(unsafe_code)]
        // SAFETY: the constructor's contract (read-only here).
        let t = unsafe { crate::strz::strz_n(core::ptr::with_exposed_provenance(addr), limit) };
        t.ok()
    }
}

impl niji_legacy::mb_compat::ReadAt<i32> for CText<'_> {
    fn read_at(&mut self, addr: usize, limit: usize) -> Option<&[i32]> {
        // UNSAFE(slice): see `ctext`.
        #[allow(unsafe_code)]
        // SAFETY: the constructor's contract (read-only here).
        let t = unsafe { crate::strz::wcsz_n(core::ptr::with_exposed_provenance(addr), limit) };
        t.ok()
    }
}

impl niji_legacy::prng_global::CMem for CText<'_> {
    fn bytes(&mut self, addr: usize, len: usize) -> Option<&mut [u8]> {
        // UNSAFE(slice): see `ctext`.
        #[allow(unsafe_code)]
        // SAFETY: the constructor's contract (a state buffer the caller handed over).
        let b = unsafe { buf_mut(core::ptr::with_exposed_provenance_mut(addr), len) };
        b.ok()
    }
}

impl niji_legacy::search_c::CWords for CText<'_> {
    fn word(&self, addr: usize, i: usize) -> usize {
        let at = addr.wrapping_add(i.wrapping_mul(size_of::<usize>()));
        // UNSAFE(slice): see `ctext`.
        #[allow(unsafe_code)]
        // SAFETY: the constructor's contract (a node, segment or element the caller handed over).
        let b = unsafe { buf(core::ptr::with_exposed_provenance(at), size_of::<usize>()) };
        b.ok().and_then(|b| <[u8; 8]>::try_from(b).ok()).map_or(0, usize::from_ne_bytes)
    }
    fn set_word(&mut self, addr: usize, i: usize, v: usize) {
        let at = addr.wrapping_add(i.wrapping_mul(size_of::<usize>()));
        // UNSAFE(slice): see `ctext`.
        #[allow(unsafe_code)]
        // SAFETY: the constructor's contract.
        let b = unsafe { buf_uninit(core::ptr::with_exposed_provenance_mut(at), size_of::<usize>()) };
        if let Ok(b) = b {
            copy_to_uninit(b, &v.to_ne_bytes());
        }
    }
    fn alloc(&mut self, words: usize) -> Option<usize> {
        let p = crate::caller_alloc::calloc(words, size_of::<usize>());
        (!p.is_null()).then(|| p.expose_provenance())
    }
    fn free(&mut self, addr: usize) {
        crate::caller_alloc::release(addr);
    }
    fn text(&self, addr: usize) -> &[u8] {
        // UNSAFE(slice): see `ctext`.
        #[allow(unsafe_code)]
        // SAFETY: the constructor's contract (a key the caller stored).
        let t = unsafe { crate::strz::strz(core::ptr::with_exposed_provenance(addr)) };
        t.unwrap_or(&[])
    }
    fn text_prefix(&self, addr: usize, limit: usize) -> &[u8] {
        // UNSAFE(slice): see `ctext`.
        #[allow(unsafe_code)]
        // SAFETY: the constructor's contract (an entry the caller stored; at most `limit` bytes).
        let t = unsafe { crate::strz::strz_n(core::ptr::with_exposed_provenance(addr), limit) };
        t.unwrap_or(&[])
    }
    fn env_find(&self, env: usize, name: &[u8]) -> Option<(usize, usize)> {
        self.env_find_end(env, name).ok()
    }
    /// The C layer's one-pass scanner (`getenv`'s, in the copy that also answers the slot it
    /// stopped at) gives the entry's index, or on a miss the entry count, with no second pass
    /// over the pointers (a separate pointer pass and re-compare costs a quarter of a small
    /// environment's `putenv`). The scanner compares `name=` itself.
    fn env_find_end(&self, env: usize, name: &[u8]) -> Result<(usize, usize), usize> {
        if env == 0 || name.is_empty() || name.contains(&0) {
            return niji_legacy::environ::find_scan(env, name, self).ok_or_else(|| niji_legacy::environ::count(env, self));
        }
        // UNSAFE(extern): scans the process environment array in assembly.
        #[allow(unsafe_code)]
        // UNSAFE(extern) SAFETY: `env` is a NULL-terminated array of C strings and `name` is a live NUL-free slice.
        let r = unsafe { ffi::niji_machine_env_slot(core::ptr::with_exposed_provenance(env), name.as_ptr(), name.len()) };
        // The stop slot is in the array at or after `env`, a whole number of pointers on.
        let i = r.slot.wrapping_sub(env).checked_div(size_of::<usize>()).unwrap_or(0);
        if r.entry == 0 { Err(i) } else { Ok((i, r.entry)) }
    }
}

/// The value behind a reference (`lsearch` reads `*nmemb` before updating it).
pub(crate) fn copy<T: Copy>(r: &T) -> T {
    *r
}

/// `n` readable elements of `size` bytes at `p` (`bsearch`, `lfind`).
///
/// # Safety
/// `p` is valid for reading `n * size` bytes.
// UNSAFE(slice): a C array of opaque elements becomes a byte slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn elements<'a>(p: *const c_void, n: usize, size: usize) -> KResult<&'a [u8]> {
    let bytes = n.checked_mul(size).ok_or(Errno::EINVAL)?;
    // SAFETY: the caller's contract, for `bytes` bytes.
    unsafe { buf(p, bytes) }
}

/// `n + 1` writable elements of `size` bytes at `p` (`lsearch`: room for one more).
///
/// # Safety
/// `p` is valid for writing `(n + 1) * size` bytes, not otherwise referenced.
// UNSAFE(slice): as for `elements_mut`, one element longer.
#[allow(unsafe_code)]
pub(crate) unsafe fn elements_room<'a>(p: *mut c_void, n: usize, size: usize) -> KResult<&'a mut [u8]> {
    let n = n.checked_add(1).ok_or(Errno::EINVAL)?;
    // SAFETY: the caller's contract.
    unsafe { elements_mut(p, n, size) }
}

/// Zero `len` bytes at `addr` (a block the heap just handed out: `calloc`).
///
/// # Safety
/// `addr` is a live heap block of at least `len` bytes that nothing references.
// UNSAFE(slice): a fresh heap block becomes a byte slice to clear.
#[allow(unsafe_code)]
pub(crate) unsafe fn zero_at(addr: usize, len: usize) {
    // UNSAFE(slice): a fresh heap block becomes a write-only slice to clear.
    #[allow(unsafe_code)]
    // SAFETY: the caller's contract.
    if let Ok(b) = unsafe { buf_uninit(core::ptr::with_exposed_provenance_mut(addr), len) } {
        fill_uninit(b, 0);
    }
}

/// Zero `buf` so that the stores survive every optimisation, without requiring prior initialization.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn secure_zero_uninit(buf: &mut [MaybeUninit<u8>]) {
    buf.fill(MaybeUninit::new(0));
    // UNSAFE(extern) SAFETY: `niji_machine_barrier` is an opaque compiler barrier that never dereferences `p`.
    unsafe { ffi::niji_machine_barrier(buf.as_ptr().cast::<u8>()) };
}

/// Zero `buf` so that the stores survive every optimisation (D-X.11, D-4.9): the one
/// implementation of `niji_secure_zero` (which `explicit_bzero` and `__explicit_bzero_chk`
/// call) and of the heap's wiping of secure blocks. The bytes are stored as zero in Rust, then
/// their address goes to the C layer's barrier (`csys/src/machine/barrier.S`): an
/// assembly function, so no optimiser sees into it, not even under LTO. To the compiler the
/// call may read the whole object the pointer reaches, so every zero store before it is live
/// and is performed, in full, before the call; the barrier then returns without touching
/// memory.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn secure_zero(buf: &mut [u8]) {
    bytes::wipe(buf, |w|
        // UNSAFE(extern) SAFETY: `niji_machine_barrier` is an opaque compiler barrier that never dereferences `p`.
        unsafe { ffi::niji_machine_barrier(w.as_ptr()) });
}

/// Copy `len` bytes between two distinct memory blocks (an obstack object moving to a new
/// chunk) with the copy kernel `memcpy` uses (the generic slice copy costs about 226
/// instructions for a 128-byte move).
///
/// # Safety
/// Both are live blocks of at least `len` bytes, `from` readable and `to` writable, that
/// nothing else references during the copy (the kernel would also handle an overlap).
// UNSAFE(slice): the validated entry to the copy kernel.
#[allow(unsafe_code)]
pub(crate) unsafe fn copy_at(from: usize, to: usize, len: usize) {
    if len == 0 {
        // Nothing moves; neither address is touched (as the slice copy did).
        return;
    }
    // UNSAFE(slice) SAFETY: the caller's contract: `to` valid for writing and `from` for reading `len` bytes.
    unsafe {
        crate::hot::move_bytes(core::ptr::with_exposed_provenance_mut(to), core::ptr::with_exposed_provenance(from), len);
    }
}
