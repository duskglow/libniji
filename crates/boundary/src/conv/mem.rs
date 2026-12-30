//! Raw memory copy, fill, move, compare, and search conversions (category `slice`).

use core::ffi::{c_int, c_void};
use core::mem::MaybeUninit;
use core::sync::atomic::AtomicI32;

use niji::bytes::{self, Unit};
use niji_kernel::errno::{Errno, KResult};

use crate::ffi;

use super::text::byte;

/// Move one `T` from `s + off` to `d + off` (unaligned).
///
/// # Safety
/// `s + off` readable and `d + off` writable for `size_of::<T>()` bytes, not overlapping.
// UNSAFE(slice): one raw read and one raw write inside the regions of `fresh_copy_z`.
#[allow(unsafe_code)]
#[inline(always)]
unsafe fn mv<T: Copy>(d: *mut u8, s: *const u8, off: usize) {
    // UNSAFE(slice): a short raw copy of the fresh duplicate.
    // SAFETY: the function's contract.
    let v = unsafe { s.wrapping_add(off).cast::<T>().read_unaligned() };
    // UNSAFE(slice): a short raw copy of the fresh duplicate.
    // SAFETY: the function's contract.
    unsafe { d.wrapping_add(off).cast::<T>().write_unaligned(v) }
}

/// Copy `n <= 16` bytes with at most three (overlapping) moves of one width.
///
/// # Safety
/// `s` readable and `d` writable for `n` bytes, not overlapping each other; `n <= 16`.
// UNSAFE(slice): the moves stay inside `0..n` of the two regions of `fresh_copy_z`.
#[allow(unsafe_code)]
#[inline(always)]
// TIER(fresh_copy_z): branchless <=16-byte overlapping copy for short string duplicates.
pub(super) unsafe fn small_copy(d: *mut u8, s: *const u8, n: usize) {
    if n >= 8 {
        // UNSAFE(slice): a short raw copy of the fresh duplicate.
        // SAFETY: n >= 8: both 8-byte windows lie in 0..n.
        unsafe { mv::<u64>(d, s, 0) };
        // UNSAFE(slice): a short raw copy of the fresh duplicate.
        // SAFETY: as above.
        unsafe { mv::<u64>(d, s, n.wrapping_sub(8)) };
    } else if n >= 4 {
        // UNSAFE(slice): a short raw copy of the fresh duplicate.
        // SAFETY: 4 <= n < 8: both 4-byte windows lie in 0..n.
        unsafe { mv::<u32>(d, s, 0) };
        // UNSAFE(slice): a short raw copy of the fresh duplicate.
        // SAFETY: as above.
        unsafe { mv::<u32>(d, s, n.wrapping_sub(4)) };
    } else if n != 0 {
        // UNSAFE(slice): a short raw copy of the fresh duplicate.
        // SAFETY: 1 <= n < 4: offsets 0, n / 2 and n - 1 lie in 0..n.
        unsafe { mv::<u8>(d, s, 0) };
        // UNSAFE(slice): a short raw copy of the fresh duplicate.
        // SAFETY: as above.
        unsafe { mv::<u8>(d, s, n >> 1) };
        // UNSAFE(slice): a short raw copy of the fresh duplicate.
        // SAFETY: as above.
        unsafe { mv::<u8>(d, s, n.wrapping_sub(1)) };
    }
}

/// Run `f` with the `errno` cell `__errno_location` returned, scoping the borrow strictly to `f`.
///
/// Proof: the C ABI (spec Appendix C.9) guarantees a valid, aligned `int` for the calling
/// thread's lifetime; it is only ever accessed as an atomic here.
#[inline]
pub(crate) fn with_errno_cell<R>(p: *mut i32, f: impl FnOnce(&AtomicI32) -> R) -> Option<R> {
    if p.is_null() || !p.is_aligned() {
        return None;
    }
    // UNSAFE(slice): the C library's per-thread cell becomes a scoped reference.
    #[allow(unsafe_code)]
    // SAFETY: non-NULL and aligned (checked); `AtomicI32` has the layout of `i32`.
    let cell = unsafe { AtomicI32::from_ptr(p) };
    Some(f(cell))
}

/// Copy `src` into the start of `dst`; returns the units copied (the shorter length). The two
/// are disjoint by construction (a `&mut` and a `&`). Below [`LOOPS_ONLY_BELOW`] bytes the
/// `niji-mem` loops run; from [`LOOPS_ONLY_BELOW`] bytes on [`copy_large`] selects AVX2, ERMS,
/// or SSE2.
pub fn copy_units<T: Unit>(dst: &mut [T], src: &[T]) -> usize {
    let n = dst.len().min(src.len());
    let bytes = n.saturating_mul(size_of::<T>());
    if bytes < LOOPS_ONLY_BELOW {
        return bytes::copy(dst, src);
    }
    // UNSAFE(slice): `dst` and `src` are valid disjoint slices of at least `bytes` bytes.
    #[allow(unsafe_code)]
    // SAFETY: `bytes >= LOOPS_ONLY_BELOW == AVX2_COPY_MIN`, disjoint by `&mut` and `&`.
    unsafe {
        copy_large(dst.as_mut_ptr().cast(), src.as_ptr().cast(), bytes);
    }
    n
}

/// Disjoint copy of `bytes >= LOOPS_ONLY_BELOW` bytes from `s` to `d`, kept out of line so that
/// small copies pay none of the path choice.
///
/// # Safety
/// `bytes >= crate::cpu::AVX2_COPY_MIN`, and `d` and `s` are non-NULL, disjoint, and valid for
/// writing and reading `bytes` bytes respectively.
// UNSAFE(slice): dispatches raw disjoint regions to the machine copy kernels.
#[allow(unsafe_code)]
#[inline(never)]
unsafe fn copy_large(d: *mut c_void, s: *const c_void, bytes: usize) {
    const { assert!(LOOPS_ONLY_BELOW >= crate::cpu::AVX2_COPY_MIN) };
    let (da, sa) = (d.addr(), s.addr());
    if bytes < crate::cpu::AVX2_COPY_END && crate::cpu::copy_avx2() && crate::dispatch::avx2() {
        if crate::hot::avx2_erms(da, sa, bytes) {
            let _ =
                // UNSAFE(extern) SAFETY: source and destination regions are valid for `n` bytes and meet the kernel's size/CPU preconditions.
                unsafe { ffi::niji_machine_copy_erms_a64(d.cast(), s.cast(), bytes) };
        } else {
            // UNSAFE(extern) SAFETY: source and destination regions are valid for `n` bytes and meet the kernel's size/CPU preconditions.
            unsafe { ffi::niji_machine_copy_avx2(d.cast(), s.cast(), bytes) };
        }
        return;
    }
    let k = if bytes >= crate::cpu::copy_erms_min() && crate::cpu::erms() {
        crate::hot::erms_kernel(da, sa, bytes)
    } else {
        crate::hot::Bulk::Sse2
    };
    if k == crate::hot::Bulk::ErmsA64 {
        let _ =
            // UNSAFE(extern) SAFETY: source and destination regions are valid for `n` bytes and meet the kernel's size/CPU preconditions.
            unsafe { ffi::niji_machine_copy_erms_a64(d.cast(), s.cast(), bytes) };
    } else if k == crate::hot::Bulk::Erms {
        // UNSAFE(extern) SAFETY: source and destination regions are valid for `n` bytes and meet the kernel's size/CPU preconditions.
        unsafe { ffi::niji_machine_copy_erms(d.cast(), s.cast(), bytes) };
    } else if crate::cpu::copy_avx2() && crate::dispatch::avx2() {
        // UNSAFE(extern) SAFETY: source and destination regions are valid for `n` bytes and meet the kernel's size/CPU preconditions.
        unsafe { ffi::niji_machine_copy_avx2(d.cast(), s.cast(), bytes) };
    } else {
        let _ =
            // UNSAFE(extern) SAFETY: source and destination regions are valid for `n` bytes and meet the kernel's size/CPU preconditions.
            unsafe { ffi::niji_machine_move_sse2(d.cast(), s.cast(), bytes) };
    }
}

/// Below this many bytes every copy takes the forward loops.
const LOOPS_ONLY_BELOW: usize = 128;

/// Bytes above which `rep movsb` is used whatever the placement: beyond the largest size
/// measured. On Haswell the slow placements stay slow up to 64 KiB: 16 KiB at
/// +16 bytes took 1045 ns against 344 for the loops.
const ERMS_ANY_PLACEMENT: usize = 65_537;

/// Whether `rep movsb` is fast for `n` bytes to `dst` from `src`. It is not when the destination
/// starts less than 512 bytes after the source, modulo 4 KiB, at a distance that is not a
/// multiple of 32, and the copy is 64 KiB or shorter: measured on Haswell (Xeon
/// E5-2697 v3), 4 KiB at +16 bytes took 345 ns against 83 ns for the loops (glibc: 49), 2 KiB
/// 194 against 47, 512 bytes 50 against 14, 16 KiB 1045 against 344; at multiples of 32
/// (0 included) the reference library and `rep movsb` agree. Such copies use the loops.
pub(crate) fn erms_placement_ok(dst: usize, src: usize, n: usize) -> bool {
    let d = dst.wrapping_sub(src) & 4095;
    n >= ERMS_ANY_PLACEMENT || d >= 512 || d & 31 == 0
}

/// The native interface's text output (D-X.10): `src` is copied into the start of `out` only if
/// it fits whole, and its length is returned either way, so a caller whose buffer was too small
/// learns the size it needs and nothing partial is ever delivered.
pub(crate) fn copy_out(src: &[u8], out: &mut [u8]) -> usize {
    if let Some(dst) = out.get_mut(..src.len()) {
        copy_units(dst, src);
    }
    src.len()
}

/// Set `n` bytes at `d` to `v` without requiring prior initialization or forming `&mut [u8]`.
///
/// # Safety
/// `n == 0`, or `d` is non-NULL and valid for writing `n` bytes (`n <= isize::MAX`), not
/// otherwise referenced during the call.
// UNSAFE(slice): writes raw memory through the hot and machine fill kernels.
#[allow(unsafe_code)]
pub(crate) unsafe fn fill_bytes_raw(d: *mut u8, v: u8, n: usize) {
    if n == 0 {
        return;
    }
    if crate::cpu::fill_window_now().takes_erms(n) && crate::cpu::erms() {
        let head = d.addr().wrapping_neg() & 63;
        let lead = head.min(n);
        if lead != 0 {
            // UNSAFE(slice): aligned-head prefix of `1..=63` bytes inside `d..d+n`.
            #[allow(unsafe_code)]
            // SAFETY: `1 <= lead <= 63 <= SMALL_MAX`, inside `d..d+n`.
            unsafe {
                crate::hot::fill_small_raw(d, v, lead);
            }
        }
        // UNSAFE(extern) SAFETY: destination region is valid for writing `n` bytes and meets the kernel's size/CPU preconditions.
        unsafe { ffi::niji_machine_fill_erms(d.wrapping_add(lead), i32::from(v), n.wrapping_sub(lead)) };
    } else if n > 128 && crate::dispatch::avx2() {
        let _ =
            // UNSAFE(extern) SAFETY: destination region is valid for writing `n` bytes and meets the kernel's size/CPU preconditions.
            unsafe { ffi::niji_machine_fill_avx2(d, i32::from(v), n) };
    } else if n > 128 {
        let _ =
            // UNSAFE(extern) SAFETY: destination region is valid for writing `n` bytes and meets the kernel's size/CPU preconditions.
            unsafe { ffi::niji_machine_fill_sse2(d, i32::from(v), n) };
    } else {
        // UNSAFE(slice): `1 <= n <= 128 == SMALL_MAX` bytes inside `d..d+n`.
        #[allow(unsafe_code)]
        // SAFETY: `1 <= n <= SMALL_MAX`, valid per the function's contract.
        unsafe {
            crate::hot::fill_small_raw(d, v, n);
        }
    }
}

/// Set every byte of `dst` to `v` (`memset`).
pub fn fill(dst: &mut [u8], v: u8) {
    // UNSAFE(slice): `dst` is valid for writing `dst.len()` bytes.
    #[allow(unsafe_code)]
    // SAFETY: `dst` is a valid exclusive slice.
    unsafe {
        fill_bytes_raw(dst.as_mut_ptr(), v, dst.len());
    }
}

/// Set every byte of write-only `dst` to `v` without requiring prior initialization.
pub(crate) fn fill_uninit(dst: &mut [MaybeUninit<u8>], v: u8) {
    // UNSAFE(slice): `dst` is valid for writing `dst.len()` bytes.
    #[allow(unsafe_code)]
    // SAFETY: `dst` is a valid exclusive `MaybeUninit<u8>` slice.
    unsafe {
        fill_bytes_raw(dst.as_mut_ptr().cast::<u8>(), v, dst.len());
    }
}

/// Copy `src` into the start of write-only `dst`; returns the bytes copied.
pub(crate) fn copy_to_uninit(dst: &mut [MaybeUninit<u8>], src: &[u8]) -> usize {
    let n = dst.len().min(src.len());
    if n != 0 {
        // UNSAFE(slice): `dst` and `src` are valid disjoint slices of at least `n` bytes.
        #[allow(unsafe_code)]
        // SAFETY: `n <= dst.len()` and `n <= src.len()`, non-overlapping by Rust aliasing rules.
        unsafe {
            move_bytes_raw(dst.as_mut_ptr().cast::<c_void>(), src.as_ptr().cast::<c_void>(), n);
        }
    }
    n
}

/// Swap adjacent byte pairs from `src` into write-only `dst` (`swab`); an odd final byte is dropped.
pub(crate) fn swap_pairs_uninit(dst: &mut [MaybeUninit<u8>], src: &[u8]) {
    for (d, s) in dst.as_chunks_mut::<2>().0.iter_mut().zip(src.as_chunks::<2>().0.iter()) {
        let ([d0, d1], [s0, s1]) = (d, s);
        d0.write(*s1);
        d1.write(*s0);
    }
}

/// Set every unit of write-only `dst` to `v` (`wmemset`).
pub(crate) fn fill_w_uninit(dst: &mut [MaybeUninit<i32>], v: i32) {
    dst.fill(MaybeUninit::new(v));
}

/// How common a byte is in text, high = common (the pair scanner prefers the rarest bytes of the
/// needle after its first and last have produced a false candidate).
pub(crate) fn commonness(b: u8) -> u8 {
    match b {
        b' ' => 255,
        b'e' => 250,
        b't' => 245,
        b'a' | b'o' | b'i' | b'n' => 235,
        b's' | b'h' | b'r' => 225,
        b'd' | b'l' | b'u' | b'c' | b'm' => 210,
        b'j' | b'k' | b'q' | b'x' | b'z' | b'v' | b'b' | b'p' | b'y' | b'g' | b'f' | b'w' => 160,
        b'.' | b',' | b'-' | b'_' | b'/' | b'\n' | b'\t' | b'=' | b'(' | b')' | b':' | b'\'' | b'"' | 0 => 150,
        b'0'..=b'9' => 130,
        b'A'..=b'Z' => 120,
        _ => 40,
    }
}

/// The offsets `o0 < o1` of the two rarest bytes of `needle` (at least two bytes), each byte
/// ranked after `key` (the fold of a case-insensitive search).
fn rare_pair(needle: &[u8], key: impl Fn(u8) -> u8) -> (usize, usize) {
    rare_pair_by(needle, |c| commonness(key(c)))
}

/// The positions (ascending) of the two units of `needle` (two or more units) with the lowest
/// `rank` (ties to the earlier unit): `rare_pair`, and `strz::find_str` / `find_wcs`.
pub(crate) fn rare_pair_by<T: Copy>(needle: &[T], rank: impl Fn(T) -> u8) -> (usize, usize) {
    let (mut a, mut b) = ((u16::MAX, 0usize), (u16::MAX, 1usize));
    for (i, &c) in needle.iter().enumerate() {
        let r = u16::from(rank(c));
        if r < a.0 {
            b = a;
            a = (r, i);
        } else if r < b.0 {
            b = (r, i);
        }
    }
    (a.1.min(b.1), a.1.max(b.1))
}

/// The first occurrence of `needle` in `hay` (`memmem`, `strstr`, the regex literal prefilter):
/// the same answer as `bytes::find_seq` with the identity fold (an empty needle matches at 0),
/// found by the C layer's pair scanner (D-4.28): it names each position where two
/// bytes of the needle (first and last; after a false candidate its two rarest) both match (32
/// positions per step on AVX2, 16 on SSE2) and Rust compares the whole needle there, so a wrong
/// answer needs both a scanner bug and a missed candidate. Fewer than 16 positions are checked by
/// `memchr` for the first byte and a compare. Work spent on candidates that fail is counted, and
/// past a linear bound the rest goes to `bytes::find_seq` (the worst case stays linear).
pub fn find_slice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    find_core(hay, needle, false)
}

/// `commonness` of a wide unit: a unit above 255 counts as rare (0), as for `wcsstr`'s candidates.
pub(crate) fn unit_commonness(u: i32) -> u8 {
    u8::try_from(u).map_or(0, commonness)
}

/// Whether `l`'s byte `tolower` is exactly the ASCII fold (A-Z to a-z, every other byte itself):
/// true for the C, POSIX and UTF-8 locales (a byte of 0x80 and up is no character alone). The
/// answer for the last locale asked is cached (a pointer, low bit = answer), so a call costs one
/// load and compare; a racing store of another locale only costs a recomputation.
fn ascii_fold(l: &'static niji::locale::Locale) -> bool {
    use core::sync::atomic::{AtomicUsize, Ordering};
    // MEMO(locale pointer): caches whether the last queried locale has an exact ASCII tolower fold.
    static LAST: AtomicUsize = AtomicUsize::new(0);
    let key = core::ptr::from_ref(l).addr();
    let seen = LAST.load(Ordering::Relaxed);
    if seen != 0 && (seen & !1) == (key & !1) {
        return (seen & 1) == 1;
    }
    let ok = (0..=255u8).all(|b| niji::ctype::to_lower(b, l) == b.to_ascii_lowercase());
    LAST.store((key & !1) | usize::from(ok), Ordering::Relaxed);
    ok
}

/// `strcasestr`'s search: the first position where `needle` matches `hay` under the locale's
/// byte fold (`locale::lower`). In a locale whose fold is the ASCII fold the pair scanner finds
/// candidates (an ASCII letter of the pair matches both cases: `niji_machine_pairscan_ci`) and
/// the compare at each is `eq_ignore_ascii_case`; any other locale takes `bytes::find_seq` with
/// the locale's fold. Same candidate policy, verification and linear bound as `find_slice`.
pub fn find_slice_ci(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let l = crate::locale::current();
    if ascii_fold(l) {
        find_core(hay, needle, true)
    } else {
        bytes::find_seq(hay, needle, crate::locale::lower(l))
    }
}

/// `find_slice` (`ci` false) and `find_slice_ci` under the ASCII fold (`ci` true).
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
fn find_core(hay: &[u8], needle: &[u8], ci: bool) -> Option<usize> {
    let (Some(&b0), Some(&b1)) = (needle.first(), needle.last()) else { return Some(0) };
    let m = needle.len();
    let count = hay.len().checked_sub(m)?.saturating_add(1);
    let fold = |c: u8| if ci { c.to_ascii_lowercase() } else { c };
    if m == 1 {
        return if ci { hay.iter().position(|&c| fold(c) == fold(b0)) } else { crate::strz::find_in(hay, b0) };
    }
    let last = m.saturating_sub(1);
    // The candidate at `at`: the whole needle there (a writer may have changed the scanned bytes).
    let hit = |at: usize| match hay.get(at..at.saturating_add(m)) {
        Some(w) => {
            if ci {
                w.eq_ignore_ascii_case(needle)
            } else {
                w == needle
            }
        }
        None => false,
    };
    let mut from = 0usize;
    if count >= 16 {
        crate::cpu::ready();
        let (mut o0, mut o1) = (0usize, last);
        let mut tuned = false;
        let mut wasted = 0usize;
        while count.saturating_sub(from) >= 16 {
            let rest = count.saturating_sub(from);
            let h = hay.get(from.saturating_add(o0)..)?;
            let (c0, c1) = (needle.get(o0).copied()?, needle.get(o1).copied()?);
            let off = o1.saturating_sub(o0);
            let i = if ci {
                let flags = match (c0.is_ascii_alphabetic(), c1.is_ascii_alphabetic()) {
                    (false, false) => 0,
                    (true, false) => 1,
                    (false, true) => 2,
                    (true, true) => 3,
                };
                // UNSAFE(extern) SAFETY: pointers and bounds satisfy the string/memory scanner's preconditions and CPU feature checks.
                unsafe { ffi::niji_machine_pairscan_ci(h.as_ptr(), rest, off, i32::from(fold(c0)), i32::from(fold(c1)), flags) }
            } else {
                // UNSAFE(extern) SAFETY: pointers and bounds satisfy the string/memory scanner's preconditions and CPU feature checks.
                unsafe { ffi::niji_machine_pairscan(h.as_ptr(), rest, off, i32::from(c0), i32::from(c1)) }
            };
            if i >= rest {
                if i == rest {
                    return None;
                }
                crate::strz::scanner_fault();
            }
            let at = from.saturating_add(i);
            if hit(at) {
                return Some(at);
            }
            from = at.saturating_add(1);
            wasted = wasted.saturating_add(m);
            if wasted > from.saturating_mul(4).saturating_add(256) {
                return hay.get(from..).and_then(|w| bytes::find_seq(w, needle, fold)).map(|k| from.saturating_add(k));
            }
            if !tuned {
                tuned = true;
                (o0, o1) = rare_pair(needle, fold);
            }
        }
    }
    // Fewer than 16 positions left: the first byte by the bounded `memchr` scanner, then the rest.
    let mut at = from;
    while at < count {
        let w = hay.get(at..count)?;
        let p = at.saturating_add(if ci { w.iter().position(|&c| fold(c) == fold(b0))? } else { crate::strz::find_in(w, b0)? });
        if hay.get(p.saturating_add(last)).is_some_and(|&c| fold(c) == fold(b1)) && hit(p) {
            return Some(p);
        }
        at = p.saturating_add(1);
    }
    None
}

/// `memcmp`'s order of `a` and `b` (equal lengths in every caller; a longer slice is compared
/// over the shorter length, then by length). The C layer finds the first difference; the check
/// here confirms the bytes there differ (`settle_compare`), and the order comes from those two
/// bytes.
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub fn compare(a: &[u8], b: &[u8]) -> core::cmp::Ordering {
    crate::cpu::ready();
    let n = a.len().min(b.len());
    let i =
        // UNSAFE(extern) SAFETY: both input buffers are readable for `n` bytes under the caller's contract.
        unsafe { ffi::niji_machine_memcmp(a.as_ptr(), b.as_ptr(), n) };
    settle_compare(a, b, i)
}

/// Check the answer `i` the `memcmp` scanner gave for `a` and `b` (D-4.21): past the shorter
/// length is a scanner bug and aborts; equal bytes at `i` were changed by a writer during the
/// call, so the rest is compared once more and that pass's own reads decide the order.
#[inline]
pub(crate) fn settle_compare(a: &[u8], b: &[u8], i: usize) -> core::cmp::Ordering {
    let n = a.len().min(b.len());
    if i == n {
        return a.len().cmp(&b.len());
    }
    match (a.get(i), b.get(i)) {
        (Some(x), Some(y)) if i < n => {
            if x != y {
                x.cmp(y)
            } else {
                rescan_compare(a, b, i)
            }
        }
        _ => crate::strz::scanner_fault(),
    }
}

/// `settle_compare`'s rescan: the order of the first bytes after `i` that differ, else by length.
#[cold]
#[inline(never)]
fn rescan_compare(a: &[u8], b: &[u8], i: usize) -> core::cmp::Ordering {
    crate::strz::note_rescan();
    a.iter().zip(b).skip(i.saturating_add(1)).find(|(x, y)| x != y).map_or_else(|| a.len().cmp(&b.len()), |(x, y)| x.cmp(y))
}

/// Move `n` units from `s` to `d` (`memmove`, and `memcpy` per D-4.2): the units moved.
///
/// No value wider than two words is built on this path (D-4.13): the compiler lowers wider
/// copies to calls to `memcpy`, which in the products is this function's own caller. So the
/// regions go to `niji::bytes` as slices (passed in registers), never as a `Move`.
///
/// # Safety
/// `d` is valid for writing and `s` for reading `n` units, and nothing else references them
/// during the call (the `memmove` contract).
// UNSAFE(slice): two C regions become slices; overlap decides between two views and one.
#[allow(unsafe_code)]
pub(crate) unsafe fn move_units<T: Unit>(d: *mut c_void, s: *const c_void, n: usize) -> KResult<usize> {
    let bytes = n.checked_mul(size_of::<T>()).filter(|b| isize::try_from(*b).is_ok()).ok_or(Errno::EFAULT)?;
    if n == 0 {
        return Ok(0);
    }
    if d.is_null() || s.is_null() || !d.cast::<T>().is_aligned() || !s.cast::<T>().is_aligned() {
        return Err(Errno::EFAULT);
    }
    // UNSAFE(slice): the regions after the checks.
    // SAFETY: the caller's contract; n > 0, both non-NULL and aligned, `bytes` = n units.
    Ok(unsafe { move_regions(d, s, n, bytes) })
}

/// Overlap-safe raw copy of `bytes` bytes from `s` to `d` without forming slices.
///
/// # Safety
/// `bytes == 0`, or `d` is non-NULL and valid for writing and `s` is non-NULL and valid for
/// reading `bytes` bytes (`bytes <= isize::MAX`), not otherwise referenced during the call.
// UNSAFE(slice): moves raw memory through the hot and machine copy kernels without aliasing views.
#[allow(unsafe_code)]
pub(crate) unsafe fn move_bytes_raw(d: *mut c_void, s: *const c_void, bytes: usize) {
    let (da, sa) = (d.addr(), s.cast::<u8>().addr());
    if bytes == 0 || da == sa {
        return;
    }
    if bytes < crate::cpu::AVX2_COPY_MIN {
        // UNSAFE(slice): `1 <= bytes < 128 <= SMALL_MAX`, overlap-safe and alignment-free.
        #[allow(unsafe_code)]
        // SAFETY: the function's contract covers `bytes` bytes at `d` and `s`.
        unsafe {
            crate::hot::move_small_raw(d.cast::<u8>(), s.cast::<u8>(), bytes);
        }
        return;
    }
    let disjoint = da.wrapping_sub(sa) >= bytes && sa.wrapping_sub(da) >= bytes;
    if disjoint {
        // UNSAFE(slice): disjoint regions of at least `AVX2_COPY_MIN` bytes.
        #[allow(unsafe_code)]
        // SAFETY: `bytes >= AVX2_COPY_MIN`, disjoint (checked), valid per contract.
        unsafe {
            copy_large(d, s, bytes);
        }
        return;
    }
    if crate::cpu::copy_avx2() && crate::dispatch::avx2() {
        let _ =
            // UNSAFE(extern) SAFETY: source and destination regions are valid for `n` bytes and meet the kernel's size/CPU preconditions.
            unsafe { ffi::niji_machine_move_avx2(d.cast(), s.cast(), bytes) };
    } else {
        let _ =
            // UNSAFE(extern) SAFETY: source and destination regions are valid for `n` bytes and meet the kernel's size/CPU preconditions.
            unsafe { ffi::niji_machine_move_sse2(d.cast(), s.cast(), bytes) };
    }
}

/// [`move_units`] after its checks, also the library's internal `memcpy` and `memmove`
/// (D-X.15): `n` units (`bytes` bytes) from `s` to `d`, correct under overlap and arbitrary
/// alignment; the units moved.
///
/// # Safety
/// `n > 0`, `bytes <= isize::MAX`, `d` and `s` non-NULL, and the [`move_units`] contract.
// UNSAFE(slice): raw byte-level move without forming aliasing or misaligned slices.
#[allow(unsafe_code)]
pub(crate) unsafe fn move_regions(d: *mut c_void, s: *const c_void, n: usize, bytes: usize) -> usize {
    // UNSAFE(slice): see the function's contract.
    #[allow(unsafe_code)]
    // SAFETY: the function's contract covers `bytes` bytes at `d` and `s`.
    unsafe {
        move_bytes_raw(d, s, bytes);
    }
    n
}

/// `memccpy`: scan `s` up to `n` bytes using the page-safe `memchr` scanner without forming a
/// full-length slice past the stop byte, copy up to and including the first `(c as u8)` (or `n`
/// bytes if absent), and return `d + idx + 1` or NULL.
///
/// # Safety
/// `n == 0`, or `s` is readable in order up to the first `(c as u8)` or `n` bytes, and `d` is
/// writable for as many bytes, non-overlapping with `s`.
// UNSAFE(slice): page-safe scan and raw copy of bounded C memory without over-slicing.
#[allow(unsafe_code)]
pub(crate) unsafe fn copy_until_byte(d: *mut c_void, s: *const c_void, c: c_int, n: usize) -> *mut c_void {
    if n == 0 {
        return core::ptr::null_mut();
    }
    if d.is_null() || s.is_null() || isize::try_from(n).is_err() {
        crate::ret::fatal(Errno::EFAULT);
    }
    // UNSAFE(slice): page-safe bounded scan up to the first `c` or `n` bytes.
    #[allow(unsafe_code)]
    // SAFETY: `s` is non-NULL, `1 <= n <= isize::MAX`, readable up to `c` or `n` bytes.
    let hit = unsafe { crate::strz::find_n(s.cast::<u8>(), c, n) };
    if !hit.is_null() {
        let len = hit.addr().wrapping_sub(s.addr()).wrapping_add(1);
        // UNSAFE(slice): raw copy of only the `len` bytes up to and including `c`.
        #[allow(unsafe_code)]
        // SAFETY: `1 <= len <= n <= isize::MAX`; both `d` and `s` are valid for `len` bytes.
        unsafe {
            move_bytes_raw(d, s, len);
        }
        return d.cast::<u8>().wrapping_add(len).cast::<c_void>();
    }
    // UNSAFE(slice): `c` was not found in `n` bytes; raw copy of all `n` bytes.
    #[allow(unsafe_code)]
    // SAFETY: `1 <= n <= isize::MAX`; both `d` and `s` are valid for `n` bytes.
    unsafe {
        move_bytes_raw(d, s, n);
    }
    core::ptr::null_mut()
}

// ------------------------------------------------------------------------- internal copies

// The library's own memory copies and fills (D-X.15). rustc lowers slice copies, moves and
// fills to calls to `memcpy`, `memmove` and `memset`, and the C layer calls them too; those
// callers are library code whose bounds are already checked, so they need neither the exported
// functions' C-contract checks nor an interposable entry. `cargo xtask so` (`xtask/src/copies.rs`)
// points those calls at these entries and makes them direct; the exports are unchanged. The
// bodies are the exports' after their checks, so they never lower to the names they replace
// (D-4.11, D-4.13), which the pass checks.

/// `memcpy`/`memmove` for the library itself: `n` bytes from `s` to `d`, correct under overlap
/// (LLVM may copy a value onto itself); returns `d`.
///
/// # Safety
/// `n == 0`, or `d` is valid for writing and `s` for reading `n` bytes (`n <= isize::MAX`, as
/// for any region Rust or the C layer holds), not otherwise referenced during the call.
// UNSAFE(slice): the regions of a library-internal copy become slices.
#[allow(unsafe_code)]
pub(crate) unsafe fn internal_move(d: *mut c_void, s: *const c_void, n: usize) -> *mut c_void {
    // SAFETY: the function's contract; sizes 1 to 128 take the hot kernel (D-4.22), 129 to
    // 64 KiB the export's large kernels.
    if unsafe { crate::hot::internal_move(d, s, n) } {
        return d;
    }
    if n != 0 {
        // UNSAFE(slice) SAFETY: the function's contract; n > 0, so both are non-NULL.
        unsafe { move_regions(d, s, n, n) };
    }
    d
}

/// `memset` for the library itself: `n` bytes at `d` set to `c` (as `unsigned char`); returns `d`.
///
/// # Safety
/// `n == 0`, or `d` is valid for writing `n` bytes (`n <= isize::MAX`), not otherwise
/// referenced during the call.
// UNSAFE(slice): the region of a library-internal fill becomes a slice.
#[allow(unsafe_code)]
pub(crate) unsafe fn internal_fill(d: *mut c_void, c: c_int, n: usize) -> *mut c_void {
    // SAFETY: the function's contract; sizes 1 to 128 take the hot kernel (D-4.22).
    if unsafe { crate::hot::internal_fill(d, byte(c), n) } {
        return d;
    }
    if n != 0 {
        // UNSAFE(slice) SAFETY: the function's contract; n > 0, so d is non-NULL.
        unsafe { fill_bytes_raw(d.cast::<u8>(), byte(c), n) };
    }
    d
}

crate::internal_entry! {
/// The library's internal `memcpy` (D-X.15).
pub extern "C" fn niji_internal_memcpy(d: *mut c_void, s: *const c_void, n: usize) -> *mut c_void {
    // UNSAFE(slice): a copy the library's own code makes.
    // SAFETY: its callers pass regions their bounds checks or types guarantee.
    unsafe { internal_move(d, s, n) }
}}

crate::internal_entry! {
/// The library's internal `memmove` (D-X.15).
pub extern "C" fn niji_internal_memmove(d: *mut c_void, s: *const c_void, n: usize) -> *mut c_void {
    // UNSAFE(slice): a move the library's own code makes.
    // SAFETY: as for `niji_internal_memcpy`.
    unsafe { internal_move(d, s, n) }
}}

crate::internal_entry! {
/// The library's internal `memset` (D-X.15).
pub extern "C" fn niji_internal_memset(d: *mut c_void, c: c_int, n: usize) -> *mut c_void {
    // UNSAFE(slice): a fill the library's own code makes.
    // SAFETY: as for `niji_internal_memcpy`.
    unsafe { internal_fill(d, c, n) }
}}
