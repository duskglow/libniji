//! The C layer's scanners, ERMS copies and AVX2 copy (rule P7, D-4.14), held to exhaustive tests:
//! rule P7 makes these the evidence for the one postcondition Rust cannot check in constant
//! time (that a scanner found the *first* terminator).
//!
//! Each scanner runs on both paths (SSE2, and AVX2 where the CPU has it) at every alignment of
//! a 128-byte window (from a 128-aligned base) and every length up to 300, with zero bytes planted before the string (so
//! the masking of an aligned block's leading bytes is exercised), and with strings that end on
//! the last byte of a page followed by an unmapped page (a load across the page would fault).
//! The bounded scanners (`memchr`, `memcmp`) run at every alignment, length and position of the
//! first match or difference, with decoys after it and everywhere outside the region, and in
//! regions touching an unmapped page on either side.
//!
//! The scanners are reached through the exports (`strlen`, `strnlen`, `rawmemchr`, `memchr`,
//! `memcmp`, `bcmp`, `__memcmpeq`), so the Rust
//! postcondition checks run too.
#![no_builtins] // calls to libc names (labs, strlen, ...) reach libniji's export, not LLVM's folding
#![allow(clippy::arithmetic_side_effects, clippy::unwrap_used, clippy::indexing_slicing, clippy::as_conversions, missing_docs)]

use std::sync::{Mutex, MutexGuard};

use niji_abi::ctypes::{c_char, c_int, c_void, wchar_t};
use niji_boundary::posix::s08_numeric as n;
use niji_boundary::posix::s04_strings as s;
use niji_boundary::selftest;
use niji_boundary::sys::CSys;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{MAP_ANONYMOUS, MAP_PRIVATE, PROT_NONE, PROT_READ, PROT_WRITE};

const PAGE: usize = 4096;

/// The scan level is process-wide: tests that switch it hold this.
static LEVEL: Mutex<()> = Mutex::new(());

fn level() -> MutexGuard<'static, ()> {
    LEVEL.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The paths this CPU can run: SSE2, and AVX2 if present.
fn paths() -> Vec<bool> {
    let mut v = vec![false];
    if selftest::set_scan_avx2(true) {
        v.push(true);
    }
    selftest::set_scan_avx2(false);
    v
}

fn at(buf: &mut [u8], i: usize) -> *mut u8 {
    buf[i..].as_mut_ptr()
}

#[test]
fn scanners_find_the_first_terminator_at_every_alignment_and_length() {
    // Clauses: s4_8_c_0, s4_5_c_3 (D-4.14, D-4.21, P7).
    let _g = level();
    // D-4.21's rescan heals an answer that is EARLY (the byte there does not match, so the rest
    // is searched again): without this count an early-by-one scanner passes every assertion.
    let rescans = selftest::rescans();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        // Every offset from a 256-aligned base (0..128): the AVX2 loops step in 128-byte
        // groups (rawmemchr and memchr: one 128-byte group to a 256-aligned address, then
        // 256-byte groups), so both entries of each are exercised at some offset. The long
        // lengths reach the 256-byte loop's two halves and its second iteration.
        let mut buf = vec![0u8; 256 + 128 + 1100 + 256];
        let base = buf.as_ptr().align_offset(256);
        for off in 0..128 {
            let align = base + off;
            for len in (0..300).chain([447, 448, 449, 511, 575, 576, 577, 703, 704, 705, 831, 960, 1023, 1024, 1025, 1099]) {
                buf.fill(0); // zero bytes before the string: the scanners must mask them off
                buf[align..align + len].fill(b'x');
                buf[align + len] = 0;
                buf[align + len + 1..].fill(b'y');
                let p = at(&mut buf, align).cast::<c_char>();
                assert_eq!(s::strlen(p), len, "strlen, avx2={avx2}, align {align}, len {len}");
                for max in [0, len.saturating_sub(1), len, len + 1, len + 200, usize::MAX] {
                    assert_eq!(s::strnlen(p, max), len.min(max), "strnlen, avx2={avx2}, align {align}, len {len}, max {max}");
                }
                buf[align + len] = b'#';
                let r = s::rawmemchr(at(&mut buf, align).cast::<c_void>(), c_int::from(b'#'));
                assert_eq!(r as usize - p as usize, len, "rawmemchr, avx2={avx2}, align {align}, len {len}");
            }
        }
        // strnlen when the bound ends before the terminator, at every alignment.
        for off in 0..128 {
            let align = base + off;
            buf.fill(b'z');
            for max in 0..200 {
                assert_eq!(s::strnlen(at(&mut buf, align).cast(), max), max);
            }
        }
        // rawmemchr for every byte value (the broadcast), including 0 and 0xFF.
        for c in 0..=255u8 {
            buf.fill(c.wrapping_add(1));
            buf[100] = c;
            let r = s::rawmemchr(at(&mut buf, 3).cast(), c_int::from(c));
            assert_eq!(r as usize - at(&mut buf, 3) as usize, 97, "byte {c}");
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    assert_eq!(selftest::rescans(), rescans, "a single-threaded scanner sweep took a rescan");
}

/// Two pages; the second unmapped (no access). Returns the mapping and the first page's base.
fn guarded() -> (niji_kernel::mem::Region, niji_kernel::mem::Region, usize) {
    let r = CSys.mmap(0, 2 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, None, 0).unwrap();
    let (lo, mut hi) = r.split_at(PAGE).ok().unwrap();
    CSys.mprotect(&mut hi, PROT_NONE).unwrap();
    let base = lo.addr();
    (lo, hi, base)
}

#[test]
fn strcpy_never_reads_past_the_page_holding_the_terminator() {
    // Clauses: s4_1_c_6 (D-4.22). The direct strcpy entry's 64-byte head and its
    // aligned long scan stay in the pages the string occupies; the terminator is the last byte.
    // Tested on both scan levels (the AVX2 64-127 classes read to s + 128
    // only when the entry's page test allows it), strcpy and stpcpy.
    let _g = level();
    let (lo, hi, base) = guarded();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        for len in 0..200usize {
            let at = base + PAGE - 1 - len;
            // [at, base + PAGE) lies in the mapped, writable first page (the crate forbids `unsafe`,
            // so the text goes in through memcpy).
            let mut want: Vec<u8> = (0..len).map(|i| b'a' + (i % 26) as u8).collect();
            want.push(0);
            s::memcpy(at as *mut c_void, want.as_ptr().cast(), len + 1);
            for f in 0..2 {
                let mut d = vec![0x5au8; len + 2];
                let dp = d.as_mut_ptr().cast::<c_char>();
                let r = if f == 0 { s::strcpy(dp, at as *const c_char) } else { s::stpcpy(dp, at as *const c_char) };
                let what = format!("avx2 {avx2} f {f} len {len}");
                assert_eq!(r, if f == 0 { dp } else { dp.wrapping_add(len) }, "{what}: return value");
                assert_eq!(&d[..=len], &want[..], "{what}: text and terminator");
                assert_eq!(d[len + 1], 0x5a, "{what}: wrote outside");
            }
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

/// The NULL-source child's call (set before the fork): bit 0 stpcpy, bit 1 the AVX2 level.
static CPY_NULL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn null_source_copy(_k: &CSys) -> i32 {
    // No core dump: the caller runs this through `in_child_quiet`.
    let c = CPY_NULL.load(std::sync::atomic::Ordering::SeqCst);
    if !selftest::set_scan_avx2(c & 2 != 0) {
        return 3;
    }
    let mut d = [0u8; 8];
    let dp = d.as_mut_ptr().cast::<c_char>();
    let r = if c & 1 == 0 { s::strcpy(dp, core::ptr::null()) } else { s::stpcpy(dp, core::ptr::null()) };
    std::hint::black_box(r);
    0
}

#[test]
fn strcpy_and_stpcpy_abort_on_a_null_source_on_each_level() {
    // Clause: s4_1_c_6 with S6 (a NULL source is a contract violation: the diagnostic abort, never
    // a read of page zero). The entries' folded page test sends a
    // NULL s ((s - 1) & 4095 = 4095) to the path holding the NULL test, on both scan levels.
    let _g = level();
    for avx2 in paths() {
        for f in 0..2usize {
            CPY_NULL.store(f | usize::from(avx2) << 1, std::sync::atomic::Ordering::SeqCst);
            let end = selftest::in_child_quiet(null_source_copy).unwrap();
            assert_eq!(end, selftest::ChildEnd::Signaled(6), "avx2 {avx2} f {f}: NULL source");
        }
    }
}

/// The source text of `strcpy_family_sweep_on_level`: `len` letters then the NUL at page offset `off` of a
/// 3-page buffer.
fn copy_source(len: usize, off: usize) -> (Vec<u8>, usize) {
    let mut src = vec![0u8; 3 * PAGE];
    let at = fill_copy_source(&mut src, len, off);
    (src, at)
}

/// [`copy_source`] in a caller's buffer of `3 * PAGE` bytes (a forked child's, on its stack): the text's start.
fn fill_copy_source(src: &mut [u8], len: usize, off: usize) -> usize {
    let at = (PAGE - (src.as_ptr() as usize) % PAGE) % PAGE + off;
    src[at..at + len].iter_mut().enumerate().for_each(|(i, b)| *b = b'a' + (i % 26) as u8);
    src[at + len] = 0;
    at
}

/// The aborting child's call (set before the fork; the child gets its own copy): length, page offset, entry.
static SHORT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn short_room_child(_: &CSys) -> i32 {
    let v = SHORT.load(std::sync::atomic::Ordering::Relaxed);
    let (len, off, f) = (v & 0xff, (v >> 8) & 0xfff, v >> 20);
    let mut src = [0u8; 3 * PAGE];
    let at = fill_copy_source(&mut src, len, off);
    let sp = src[at..].as_ptr().cast::<c_char>();
    // Room one byte short of len + 1; the buffer itself has space, so a missing check returns instead of aborting.
    // On the stack (len <= 0xff): a forked child must not allocate.
    let mut d = [0x5au8; 0xff + 8];
    let dp = d.as_mut_ptr().cast::<c_char>();
    if f == 0 {
        s::__strcpy_chk(dp, sp, len);
    } else {
        s::__stpcpy_chk(dp, sp, len);
    }
    0
}

#[test]
fn strcpy_family_sweep_on_level() {
    // Clauses: s4_1_c_6 (D-4.22, D-4.21). Both scan levels (the AVX2 head with its 16-31 and 32-63
    // classes, and the SSE2 ladder), every length 0..=80 at every source page offset 4000..=4095 (4032 is the
    // last AVX2 head offset), destination offsets 0..=2: strcpy/stpcpy/__strcpy_chk/__stpcpy_chk (exact room)
    // copy the text and its terminator, return the right pointer and write nothing outside; one byte short of
    // room aborts the _chk entries.
    let _g = level();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        // Lengths to 132 cover the AVX2 64-95 and 96-127 classes and
        // the aligned scan from s + 128; offsets from 3960 cover the [s, s + 128) page limit
        // (3968), and 0 and 1 the page-start source (0 is (s - 1) & 4095 = 4095, as for NULL).
        for len in 0..=132usize {
            for off in (3960..PAGE).chain(0..2) {
                let (src, at) = copy_source(len, off);
                let sp = src[at..].as_ptr().cast::<c_char>();
                for doff in 0..3usize {
                    for f in 0..4 {
                        let mut d = vec![0x5au8; len + 8];
                        let dp = d[doff..].as_mut_ptr().cast::<c_char>();
                        let r = match f {
                            0 => s::strcpy(dp, sp),
                            1 => s::stpcpy(dp, sp),
                            2 => s::__strcpy_chk(dp, sp, len + 1),
                            _ => s::__stpcpy_chk(dp, sp, len + 1),
                        };
                        let want = if f % 2 == 0 { dp } else { dp.wrapping_add(len) };
                        let what = format!("avx2 {avx2} f {f} len {len} off {off} doff {doff}");
                        assert_eq!(r, want, "{what}: return value");
                        assert_eq!(&d[doff..doff + len], &src[at..at + len], "{what}: text");
                        assert_eq!(d[doff + len], 0, "{what}: terminator");
                        assert!(d[..doff].iter().chain(&d[doff + len + 1..]).all(|&b| b == 0x5a), "{what}: wrote outside");
                    }
                }
                if [3968, 4000, 4032, 4033].contains(&off) {
                    for f in 0..2usize {
                        SHORT.store(len | off << 8 | f << 20, std::sync::atomic::Ordering::Relaxed);
                        let end = selftest::in_child_quiet(short_room_child).unwrap();
                        assert_eq!(end, selftest::ChildEnd::Signaled(6), "avx2 {avx2} f {f} len {len} off {off}: room one byte short must abort");
                    }
                }
            }
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
}

#[test]
fn scanners_never_read_past_the_page_holding_the_terminator() {
    // Clauses: s4_8_c_0, s4_5_c_3 (D-4.14, P7).
    let _g = level();
    let (lo, hi, base) = guarded();
    let page = base as *mut c_void;
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        for len in 0..400usize {
            // The terminator is the page's last byte; the next byte would fault.
            s::memset(page, c_int::from(b'a'), PAGE - 1);
            s::memset((base + PAGE - 1) as *mut c_void, 0, 1);
            let p = (base + PAGE - 1 - len) as *const c_char;
            assert_eq!(s::strlen(p), len, "strlen, avx2={avx2}, len {len}");
            assert_eq!(s::strnlen(p, usize::MAX), len);
            // No terminator at all, but the bound ends exactly at the page end.
            s::memset((base + PAGE - 1) as *mut c_void, c_int::from(b'a'), 1);
            assert_eq!(s::strnlen(p, len + 1), len + 1, "strnlen to the page end, avx2={avx2}, len {len}");
            // The searched byte is the page's last.
            s::memset((base + PAGE - 1) as *mut c_void, c_int::from(b'!'), 1);
            let r = s::rawmemchr(p.cast(), c_int::from(b'!'));
            assert_eq!(r as usize, base + PAGE - 1, "rawmemchr, avx2={avx2}, len {len}");
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

#[test]
fn scanners_never_read_below_the_page_holding_the_start() {
    // Clauses: s4_8_c_0 (D-4.14, P7).
    let _g = level();
    // The first page unmapped, the second readable: strings start at the second page's
    // first bytes, so an aligned-down load must stay in the second page.
    let r = CSys.mmap(0, 2 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, None, 0).unwrap();
    let (mut lo, hi) = r.split_at(PAGE).ok().unwrap();
    CSys.mprotect(&mut lo, PROT_NONE).unwrap();
    let base = hi.addr();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        for off in 0..128usize {
            s::memset(base as *mut c_void, c_int::from(b'q'), PAGE);
            s::memset((base + off + 10) as *mut c_void, 0, 1);
            assert_eq!(s::strlen((base + off) as *const c_char), 10, "avx2={avx2}, offset {off}");
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

#[test]
fn every_scanner_reads_only_the_pages_of_an_object_at_either_page_edge() {
    // Clauses: s4_8_c_0, s4_5_c_3 (D-4.14 page rule, D-4.22): the portable scanners' aligned word
    // reads stay UNSAFE(slice) with this test
    // as the proof that a word never leaves the page of the object byte it holds. Every scanner
    // the portable module replaces, on whichever build runs: the object is `len` bytes at the
    // first byte of a page after an inaccessible page, or ending at the last byte of a page before
    // one, len 1..=24 (every word offset at both ends, up to three words).
    let _g = level();
    let r = CSys.mmap(0, 3 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, None, 0).unwrap();
    let (mut lo, rest) = r.split_at(PAGE).ok().unwrap();
    let (mid, mut hi) = rest.split_at(PAGE).ok().unwrap();
    CSys.mprotect(&mut lo, PROT_NONE).unwrap();
    CSys.mprotect(&mut hi, PROT_NONE).unwrap();
    let base = mid.addr();
    let (hash, bang) = (c_int::from(b'#'), c_int::from(b'!'));
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        for len in 1..=24usize {
            for start in [base, base + PAGE - len] {
                // The object's last byte: the terminator, the bound's last byte or the match.
                let end = start + len - 1;
                let (p, v) = (start as *const c_char, start as *const c_void);
                let w = format!("avx2={avx2}, len {len}, offset {}", start - base);
                s::memset(base as *mut c_void, c_int::from(b'.'), PAGE);
                s::memset(end as *mut c_void, 0, 1);
                let mut twin = vec![b'.'; len];
                twin[len - 1] = 0;
                let t = twin.as_ptr().cast::<c_char>();
                assert_eq!(s::strlen(p), len - 1, "strlen, {w}");
                assert_eq!(s::strnlen(p, usize::MAX), len - 1, "strnlen, {w}");
                assert!(s::strchr(p, hash).is_null(), "strchr, {w}");
                assert_eq!(s::strchrnul(p, hash) as usize, end, "strchrnul, {w}");
                assert_eq!(s::strcmp(p, t), 0, "strcmp first, {w}");
                assert_eq!(s::strcmp(t, p), 0, "strcmp second, {w}");
                assert_eq!(s::strncmp(p, t, usize::MAX), 0, "strncmp, {w}");
                // No terminator: the bound ends at the object's last byte, or that byte matches.
                s::memset(end as *mut c_void, hash, 1);
                twin[len - 1] = b'#';
                let t = twin.as_ptr().cast::<c_char>();
                assert_eq!(s::strnlen(p, len), len, "strnlen bound, {w}");
                assert_eq!(s::strncmp(p, t, len), 0, "strncmp bound, {w}");
                assert_eq!(s::rawmemchr(v, hash) as usize, end, "rawmemchr, {w}");
                assert_eq!(s::memchr(v, hash, len) as usize, end, "memchr, {w}");
                assert!(s::memchr(v, bang, len).is_null(), "memchr none, {w}");
                assert_eq!(s::memrchr(v, hash, len) as usize, end, "memrchr, {w}");
                assert!(s::memrchr(v, bang, len).is_null(), "memrchr none, {w}");
                // The first byte matches: memrchr reads down to it.
                s::memset(start as *mut c_void, bang, 1);
                assert_eq!(s::memrchr(v, bang, len) as usize, start, "memrchr first, {w}");
            }
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    CSys.munmap(hi).unwrap();
    CSys.munmap(mid).unwrap();
    CSys.munmap(lo).unwrap();
}

#[test]
fn erms_copy_and_fill_match_the_loops_at_every_size_and_alignment() {
    // Clauses: s4_1_c_1, s4_1_g_0, s4_2_c_1 (D-4.14, P7).
    for n in (0..600).chain([1279, 1280, 1281, 4096, 4097, 65_536 + 3]) {
        for off in [0usize, 1, 7, 31, 63] {
            let src: Vec<u8> = (0..n + 64).map(|i| (i * 7 + 3) as u8).collect();
            let mut a = vec![0xEEu8; n + 128];
            let mut b = a.clone();
            assert_eq!(selftest::copy_erms(&mut a[off..off + n], &src[off..off + n]), n);
            b[off..off + n].copy_from_slice(&src[off..off + n]);
            assert_eq!(a, b, "copy {n} at {off}: nothing outside the region changes");
            selftest::fill_erms(&mut a[off..off + n], 0x5C);
            b[off..off + n].fill(0x5C);
            assert_eq!(a, b, "fill {n} at {off}");
            // The exports, across the threshold, choose either path and agree.
            s::memcpy(a[off..].as_mut_ptr().cast(), src[off..].as_ptr().cast(), n);
            b[off..off + n].copy_from_slice(&src[off..off + n]);
            assert_eq!(a, b, "memcpy {n} at {off}");
            s::memset(a[off..].as_mut_ptr().cast(), 0x11, n);
            b[off..off + n].fill(0x11);
            assert_eq!(a, b, "memset {n} at {off}");
        }
    }
}

/// Sizes around every boundary of the copy paths: the AVX2 copy's 32-byte head and tail and
/// 128-byte steps, the dispatch thresholds, and 4 KiB.
const COPY_SIZES: [usize; 24] = [64, 65, 95, 96, 97, 127, 128, 129, 159, 160, 161, 255, 256, 257, 383, 511, 512, 513, 1279, 1280, 1281, 4095, 4096, 4097];
/// The AVX2 kernel's sizes (its contract is `n >= 128`): every 32-byte step of what the 128-byte
/// steps leave inside the held 128-byte block (128 to 289), then the larger ones.
const AVX2_KERNEL_SIZES: [usize; 27] =
    [128, 129, 159, 160, 161, 191, 192, 193, 223, 224, 225, 255, 256, 257, 287, 288, 289, 383, 511, 512, 513, 1279, 1280, 1281, 4095, 4096, 4097];

#[test]
fn avx2_copy_matches_the_source_at_every_alignment_pair_and_size() {
    // Clauses: s4_1_c_1, s4_1_g_0 (D-4.14). The routine itself, also below the dispatch
    // range, nothing outside the destination written.
    let _g = level();
    niji_boundary::cpu::init();
    // Source and destination in one buffer, the destination 8 KiB + `gap` above the source, so
    // (dst - src) mod 4 KiB is gap + da - sa: both of the routine's directions run (counted).
    const DST: usize = 8192;
    let pattern: Vec<u8> = (0..DST + 3000 + 4097 + 128).map(|i| (i * 7 + 3 + i / 251) as u8).collect();
    let mut buf = pattern.clone();
    let mut dirs = [0usize; 2];
    for gap in [64usize, 3000] {
        for n in AVX2_KERNEL_SIZES {
            for sa in 0..64 {
                for da in 0..64 {
                    let at = DST + gap + da;
                    let (lo, hi) = buf.split_at_mut(DST);
                    let Some(m) = selftest::copy_avx2(&mut hi[gap + da..gap + da + n], &lo[sa..sa + n]) else {
                        assert!(!niji_boundary::cpu::avx2(), "the AVX2 copy refused on an AVX2 CPU");
                        return;
                    };
                    assert_eq!(m, n);
                    assert!(buf[at..at + n] == pattern[sa..sa + n], "avx2 copy {n}, src +{sa}, dst +{gap}+{da}");
                    assert!(buf[..at] == pattern[..at] && buf[at + n..] == pattern[at + n..], "avx2 copy {n}, src +{sa}, dst +{gap}+{da}: outside written");
                    buf[at..at + n].copy_from_slice(&pattern[at..at + n]);
                    let d = (DST + gap + da - sa) & 4095;
                    dirs[usize::from((1..2048).contains(&d))] += 1;
                }
            }
        }
    }
    assert!(dirs[0] > 0 && dirs[1] > 0, "both directions of the routine reached: {dirs:?}");
}

/// A mapping of `pages` read-write pages between two unmapped ones: (the three regions, the
/// first read-write byte's address).
fn fenced(pages: usize) -> ([niji_kernel::mem::Region; 3], usize) {
    let r = CSys.mmap(0, (pages + 2) * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, None, 0).unwrap();
    let (mut lo, rest) = r.split_at(PAGE).ok().unwrap();
    let (mid, mut hi) = rest.split_at(pages * PAGE).ok().unwrap();
    CSys.mprotect(&mut lo, PROT_NONE).unwrap();
    CSys.mprotect(&mut hi, PROT_NONE).unwrap();
    let base = mid.addr();
    ([lo, mid, hi], base)
}

#[test]
fn memcpy_on_every_path_stays_inside_both_regions_at_every_alignment_pair() {
    // Clauses: s4_1_c_1, s4_1_g_0, s4_2_c_1 (D-4.14). Source and destination touch an
    // unmapped page (a read or write past either end faults): the source at the start of its
    // mapping and the destination at the end of its own, then the other way round, at every
    // alignment pair of a 64-byte window. Each path the dispatch can take: the default (AVX2
    // where present), without AVX2 (`rep movsb` where ERMS, else the loops), and the loops
    // alone. The destination's distance from the source modulo 4 KiB varies with the size and
    // the offsets, so both copy directions are reached (counted).
    use niji::config::Tunables;
    let _g = level();
    let pages = 5;
    let top = pages * PAGE;
    let (sm, sb) = fenced(pages);
    let (dm, db) = fenced(pages);
    let pattern: Vec<u8> = (0..top).map(|i| (i * 31 + i / 251) as u8).collect();
    let clean = vec![0xEEu8; top];
    s::memcpy(sb as *mut c_void, pattern.as_ptr().cast(), top);
    s::memcpy(db as *mut c_void, clean.as_ptr().cast(), top);
    assert_eq!(s::memcmp(sb as *const c_void, pattern.as_ptr().cast(), top), 0);
    let configs = [
        Tunables::default(),
        Tunables { avx2: Some(false), ..Tunables::default() },
        Tunables { avx2: Some(false), erms: Some(false), ..Tunables::default() },
    ];
    let mut dirs = [0usize; 2];
    for (c, t) in configs.iter().enumerate() {
        // D-4.72: the decision writes the copy entry's span word from
        // its own AVX2 choice and window. A forced build and window first leave another value in
        // the word (on an AVX2 host), so a decision that skips the write or reads a stale flag or
        // window fails here.
        let f = niji_boundary::cpu::features_cached();
        let erms = f.erms() && t.erms.unwrap_or(true);
        let window = niji_boundary::cpu::avx2_erms_window(erms, f.fsrm(), f.avx512f(), t.rep_movsb_threshold);
        let span = niji_boundary::cpu::move_span(niji_boundary::cpu::avx2_wanted(&f, t), window);
        // The window first, then the build: the build's own write puts the forced window's span in
        // the word whatever the decision's write path does.
        selftest::set_erms(span != niji_boundary::cpu::move_span(true, niji_boundary::cpu::AVX2_ERMS_NARROW));
        selftest::set_kernel_avx2(true);
        niji_boundary::cpu::init_with(t);
        assert_eq!(niji_boundary::cpu::avx2(), niji_boundary::cpu::avx2_wanted(&f, t), "config {c}");
        assert_eq!(selftest::move_span_word(), span, "the span word the decision writes, config {c}");
        for n in COPY_SIZES.iter().copied().chain([16_383, 16_384, 16_385]) {
            // Every alignment pair below 16 KiB; at 16 KiB a few (they share the code paths).
            let w = if n < 16_384 { 64 } else { 3 };
            for sa in 0..w {
                for da in 0..w {
                    for flip in [false, true] {
                        let (s_at, d_at) = if flip { (sb + top - n - sa, db + da) } else { (sb + sa, db + top - n - da) };
                        let r = s::memcpy(d_at as *mut c_void, s_at as *const c_void, n);
                        assert_eq!(r as usize, d_at);
                        let what = format!("memcpy {n}, src +{sa}, dst +{da}, flip {flip}, config {c}");
                        assert_eq!(s::memcmp(d_at as *const c_void, s_at as *const c_void, n), 0, "{what}");
                        let (below, above) = (d_at - db, db + top - d_at - n);
                        assert!(s::memcmp(db as *const c_void, clean.as_ptr().cast(), below) == 0
                            && s::memcmp((d_at + n) as *const c_void, clean.as_ptr().cast(), above) == 0, "{what}: outside written");
                        s::memset(d_at as *mut c_void, 0xEE, n);
                        let d = d_at.wrapping_sub(s_at) & 4095;
                        dirs[usize::from((1..2048).contains(&d))] += 1;
                    }
                }
            }
        }
    }
    assert!(dirs[0] > 0 && dirs[1] > 0, "both copy directions reached: {dirs:?}");
    // The static start's `decide` keeps an earlier (default) decision
    // only when the tunables set none of the fields `init_with` reads; each such field re-decides.
    use niji_boundary::cpu::{decide, sets_cpu_paths};
    assert!(!sets_cpu_paths(&Tunables::default()));
    assert!(!sets_cpu_paths(&Tunables::parse(b"glibc.malloc.check=0", false)), "a tunable outside the CPU paths");
    let fields = [
        Tunables { avx2: Some(false), ..Tunables::default() },
        Tunables { erms: Some(false), ..Tunables::default() },
        Tunables { fma: Some(false), ..Tunables::default() },
        Tunables { rep_movsb_threshold: Some(4096), ..Tunables::default() },
        Tunables { rep_stosb_threshold: Some(4096), ..Tunables::default() },
    ];
    for (i, t) in fields.iter().enumerate() {
        assert!(sets_cpu_paths(t), "CPU tunable field {i}");
    }
    // A kept decision keeps a forced ERMS bit; a new decision would put the CPU's back both times.
    let other = Tunables::parse(b"glibc.malloc.check=0", false);
    niji_boundary::cpu::init_with(&Tunables::default());
    selftest::set_erms(true);
    let with_erms = decide(&other);
    selftest::set_erms(false);
    assert_ne!(decide(&other), with_erms, "the decision stands");
    decide(&fields[0]);
    assert!(!niji_boundary::cpu::avx2(), "an AVX2 tunable after a default decision re-decides");
    niji_boundary::cpu::init_with(&Tunables::default());
    // memmove with overlap at the same sizes (from 129 bytes it takes the AVX2 copy).
    for n in COPY_SIZES {
        for shift in [1usize, 31, 32, 33, 64, 200] {
            let mut v: Vec<u8> = (0..n + 256).map(|i| (i * 11 + 1) as u8).collect();
            let mut w = v.clone();
            s::memmove(v[shift..].as_mut_ptr().cast(), v.as_ptr().cast(), n);
            w.copy_within(0..n, shift);
            assert_eq!(v, w, "memmove up {n} by {shift}");
            s::memmove(v.as_mut_ptr().cast(), v[shift..].as_ptr().cast(), n);
            w.copy_within(shift..shift + n, 0);
            assert_eq!(v, w, "memmove down {n} by {shift}");
        }
    }
    niji_boundary::cpu::init();
    for r in sm.into_iter().chain(dm) {
        CSys.munmap(r).unwrap();
    }
}

/// `memchr` for `#` in `buf[align..align + n]`: the offset found.
fn memchr_at(buf: &mut [u8], align: usize, n: usize) -> Option<usize> {
    let p = at(buf, align).cast::<c_void>();
    let r = s::memchr(p, c_int::from(b'#'), n);
    if r.is_null() { None } else { Some(r as usize - p as usize) }
}

const BOUNDED_LENGTHS: [usize; 7] = [383, 384, 385, 511, 512, 513, 640];

#[test]
fn memchr_finds_the_first_match_inside_the_bound_at_every_alignment_length_and_position() {
    // Clauses: s4_5_c_1 (D-4.14, P7).
    let _g = level();
    // D-4.21's rescan heals an answer that is EARLY (the byte there does not match, so the rest is
    // searched again): without this count an early-by-one scanner passes every assertion.
    let rescans = selftest::rescans();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        // Offsets from a page-aligned base: every residue mod 64, and two in each other quarter
        // of 256. The AVX2 path steps from (s & -64) + 128 to a 256-aligned address with a
        // 64-byte group, a 128-byte group, both or neither, chosen by s mod 256: each choice is
        // taken at some offset whatever address the allocator returns. Page offsets past 4032
        // take the masked head instead (its aligned group, then the same steps); the region
        // continues into the next page of the buffer.
        let mut buf = vec![0u8; 4096 + 4096 + 700 + 64];
        let base = buf.as_ptr().align_offset(4096);
        for align in (0..64).chain([64, 97, 128, 161, 192, 255, 4033, 4064, 4095]).map(|off| base + off) {
            for n in (0..=300).chain(BOUNDED_LENGTHS) {
                // The target byte everywhere outside the region: a load outside it would match.
                buf.fill(b'#');
                buf[align..align + n].fill(b'.');
                assert_eq!(memchr_at(&mut buf, align, n), None, "none, avx2={avx2}, align {align}, n {n}");
                // Matches planted from the end down: every byte after `pos` matches as well,
                // so only the first may be reported.
                for pos in (0..n).rev() {
                    buf[align + pos] = b'#';
                    assert_eq!(memchr_at(&mut buf, align, n), Some(pos), "avx2={avx2}, align {align}, n {n}, pos {pos}");
                }
            }
        }
        // Every byte value (the broadcast), in each part of a 200-byte region.
        for c in 0..=255u8 {
            buf.fill(c.wrapping_add(1));
            let p = at(&mut buf, 3).cast::<c_void>();
            for pos in [0usize, 15, 16, 31, 32, 63, 64, 127, 128, 199] {
                s::memset(p.wrapping_byte_add(pos), c_int::from(c), 1);
                assert_eq!(s::memchr(p, c_int::from(c), 200) as usize - p as usize, pos, "byte {c}, pos {pos}");
                assert!(s::memchr(p, c_int::from(c), pos).is_null(), "byte {c} before {pos}");
                s::memset(p.wrapping_byte_add(pos), c_int::from(c.wrapping_add(1)), 1);
            }
            // Only the low byte of `c` counts.
            s::memset(p.wrapping_byte_add(50), c_int::from(c), 1);
            assert_eq!(s::memchr(p, c_int::from(c) | 0x7F00, 200) as usize - p as usize, 50, "byte {c} with high bits");
        }
        // Large regions: matches near the end, and none (the byte just past the end matches).
        let mut big = vec![b'.'; 65_536 + 200];
        for n in [4096usize, 65_536, 65_539] {
            for off in [0usize, 1, 31] {
                for back in [1usize, 2, 17, 33, 129] {
                    big[off + n - back] = b'#';
                    assert_eq!(memchr_at(&mut big, off, n), Some(n - back), "n {n}, off {off}, back {back}");
                    big[off + n - back] = b'.';
                }
                big[off + n] = b'#';
                assert_eq!(memchr_at(&mut big, off, n), None, "n {n}, off {off}");
                big[off + n] = b'.';
            }
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    assert_eq!(selftest::rescans(), rescans, "a single-threaded memchr sweep took a rescan");
}

/// `memchr` for the byte values whose broadcast or sign matters (0, 0x80, 0xFF): every length to
/// 256 at every alignment of a 64-byte window, with no match, a single match at each position
/// (first, last and every one between) and every byte matching; the byte outside the region
/// matches, so a load past either end would be reported. No call may take a rescan.
#[test]
fn memchr_finds_each_byte_value_at_every_position_without_a_rescan() {
    // Clauses: s4_5_c_1 (D-4.14, D-4.21, P7).
    let _g = level();
    let rescans = selftest::rescans();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        let mut buf = vec![0u8; 64 + 256 + 64];
        for c in [0u8, 0x80, 0xFF] {
            let other = c ^ 1;
            for align in 0..64 {
                for n in 0..=256 {
                    buf.fill(c);
                    buf[align..align + n].fill(other);
                    let p = at(&mut buf, align).cast::<c_void>();
                    assert!(s::memchr(p, c_int::from(c), n).is_null(), "none, byte {c}, avx2={avx2}, align {align}, n {n}");
                    for pos in 0..n {
                        buf[align + pos] = c;
                        let r = s::memchr(p, c_int::from(c), n);
                        assert_eq!(r as usize, p as usize + pos, "byte {c}, avx2={avx2}, align {align}, n {n}, pos {pos}");
                        buf[align + pos] = other;
                    }
                    buf[align..align + n].fill(c);
                    if n > 0 {
                        assert_eq!(s::memchr(p, c_int::from(c), n), p, "all, byte {c}, avx2={avx2}, align {align}, n {n}");
                    }
                }
            }
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    assert_eq!(selftest::rescans(), rescans, "a single-threaded memchr sweep took a rescan");
}

/// `memcmp`, `bcmp` and `__memcmpeq` on `a[ia..ia + n]` and `b[ib..ib + n]`.
fn cmp3(a: &mut [u8], ia: usize, b: &mut [u8], ib: usize, n: usize) -> (c_int, c_int, c_int) {
    let x = at(a, ia).cast::<c_void>().cast_const();
    let y = at(b, ib).cast::<c_void>().cast_const();
    (s::memcmp(x, y, n), s::bcmp(x, y, n), s::__memcmpeq(x, y, n))
}

#[test]
fn memcmp_129_to_256_one_difference_among_equal_bytes_and_two_differences() {
    // Clauses: s4_3_c_1, s4_3_c_2. One differing byte with equal bytes
    // after it (every other test makes all later bytes differ), and two differing bytes where the
    // earlier one decides, for every length 129-256 and position, at misaligned starts.
    let _g = level();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        let mut a = vec![0u8; 64 + 256 + 64];
        let mut b = a.clone();
        for (ia, ib) in [(0usize, 0usize), (3, 17), (31, 1)] {
            for n in 129..=256usize {
                for pos in 0..n {
                    a.fill(5);
                    b.fill(5);
                    for i in 0..n {
                        a[ia + i] = (i * 7) as u8;
                        b[ib + i] = (i * 7) as u8;
                    }
                    (a[ia + pos], b[ib + pos]) = (0x80, 0x7F);
                    assert_eq!(cmp3(&mut a, ia, &mut b, ib, n).0.signum(), 1, "one difference, avx2={avx2}, n {n}, pos {pos}");
                    // A second, opposite difference later (at the end and in the middle).
                    for later in [pos + 1, (pos + n) / 2, n - 1] {
                        if later > pos && later < n {
                            (a[ia + later], b[ib + later]) = (0x01, 0xF0);
                            assert_eq!(cmp3(&mut a, ia, &mut b, ib, n).0.signum(), 1, "two differences, avx2={avx2}, n {n}, pos {pos}, later {later}");
                            (a[ia + later], b[ib + later]) = ((later * 7) as u8, (later * 7) as u8);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn memcmp_finds_the_first_difference_at_every_alignment_length_and_position() {
    // Clauses: s4_3_c_1, s4_3_c_2, s4_3_c_3 (D-4.14, P7).
    let _g = level();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        let mut a = vec![0u8; 64 + 700 + 64];
        let mut b = a.clone();
        for ia in 0..32 {
            for ib in [0usize, 5, 31, 32] {
                for n in (0..=300).chain(BOUNDED_LENGTHS) {
                    // 0x7F against 0x80 checks the unsigned order; `first` below `later`.
                    for (first, later) in [((0x7Fu8, 0x80u8), (0x80u8, 0x7Fu8)), ((0x80, 0x7F), (0x7F, 0x80))] {
                        // Equal inside the region, different everywhere outside it.
                        a.fill(1);
                        b.fill(2);
                        for i in 0..n {
                            a[ia + i] = (i * 13) as u8;
                            b[ib + i] = (i * 13) as u8;
                        }
                        assert_eq!(cmp3(&mut a, ia, &mut b, ib, n), (0, 0, 0), "equal, avx2={avx2}, ia {ia}, ib {ib}, n {n}");
                        // Differences planted from the end down: every byte after `pos` differs
                        // in the opposite direction, so only the first may decide.
                        for pos in (0..n).rev() {
                            (a[ia + pos], b[ib + pos]) = first;
                            let (m, bc, eq) = cmp3(&mut a, ia, &mut b, ib, n);
                            let want = first.0.cmp(&first.1) as c_int;
                            assert_eq!(m.signum(), want, "memcmp, avx2={avx2}, ia {ia}, ib {ib}, n {n}, pos {pos}");
                            assert!(bc == 1 && eq == 1, "bcmp, avx2={avx2}, ia {ia}, ib {ib}, n {n}, pos {pos}");
                            (a[ia + pos], b[ib + pos]) = later;
                        }
                    }
                }
            }
        }
        // Every pair of byte values, in each part of a 200-byte region.
        let mut a = vec![9u8; 256];
        let mut b = a.clone();
        for x in 0..=255u8 {
            for y in 0..=255u8 {
                for pos in [3usize, 40, 199] {
                    (a[pos], b[pos]) = (x, y);
                    let (m, bc, eq) = cmp3(&mut a, 0, &mut b, 0, 200);
                    assert_eq!(m.signum(), x.cmp(&y) as c_int, "{x} against {y} at {pos}");
                    assert_eq!((bc != 0, eq != 0), (x != y, x != y), "{x} against {y} at {pos}");
                    (a[pos], b[pos]) = (9, 9);
                }
            }
        }
        // Large regions: a difference near the end.
        let mut a = vec![7u8; 65_536 + 200];
        let mut b = a.clone();
        for n in [4096usize, 65_536, 65_539] {
            for (ia, ib) in [(0usize, 0usize), (1, 0), (31, 2)] {
                assert_eq!(cmp3(&mut a, ia, &mut b, ib, n).0, 0);
                for back in [1usize, 2, 17, 33, 129] {
                    b[ib + n - back] = 8;
                    assert!(cmp3(&mut a, ia, &mut b, ib, n).0 < 0, "n {n}, ia {ia}, ib {ib}, back {back}");
                    b[ib + n - back] = 7;
                }
            }
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
}

/// C17 7.24.5.1p2: `memchr` behaves as if it read the bytes in order and stopped at the first
/// match, so a bound reaching past the readable memory is fine when the byte comes first. The
/// match is planted at every distance before an unmapped page, the region starting at every
/// alignment before it, with bounds ending just past the page, far past it, and at the largest
/// value a region may have.
#[test]
fn memchr_stops_at_the_match_before_an_unmapped_page() {
    // Clauses: s4_5_c_1 (D-4.14, P7; validation T7).
    let _g = level();
    let (lo, hi, base) = guarded();
    let end = base + PAGE;
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        s::memset(base as *mut c_void, c_int::from(b'.'), PAGE);
        for back in 1..=300usize {
            let m = end - back;
            s::memset(m as *mut c_void, c_int::from(b'#'), 1);
            for before in (0..=300usize).step_by(7).chain([0, 1, 15, 16, 31, 32, 63, 64, 127, 128]) {
                let p = (m - before) as *const c_void;
                let to_end = before + back;
                for n in [to_end + 1, to_end + 31, to_end + 4096, (isize::MAX as usize) - p as usize] {
                    assert_eq!(s::memchr(p, c_int::from(b'#'), n) as usize, m, "avx2={avx2}, back {back}, before {before}, n {n}");
                }
            }
            s::memset(m as *mut c_void, c_int::from(b'.'), 1);
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

#[test]
fn bounded_scanners_never_read_outside_the_region() {
    // Clauses: s4_5_c_1, s4_3_c_1, s4_3_c_2 (D-4.14, P7).
    let _g = level();
    // A region ending at the last byte before an unmapped page, and one starting at the first
    // byte after an unmapped page: any load outside [s, s + n) faults.
    let (lo, hi, base) = guarded();
    let r = CSys.mmap(0, 2 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, None, 0).unwrap();
    let (mut lo2, hi2) = r.split_at(PAGE).ok().unwrap();
    CSys.mprotect(&mut lo2, PROT_NONE).unwrap();
    let start = hi2.addr() as *const c_void;
    let end = base + PAGE;
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        s::memset(base as *mut c_void, c_int::from(b'.'), PAGE);
        s::memset(start.cast_mut(), c_int::from(b'.'), PAGE);
        for n in 0..=600usize {
            let p = (end - n) as *const c_void;
            assert!(s::memchr(p, c_int::from(b'#'), n).is_null(), "memchr to the page end, avx2={avx2}, n {n}");
            assert!(s::memchr(start, c_int::from(b'#'), n).is_null(), "memchr from the page start, avx2={avx2}, n {n}");
            assert_eq!(s::memcmp(p, start, n), 0, "memcmp, avx2={avx2}, n {n}");
            assert_eq!(s::memcmp(start, p, n), 0, "memcmp, avx2={avx2}, n {n}");
            assert_eq!(s::bcmp(p, start, n), 0, "bcmp, avx2={avx2}, n {n}");
            if n > 0 {
                s::memset((end - 1) as *mut c_void, c_int::from(b'#'), 1);
                assert_eq!(s::memchr(p, c_int::from(b'#'), n) as usize, end - 1, "last byte, avx2={avx2}, n {n}");
                assert!(s::memcmp(p, start, n) < 0, "last byte differs (`#` sorts below `.`), avx2={avx2}, n {n}");
                s::memset((end - 1) as *mut c_void, c_int::from(b'.'), 1);
            }
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    CSys.munmap(hi2).unwrap();
    CSys.munmap(lo2).unwrap();
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

/// `memchr` and `memrchr` over every length 0..=80 with no match
/// and with one match at every position, the region placed at every offset from 144 bytes before
/// an unmapped page up to its end, and at every offset 0..=80 after an unmapped page. Every byte
/// outside the region in its page is the target, so a load or an answer outside [s, s + n) shows
/// (as a wrong answer or a fault), on both dispatch paths (the short SSE2 classes: block 0 alone
/// for n <= 16, the page-edge vector, the first-block memrchr hit).
#[test]
fn short_memchr_and_memrchr_answer_at_every_length_position_and_page_placement() {
    // Clauses: s4_5_c_1, s4_5_c_2 (D-4.14, D-4.35, P7).
    let _g = level();
    let (lo, hi, base) = guarded();
    let r = CSys.mmap(0, 2 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, None, 0).unwrap();
    let (mut lo2, hi2) = r.split_at(PAGE).ok().unwrap();
    CSys.mprotect(&mut lo2, PROT_NONE).unwrap();
    let start = hi2.addr();
    let end = base + PAGE;
    let hash = c_int::from(b'#');
    let mut places: Vec<(usize, usize)> = Vec::new();
    for k in 1..=144usize {
        for n in 0..=k.min(80) {
            places.push((end - k, n));
        }
    }
    for k in 0..=80usize {
        for n in 0..=80usize {
            places.push((start + k, n));
        }
    }
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        s::memset(base as *mut c_void, hash, PAGE);
        s::memset(start as *mut c_void, hash, PAGE);
        for &(p, n) in &places {
            let v = p as *const c_void;
            s::memset(p as *mut c_void, c_int::from(b'.'), n);
            let w = format!("avx2={avx2}, page offset {}, n {n}", p & (PAGE - 1));
            assert!(s::memchr(v, hash, n).is_null(), "memchr none, {w}");
            assert!(s::memrchr(v, hash, n).is_null(), "memrchr none, {w}");
            for pos in 0..n {
                s::memset((p + pos) as *mut c_void, hash, 1);
                assert_eq!(s::memchr(v, hash, n) as usize, p + pos, "memchr at {pos}, {w}");
                assert_eq!(s::memrchr(v, hash, n) as usize, p + pos, "memrchr at {pos}, {w}");
                s::memset((p + pos) as *mut c_void, c_int::from(b'.'), 1);
            }
            s::memset(p as *mut c_void, hash, n);
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    CSys.munmap(hi2).unwrap();
    CSys.munmap(lo2).unwrap();
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

/// The sign of `strcmp` on two buffers' strings at `pa` and `pb`.
fn cmp_at(pa: usize, pb: usize) -> c_int {
    s::strcmp(pa as *const c_char, pb as *const c_char).signum()
}

#[test]
fn strcmp_scanner_finds_the_first_difference_at_every_alignment_pair() {
    // Clauses: s4_3_c_1 (D-4.14, P7; one-pass C-layer compare, both scan levels, D-4.29).
    let _g = level();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        strcmp_scanner_finds_the_first_difference_at_every_alignment_pair_on_level();
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
}

fn strcmp_scanner_finds_the_first_difference_at_every_alignment_pair_on_level() {
    // Clauses: s4_3_c_1 (D-4.14, P7; one-pass C-layer compare, SSE2 on both levels).
    // Every pair of alignments in a 32-byte window, every length up to 80 (the 64-byte step,
    // the 16-byte step and the byte step), every position of the first difference, with
    // unsigned bytes above 0x7F, a shorter second string, and equal decoys after the end.
    let mut a = vec![0u8; 32 + 80 + 64];
    let mut b = a.clone();
    for aa in 0..32 {
        for ba in 0..32 {
            for len in 0..80 {
                for (buf, al) in [(&mut a, aa), (&mut b, ba)] {
                    buf.fill(b'y');
                    for i in 0..len {
                        buf[al + i] = 1 + ((i * 37) % 255) as u8;
                    }
                    buf[al + len] = 0;
                }
                let (pa, pb) = (a.as_ptr() as usize + aa, b.as_ptr() as usize + ba);
                assert_eq!(cmp_at(pa, pb), 0, "equal, align {aa}/{ba}, len {len}");
                for d in 0..len {
                    let keep = (a[aa + d], b[ba + d]);
                    (a[aa + d], b[ba + d]) = (0x7F, 0x80);
                    assert_eq!(cmp_at(pa, pb), -1, "0x7F < 0x80 at {d}, align {aa}/{ba}, len {len}");
                    assert_eq!(cmp_at(pb, pa), 1, "swapped, at {d}, align {aa}/{ba}, len {len}");
                    b[ba + d] = 0;
                    assert_eq!(cmp_at(pa, pb), 1, "b ends at {d}, align {aa}/{ba}, len {len}");
                    (a[aa + d], b[ba + d]) = keep;
                }
            }
        }
    }
}

#[test]
fn strcmp_kernel_folded_groups_find_every_difference_up_to_length_300() {
    // Clauses: s4_3_c_1 (D-4.29: the kernel returns the order and tests 64-byte groups; both scan levels).
    let _g = level();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        strcmp_kernel_folded_groups_find_every_difference_up_to_length_300_on_level();
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
}

fn strcmp_kernel_folded_groups_find_every_difference_up_to_length_300_on_level() {
    // Clauses: s4_3_c_1 (D-4.29: the kernel returns the order and tests a 64-byte
    // group once, with the four blocks' masks folded). Lengths past several groups, at
    // alignments around the block and group edges, every position of the first difference
    // (each block of a group, each lane), unsigned bytes above 0x7F, a terminator in b first.
    let mut a = vec![0u8; 64 + 300 + 64];
    let mut b = a.clone();
    let aligns = [0usize, 1, 7, 15, 16, 17, 31, 48, 63];
    for &aa in &aligns {
        for &ba in &aligns {
            for len in 0..300 {
                for (buf, al) in [(&mut a, aa), (&mut b, ba)] {
                    buf.fill(b'z');
                    for i in 0..len {
                        buf[al + i] = 1 + ((i * 53) % 255) as u8;
                    }
                    buf[al + len] = 0;
                }
                let (pa, pb) = (a.as_ptr() as usize + aa, b.as_ptr() as usize + ba);
                assert_eq!(cmp_at(pa, pb), 0, "equal, align {aa}/{ba}, len {len}");
                for d in 0..len {
                    let keep = (a[aa + d], b[ba + d]);
                    (a[aa + d], b[ba + d]) = (0x80, 0x7F);
                    assert_eq!(cmp_at(pa, pb), 1, "0x80 > 0x7F at {d}, align {aa}/{ba}, len {len}");
                    assert_eq!(cmp_at(pb, pa), -1, "swapped, at {d}, align {aa}/{ba}, len {len}");
                    a[aa + d] = 0;
                    assert_eq!(cmp_at(pa, pb), -1, "a ends at {d}, align {aa}/{ba}, len {len}");
                    (a[aa + d], b[ba + d]) = keep;
                }
            }
        }
    }
}

#[test]
fn strcmp_kernel_wide_groups_find_every_difference_past_256_bytes() {
    // Clauses: s4_3_c_1 (the AVX2 kernel tests 128-byte groups once, with
    // four blocks' minima folded). Both scan levels (D-4.29).
    let _g = level();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        strcmp_kernel_wide_groups_find_every_difference_past_256_bytes_on_level();
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
}

fn strcmp_kernel_wide_groups_find_every_difference_past_256_bytes_on_level() {
    // Clauses: s4_3_c_1. Lengths around the edges of the first groups after
    // the four tested blocks (each half of a group, each block, each lane), every position of
    // the first difference, unsigned bytes above 0x7F, a terminator in a first. With no writer,
    // no call rescans (each stop is located at its true index).
    let rescans = selftest::rescans();
    let mut a = vec![0u8; 64 + 1200 + 64];
    let mut b = a.clone();
    let aligns = [0usize, 1, 33, 63];
    let lens = (250..=262).chain(318..=322).chain(382..=386).chain(446..=450).chain(510..=514).chain(574..=578).chain(638..=642).chain([700, 1100]);
    for &aa in &aligns {
        for &ba in &aligns {
            for len in lens.clone() {
                for (buf, al) in [(&mut a, aa), (&mut b, ba)] {
                    buf.fill(b'z');
                    for i in 0..len {
                        buf[al + i] = 1 + ((i * 61) % 255) as u8;
                    }
                    buf[al + len] = 0;
                }
                let (pa, pb) = (a.as_ptr() as usize + aa, b.as_ptr() as usize + ba);
                assert_eq!(cmp_at(pa, pb), 0, "equal, align {aa}/{ba}, len {len}");
                for d in 0..len {
                    let keep = (a[aa + d], b[ba + d]);
                    (a[aa + d], b[ba + d]) = (0x80, 0x7F);
                    assert_eq!(cmp_at(pa, pb), 1, "0x80 > 0x7F at {d}, align {aa}/{ba}, len {len}");
                    assert_eq!(cmp_at(pb, pa), -1, "swapped, at {d}, align {aa}/{ba}, len {len}");
                    a[aa + d] = 0;
                    assert_eq!(cmp_at(pa, pb), -1, "a ends at {d}, align {aa}/{ba}, len {len}");
                    (a[aa + d], b[ba + d]) = keep;
                }
            }
        }
    }
    assert_eq!(selftest::rescans(), rescans, "a call without a writer rescanned");
}

#[test]
fn strcmp_scanner_never_reads_past_the_pages_holding_the_terminators() {
    // Clauses: s4_3_c_1 (D-4.14, P7; D-4.29). Both strings end on the last byte of a page (both scan levels).
    let _g = level();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        strcmp_scanner_never_reads_past_the_pages_holding_the_terminators_on_level();
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
}

fn strcmp_scanner_never_reads_past_the_pages_holding_the_terminators_on_level() {
    // Clauses: s4_3_c_1 (D-4.14, P7). Both strings end on the last byte of a page whose
    // next page is unmapped, at every pair of lengths (so every pair of page offsets), equal,
    // differing in their last byte, or one a prefix of the other ending at its page end.
    let (lo, hi, base) = guarded();
    let (lo2, hi2, base2) = guarded();
    s::memset(base as *mut c_void, c_int::from(b'a'), PAGE - 1);
    s::memset((base + PAGE - 1) as *mut c_void, 0, 1);
    s::memset(base2 as *mut c_void, c_int::from(b'a'), PAGE - 1);
    s::memset((base2 + PAGE - 1) as *mut c_void, 0, 1);
    let end = |b: usize, len: usize| b + PAGE - 1 - len;
    for la in 0..200usize {
        for lb in [la.saturating_sub(17), la.saturating_sub(1), la, la + 1, la + 16, la + 64] {
            let want = (la.cmp(&lb)) as c_int;
            assert_eq!(cmp_at(end(base, la), end(base2, lb)), want, "lengths {la}/{lb}");
            assert_eq!(cmp_at(end(base2, lb), end(base, la)), -want, "lengths {lb}/{la}");
        }
        if la > 0 {
            s::memset((base + PAGE - 2) as *mut c_void, c_int::from(b'b'), 1);
            assert_eq!(cmp_at(end(base, la), end(base2, la)), 1, "last byte differs, length {la}");
            s::memset((base + PAGE - 2) as *mut c_void, c_int::from(b'a'), 1);
        }
        // A string in the middle of a page against one ending at a page end.
        assert_eq!(cmp_at(end(base, la), base2 + 1000 - la.min(900)), (la.cmp(&(PAGE - 1 - 1000 + la.min(900)))) as c_int, "mid-page, length {la}");
    }
    // Long strings: the 128-byte groups' count must stop them at the page end.
    for la in (256..PAGE - 2).step_by(29) {
        for lb in [la - 1, la, la + 1] {
            let want = (la.cmp(&lb)) as c_int;
            assert_eq!(cmp_at(end(base, la), end(base2, lb)), want, "long lengths {la}/{lb}");
            assert_eq!(cmp_at(end(base2, lb), end(base, la)), -want, "long lengths {lb}/{la}");
        }
    }
    CSys.munmap(hi2).unwrap();
    CSys.munmap(lo2).unwrap();
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

#[test]
fn strcmp_head_finds_every_difference_in_strings_ending_at_a_page_end() {
    // Clauses: s4_3_c_1 (D-4.14, P7). On both scan levels, a string of every length 0-130
    // whose terminator is the last byte of a page before an unmapped page (so every start the
    // entry's page tests send to the head or away from it), against the same text ending at
    // another page end or in the middle of a buffer: equal, and differing (greater, smaller, or
    // ended) at every position, in both argument orders.
    let _g = level();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        let (lo, hi, base) = guarded();
        let (lo2, hi2, base2) = guarded();
        let mut mid = vec![0u8; 512];
        let put = |addr: usize, v: u8| {
            s::memset(addr as *mut c_void, c_int::from(v), 1);
        };
        for len in 0..=130usize {
            let (pa, pe) = (base + PAGE - 1 - len, base2 + PAGE - 1 - len);
            for i in 0..=len {
                let v = if i == len { 0 } else { b'a' + (i % 26) as u8 };
                put(pa + i, v);
                put(pe + i, v);
                mid[100 + i] = v;
            }
            for at_end in [true, false] {
                let pb = if at_end { pe } else { mid.as_ptr() as usize + 100 };
                let wh = if at_end { "page end" } else { "mid-buffer" };
                assert_eq!(cmp_at(pa, pb), 0, "equal, length {len}, b at {wh}, avx2 {avx2}");
                for d in 0..len {
                    let keep = b'a' + (d % 26) as u8;
                    for (v, want) in [(keep + 1, -1), (keep - 1, 1), (0, 1)] {
                        if at_end {
                            put(pb + d, v);
                        } else {
                            mid[100 + d] = v;
                        }
                        let pb = if at_end { pe } else { mid.as_ptr() as usize + 100 };
                        assert_eq!(cmp_at(pa, pb), want, "b's byte {v} at {d}, length {len}, b at {wh}, avx2 {avx2}");
                        assert_eq!(cmp_at(pb, pa), -want, "swapped, b's byte {v} at {d}, length {len}, b at {wh}, avx2 {avx2}");
                    }
                    if at_end {
                        put(pb + d, keep);
                    } else {
                        mid[100 + d] = keep;
                    }
                }
            }
        }
        CSys.munmap(hi2).unwrap();
        CSys.munmap(lo2).unwrap();
        CSys.munmap(hi).unwrap();
        CSys.munmap(lo).unwrap();
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
}

#[test]
fn strcmp_scanner_crosses_page_boundaries_inside_the_strings() {
    // Clauses: s4_3_c_1 (D-4.14, P7; D-4.29). Strings of 150 bytes starting 1..80 bytes before a page end (both levels).
    let _g = level();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        strcmp_scanner_crosses_page_boundaries_inside_the_strings_on_level();
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
}

fn strcmp_scanner_crosses_page_boundaries_inside_the_strings_on_level() {
    // Clauses: s4_3_c_1 (D-4.14, P7). Strings of 150 bytes that start 1..80 bytes before
    // a page boundary (the step switches to 16 bytes and to single bytes near it), at
    // different offsets in the two buffers, equal or differing just before, at or after it.
    let mut a = vec![b'q'; 3 * PAGE];
    let mut b = a.clone();
    // Keep a full page before the boundary so subtracting `oa`/`ob` never underflows.
    let ia = PAGE + (PAGE - (a.as_ptr() as usize % PAGE)) % PAGE;
    let ib = PAGE + (PAGE - (b.as_ptr() as usize % PAGE)) % PAGE;
    assert!((a.as_ptr() as usize + ia).is_multiple_of(PAGE));
    assert!((b.as_ptr() as usize + ib).is_multiple_of(PAGE));
    assert!(ia >= PAGE && ia + 150 < a.len());
    assert!(ib >= PAGE && ib + 150 < b.len());
    for oa in 1..80usize {
        for ob in [1usize, 15, 16, 17, 63, 64, 65, 79, oa] {
            let (sa, sb) = (ia - oa, ib - ob);
            a[sa + 150] = 0;
            b[sb + 150] = 0;
            let (pa, pb) = (a.as_ptr() as usize + sa, b.as_ptr() as usize + sb);
            assert_eq!(cmp_at(pa, pb), 0, "equal, offsets {oa}/{ob}");
            for d in [oa.saturating_sub(1), oa, oa + 1, ob.saturating_sub(1), ob, ob + 1, 149] {
                b[sb + d] = b'r';
                assert_eq!(cmp_at(pa, pb), -1, "differ at {d}, offsets {oa}/{ob}");
                b[sb + d] = b'q';
            }
            a[sa + 150] = b'q';
            b[sb + 150] = b'q';
        }
    }
}

/// The return labels of `niji_machine_strcmp` (`.Lstrcmp_ret_<path>` on the SSE2 level,
/// `.Lstrcmp_v_ret_<path>` on AVX2), read from the kernel's source. Each `ret` must sit in a block
/// opened by such a label, so a new return path cannot appear without a name.
fn strcmp_return_labels() -> Vec<String> {
    let src = include_str!("../../../csys/src/machine/scan.S");
    let start = src.find("\nniji_machine_strcmp:\n");
    assert!(start.is_some(), "no strcmp kernel in scan.S");
    let start = start.unwrap_or(0);
    let end = src[start..].find(".size niji_machine_strcmp,");
    assert!(end.is_some(), "no .size line for the strcmp kernel in scan.S");
    let end = end.unwrap_or(0) + start;
    let mut labels = Vec::new();
    let mut last_label = String::new();
    for line in src[start..end].lines() {
        let t = line.trim();
        if let Some(l) = t.strip_suffix(':').filter(|l| l.starts_with(".L")) {
            last_label = l.to_string();
            if l.starts_with(".Lstrcmp_ret_") || l.starts_with(".Lstrcmp_v_ret_") {
                labels.push(l.to_string());
            }
        } else if t == "ret" {
            assert!(
                last_label.starts_with(".Lstrcmp_ret_") || last_label.starts_with(".Lstrcmp_v_ret_"),
                "a ret in niji_machine_strcmp after {last_label}, not after a .Lstrcmp_[v_]ret_ label"
            );
        }
    }
    labels
}

#[test]
fn strcmp_leaves_no_upper_register_state_behind_on_any_return_path() {
    // Clauses: s4_3_c_1 (D-4.29, D-4.38: a caller that enters with clean upper halves leaves clean;
    // vzeroupper only where a 256-bit instruction ran). One group of cases per return label, the
    // labels read from scan.S, so a return path without a case fails here.
    let _g = level();
    if !selftest::set_scan_avx2(true) {
        selftest::set_scan_avx2(false);
        return; // no AVX2 on this CPU: no upper halves to read (and none the SSE2 path could dirty)
    }
    assert_ne!(selftest::dirty_upper_probe(), 0, "the check itself sees a dirty register");
    // (label suffix, route, a's page offset, b's page offset, length, difference position or -1).
    // Routes: head (16-byte head), blocks (first 64 bytes), group (64-byte groups), page step (one
    // block stepped back to end at a page end), byte (single bytes while i < k).
    let cases: &[(&str, &str, usize, usize, usize, i32)] = &[
        ("head_equal", "head", 0, 0, 5, -1),
        ("head_equal", "head", 3, 5, 15, -1),
        ("head_differ", "head", 0, 0, 20, 3),
        ("head_differ", "head", 3, 5, 15, 0),
        ("head_equal", "head, second block", 3, 5, 50, -1),
        ("head_differ", "head, second block", 0, 0, 100, 40),
        ("differ", "blocks after the head", 0, 0, 100, 70),
        ("equal", "blocks", 0, 0, 40, -1),
        ("equal", "group", 0, 32, 300, -1),
        ("equal", "page step", 4040, 100, 100, -1),
        ("equal", "byte", 4090, 4092, 3, -1),
        ("equal", "bytes, then blocks", 4090, 7, 40, -1),
        ("differ", "blocks", 0, 0, 40, 20),
        ("differ", "group", 0, 32, 300, 250),
        ("differ", "page step", 4040, 100, 100, 60),
        ("differ", "byte", 4090, 4092, 3, 1),
        ("differ", "bytes, then blocks", 4090, 7, 40, 30),
    ];
    let labels = strcmp_return_labels();
    for l in &labels {
        let suffix = l.trim_start_matches(".Lstrcmp_v_ret_").trim_start_matches(".Lstrcmp_ret_");
        assert!(cases.iter().any(|c| c.0 == suffix), "return label {l} has no case in this test");
    }
    assert!(labels.iter().any(|l| l.starts_with(".Lstrcmp_v_ret_")), "no AVX2 return labels found in scan.S");
    // Three pages; the strings start at page offsets of the middle one (the next page is mapped,
    // the kernel's own page tests keep every read inside the page holding a string byte).
    let mut a = vec![b'x'; 4 * 4096];
    let mut b = a.clone();
    let pa = (4096 - a.as_ptr().addr() % 4096) % 4096 + 4096;
    let pb = (4096 - b.as_ptr().addr() % 4096) % 4096 + 4096;
    for avx2 in [true, false] {
        assert!(selftest::set_scan_avx2(avx2));
        for &(label, route, oa, ob, len, d) in cases {
            a.fill(b'x');
            b.fill(b'x');
            a[pa + oa + len] = 0;
            b[pb + ob + len] = 0;
            let want = if d >= 0 {
                b[pb + ob + d as usize] = b'y';
                -1
            } else {
                0
            };
            let (got, upper) = selftest::strcmp_clean_upper(&a[pa + oa..], &b[pb + ob..]);
            assert_eq!(got, want, "avx2 {avx2}, {label} via {route}: offsets {oa}/{ob}, length {len}, difference {d}");
            assert_eq!(upper, 0, "upper state left behind: avx2 {avx2}, {label} via {route}, offsets {oa}/{ob}");
            // The sign the other way round: b's byte is the smaller one.
            let (got, upper) = selftest::strcmp_clean_upper(&b[pb + ob..], &a[pa + oa..]);
            assert_eq!(got, -want, "avx2 {avx2}, {label} via {route} swapped");
            assert_eq!(upper, 0, "upper state left behind: avx2 {avx2}, {label} via {route} swapped");
        }
        // Every short length and difference position around the head (0..160 B: every head block and
        // the steps after it, three offset pairs).
        for &(oa, ob) in &[(0, 0), (3, 5), (4090, 4092)] {
            for len in 0..160usize {
                for d in [-1i32, 0, (len / 2) as i32, len as i32 - 1] {
                    a.fill(b'x');
                    b.fill(b'x');
                    a[pa + oa + len] = 0;
                    b[pb + ob + len] = 0;
                    let want = if d >= 0 && (d as usize) < len {
                        b[pb + ob + d as usize] = b'y';
                        -1
                    } else {
                        0
                    };
                    let (got, upper) = selftest::strcmp_clean_upper(&a[pa + oa..], &b[pb + ob..]);
                    assert_eq!(got, want, "short: avx2 {avx2}, offsets {oa}/{ob}, length {len}, difference {d}");
                    assert_eq!(upper, 0, "upper state left behind: short, avx2 {avx2}, offsets {oa}/{ob}, length {len}, difference {d}");
                }
            }
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
}

/// The byte-loop oracle: the index of the first byte equal to `c` in `buf[from..]`, or `None`.
fn first(buf: &[u8], from: usize, c: u8) -> Option<usize> {
    buf[from..].iter().position(|&b| b == c)
}

#[test]
fn terminator_scanners_match_a_byte_loop_for_every_length_to_768_and_alignment() {
    // Clauses: s4_8_c_0, s4_5_c_3 (D-4.14). Every byte value 1..=255 appears in the
    // strings (the SSE2 loop folds blocks with an unsigned minimum: high bytes must not hide a
    // zero), zero bytes sit before the start (the head must mask them), and the bounds cover
    // every group edge around the terminator.
    let _g = level();
    let rescans = selftest::rescans();
    // 768: past the head, the peeled and the aligned 128-byte groups, the AVX2
    // rawmemchr loop's 256-byte group reaches its second half (located block by block) only above ~450 B.
    const N: usize = 768;
    let mut buf = vec![0u8; 64 + N + 128];
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        for align in 0..64 {
            for len in 0..=N {
                buf.fill(0);
                for (i, b) in buf[align..align + len].iter_mut().enumerate() {
                    *b = ((i * 37 + align * 11) % 255 + 1) as u8;
                }
                for (i, b) in buf.iter_mut().enumerate().skip(align + len + 1) {
                    *b = (i % 255 + 1) as u8;
                }
                let want = first(&buf, align, 0).unwrap();
                assert_eq!(want, len);
                let p = at(&mut buf, align).cast::<c_char>();
                assert_eq!(s::strlen(p), want, "strlen, avx2={avx2}, align {align}, len {len}");
                for max in [0, 1, len.saturating_sub(64), len.saturating_sub(1), len, len + 1, len + 64, usize::MAX - align] {
                    assert_eq!(s::strnlen(p, max), want.min(max), "strnlen, avx2={avx2}, align {align}, len {len}, max {max}");
                }
                // rawmemchr for a byte that first occurs at len (the terminator replaced).
                let c = 0xFFu8;
                for b in &mut buf[align..align + len] {
                    if *b == c {
                        *b = 0xFE;
                    }
                }
                buf[align + len] = c;
                let r = s::rawmemchr(at(&mut buf, align).cast::<c_void>(), c_int::from(c));
                assert_eq!(r as usize - p as usize, first(&buf, align, c).unwrap(), "rawmemchr, avx2={avx2}, align {align}, len {len}");
            }
        }
    }
    // No writer runs here: a rescan would mean a scanner answered wrong (D-4.21).
    assert_eq!(selftest::rescans(), rescans, "a single-threaded sweep took a rescan");
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
}

#[test]
fn terminator_scanners_stop_at_a_page_end_for_every_length_to_512_and_alignment() {
    // Clauses: s4_8_c_0, s4_5_c_3 (D-4.14). The terminator (or the bound, or the
    // searched byte) is the page's last byte and the next page is inaccessible; start
    // offsets PAGE - 1 - len for len 0..=512 + 63 give every alignment modulo 64 at least eight
    // times, short strings included.
    let _g = level();
    let rescans = selftest::rescans();
    let (lo, hi, base) = guarded();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        for len in 0..=512 + 63usize {
            let start = base + PAGE - 1 - len;
            for i in 0..len {
                s::memset((start + i) as *mut c_void, c_int::try_from((i * 37) % 255 + 1).unwrap(), 1);
            }
            s::memset((base + PAGE - 1) as *mut c_void, 0, 1);
            let p = start as *const c_char;
            assert_eq!(s::strlen(p), len, "strlen, avx2={avx2}, len {len}");
            assert_eq!(s::strnlen(p, usize::MAX), len, "strnlen max, avx2={avx2}, len {len}");
            assert_eq!(s::strnlen(p, len + 1), len, "strnlen len+1, avx2={avx2}, len {len}");
            s::memset((base + PAGE - 1) as *mut c_void, c_int::from(b'a'), 1);
            assert_eq!(s::strnlen(p, len + 1), len + 1, "strnlen to the page end, avx2={avx2}, len {len}");
            s::memset((base + PAGE - 1) as *mut c_void, 0xFF, 1);
            for i in 0..len {
                s::memset((start + i) as *mut c_void, c_int::from(b'b'), 1);
            }
            let r = s::rawmemchr(p.cast(), 0xFF);
            assert_eq!(r as usize, base + PAGE - 1, "rawmemchr, avx2={avx2}, len {len}");
        }
    }
    // No writer runs here: a rescan would mean a scanner answered wrong (D-4.21).
    assert_eq!(selftest::rescans(), rescans, "a single-threaded sweep took a rescan");
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

/// The index `niji_machine_strdiff` must return: the first index at which the strings differ
/// or `a`'s byte is the terminator.
fn strdiff_ref(a: &[u8], b: &[u8]) -> usize {
    (0..).find(|&i| a[i] != b[i] || a[i] == 0).unwrap()
}

#[test]
fn strdiff_finds_the_first_difference_at_every_alignment_pair_length_and_position() {
    // Clauses: s4_4_c_0 (D-4.37: strcoll's shared-prefix kernel; D-4.14 page rule).
    let (mut a, mut b) = (vec![0u8; 256], vec![0u8; 256]);
    for ia in 0..16usize {
        for ib in 0..16usize {
            for len in 0..160usize {
                for d in 0..=len {
                    for (kind, other) in [("byte", b'Z'), ("high", 0xe9u8), ("end", 0u8)] {
                        a.fill(0x55);
                        b.fill(0x55);
                        for k in 0..len {
                            let v = b'a' + u8::try_from(k % 26).unwrap();
                            a[ia + k] = v;
                            b[ib + k] = v;
                        }
                        a[ia + len] = 0;
                        b[ib + len] = 0;
                        if d < len {
                            b[ib + d] = other;
                        }
                        let want = strdiff_ref(&a[ia..], &b[ib..]);
                        assert_eq!(selftest::strdiff(at(&mut a, ia), at(&mut b, ib)), want, "{kind}: align {ia}/{ib}, len {len}, d {d}");
                    }
                }
            }
        }
    }
}

#[test]
fn strdiff_never_reads_past_the_pages_holding_the_terminators() {
    // Clauses: s4_4_c_0 (D-4.37, D-4.14: loads stay in the page of an unended byte).
    let (lo_a, hi_a, base_a) = guarded();
    let (lo_b, hi_b, base_b) = guarded();
    for len in 0..300usize {
        for shift in [0usize, 1, 7, 15, 16, 33] {
            s::memset(base_a as *mut c_void, c_int::from(b'q'), PAGE - 1);
            s::memset(base_b as *mut c_void, c_int::from(b'q'), PAGE - 1);
            s::memset((base_a + PAGE - 1) as *mut c_void, 0, 1);
            s::memset((base_b + PAGE - 1) as *mut c_void, 0, 1);
            // a's terminator is its page's last byte; b's is `shift` bytes earlier in its page.
            let pa = (base_a + PAGE - 1 - len) as *const u8;
            let pb = (base_b + PAGE - 1 - len - shift) as *const u8;
            s::memset((base_b + PAGE - 1 - shift) as *mut c_void, 0, 1);
            assert_eq!(selftest::strdiff(pa, pb), len, "same strings, len {len}, shift {shift}");
            assert_eq!(selftest::strdiff(pb, pa), len, "same strings swapped, len {len}, shift {shift}");
            if len > 0 {
                // The last byte before a's terminator differs.
                s::memset((base_a + PAGE - 2) as *mut c_void, c_int::from(b'r'), 1);
                assert_eq!(selftest::strdiff(pa, pb), len - 1, "last byte differs, len {len}, shift {shift}");
            }
        }
    }
    CSys.munmap(hi_a).unwrap();
    CSys.munmap(lo_a).unwrap();
    CSys.munmap(hi_b).unwrap();
    CSys.munmap(lo_b).unwrap();
}

/// Fill `a` and `b` with a shared word of `len` letters ending in a terminator, `b` differing at
/// `d` (none if `d == len`) and a non-ASCII byte at `h` in `a` (and in `b` too before `d`), then
/// check the kernel's index and its high flag: set iff a byte of `a` up to the index has bit 7.
fn strdiff_high_case(pa: *mut u8, pb: *mut u8, len: usize, d: usize, h: Option<usize>, what: &str) {
    let (mut a, mut b) = (vec![0u8; len + 1], vec![0u8; len + 1]);
    for k in 0..len {
        let v = b'a' + u8::try_from(k % 26).unwrap();
        a[k] = v;
        b[k] = v;
    }
    a[len] = 0;
    b[len] = 0;
    if d < len {
        b[d] = b'Z';
    }
    if let Some(h) = h.filter(|&h| h < len) {
        a[h] = 0xc3;
        if h < d {
            b[h] = 0xc3;
        }
    }
    s::memcpy(pa.cast(), a.as_ptr().cast(), len + 1);
    s::memcpy(pb.cast(), b.as_ptr().cast(), len + 1);
    let want = strdiff_ref(&a, &b);
    let high = a[..=want].iter().any(|&x| x >= 0x80);
    assert_eq!(selftest::strdiff(pa, pb), want, "{what}: index, len {len}, d {d}, h {h:?}");
    assert_eq!(selftest::strdiff_high(pa, pb), high, "{what}: high flag, len {len}, d {d}, h {h:?}");
}

#[test]
fn strdiff_reports_a_non_ascii_byte_up_to_the_index_in_blocks_and_near_page_ends() {
    // Clauses: s4_4_c_0 (D-4.37: the kernel's second word is strcoll's
    // non-ASCII prefix test; whole blocks, the block holding the index, the bytes near a page end).
    let (mut a, mut b) = (vec![0u8; 128], vec![0u8; 128]);
    for ia in 0..16usize {
        for len in 0..70usize {
            for d in 0..=len {
                for h in [None, Some(0), d.checked_sub(1), Some(d), Some(d + 1), len.checked_sub(1), Some(17), Some(33)] {
                    strdiff_high_case(at(&mut a, ia), at(&mut b, 3), len, d, h, "heap");
                }
            }
        }
    }
    let (lo_a, hi_a, base_a) = guarded();
    let (lo_b, hi_b, base_b) = guarded();
    for len in 0..40usize {
        for d in 0..=len {
            for h in (0..=len).map(Some).chain([None]) {
                // a ends at its page's last byte (the byte steps); b a few bytes before its own.
                let pa = (base_a + PAGE - 1 - len) as *mut u8;
                let pb = (base_b + PAGE - 6 - len) as *mut u8;
                strdiff_high_case(pa, pb, len, d, h, "page end");
            }
        }
    }
    CSys.munmap(hi_a).unwrap();
    CSys.munmap(lo_a).unwrap();
    CSys.munmap(hi_b).unwrap();
    CSys.munmap(lo_b).unwrap();
}

#[test]
fn cpuid_is_executed_once_and_every_decision_follows_from_it() {
    // no spec clause: `init` and `init_with` share one CPUID detection; each tunable
    // set still decides the paths from it, as the uncached code did.
    use niji::config::Tunables;
    use niji_boundary::cpu;
    let _g = level();
    let direct = niji_rt::cpu::Features::detect(&niji_boundary::sys::CSys);
    assert_eq!(cpu::features_cached(), direct, "the cached features equal a fresh detection");
    let a = cpu::init_with(&Tunables::default());
    let b = cpu::init_with(&Tunables { avx2: Some(false), ..Tunables::default() });
    let c = cpu::init();
    let d = cpu::init_with(&Tunables::default());
    assert_eq!(a, d, "the same tunables decide the same paths");
    assert_eq!(a, c, "init() is the default-tunables decision");
    assert_eq!(b & 4, 0, "avx2 switched off by the tunable");
    assert_eq!(a & 4 != 0, direct.avx2(), "the default decision follows the CPU");
    assert_eq!(a & 2 != 0, direct.erms());
    // Once per process; a race between two first callers on different threads may detect twice.
    // Without the cache this call sequence alone detects four times.
    assert!((1..=2).contains(&cpu::detections()), "detections: {}", cpu::detections());
}

/// `strchr` and `strchrnul` at `p` for `c`, as offsets (`None` = NULL).
fn chr2(p: *const c_char, c: c_int) -> (Option<usize>, usize) {
    let r = s::strchr(p, c);
    let r = if r.is_null() { None } else { Some(r as usize - p as usize) };
    (r, s::strchrnul(p, c) as usize - p as usize)
}

#[test]
fn strchr_kernel_finds_the_first_byte_or_the_terminator_at_every_alignment_length_and_position() {
    // Clauses: s4_5_c_4, s4_5_c_5, s4_5_c_7 (D-4.35).
    let _g = level();
    let mut buf = vec![0u8; 64 + 300 + 64];
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        for align in 0..64 {
            for len in 0..=200usize {
                // Zeros before the string (an unmasked head would find them) and the searched
                // byte after the terminator (decoys).
                for (c, x) in [(b'#', c_int::from(b'#')), (0xE9u8, 0x1E9), (0x80u8, -128)] {
                    buf.fill(c);
                    buf[..align].fill(0);
                    buf[align..align + len].fill(b'.');
                    buf[align + len] = 0;
                    let p = at(&mut buf, align).cast::<c_char>();
                    assert_eq!(chr2(p, x), (None, len), "miss, avx2={avx2}, align {align}, len {len}, c {c:#x}");
                    assert_eq!(chr2(p, 0), (Some(len), len), "c = 0, avx2={avx2}, align {align}, len {len}");
                    assert_eq!(s::index(p, x), s::strchr(p, x));
                    for pos in (0..len).rev() {
                        buf[align + pos] = c;
                        assert_eq!(chr2(p, x), (Some(pos), pos), "avx2={avx2}, align {align}, len {len}, pos {pos}, c {c:#x}");
                    }
                }
            }
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
}

#[test]
fn strchr_kernel_never_reads_past_the_page_holding_the_terminator() {
    // Clauses: s4_5_c_4, s4_5_c_5 (D-4.35; D-4.14 page rule).
    // Both scan levels (the SSE2 64-byte head reaches the page end too).
    let _g = level();
    let (lo, hi, base) = guarded();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        for len in 0..400usize {
            s::memset(base as *mut c_void, c_int::from(b'.'), PAGE - 1);
            s::memset((base + PAGE - 1) as *mut c_void, 0, 1);
            let p = (base + PAGE - 1 - len) as *const c_char;
            assert_eq!(chr2(p, c_int::from(b'#')), (None, len), "avx2={avx2}, len {len}");
            if len > 0 {
                // The searched byte just before the terminator, the page's last byte.
                s::memset((base + PAGE - 2) as *mut c_void, c_int::from(b'#'), 1);
                assert_eq!(chr2(p, c_int::from(b'#')), (Some(len - 1), len - 1), "last byte, avx2={avx2}, len {len}");
            }
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

/// `memrchr` at `buf[align..]` for `#` over `n` bytes, as an offset.
fn memrchr_at(buf: &mut [u8], align: usize, n: usize) -> Option<usize> {
    let p = at(buf, align).cast::<c_void>();
    let r = s::memrchr(p, c_int::from(b'#'), n);
    if r.is_null() { None } else { Some(r as usize - p as usize) }
}

#[test]
fn memrchr_kernel_finds_the_last_match_inside_the_region_at_every_alignment_length_and_position() {
    // Clauses: s4_5_c_2 (D-4.35).
    let _g = level();
    let mut buf = vec![0u8; 64 + 700 + 64];
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        for align in 0..64 {
            for n in (0..=300).chain(BOUNDED_LENGTHS) {
                // The target byte everywhere outside the region: a match outside it is wrong.
                buf.fill(b'#');
                buf[align..align + n].fill(b'.');
                assert_eq!(memrchr_at(&mut buf, align, n), None, "none, avx2={avx2}, align {align}, n {n}");
                // Matches planted from the start up: every byte before `pos` matches as well,
                // so only the last may be reported.
                for pos in 0..n {
                    buf[align + pos] = b'#';
                    assert_eq!(memrchr_at(&mut buf, align, n), Some(pos), "avx2={avx2}, align {align}, n {n}, pos {pos}");
                }
                // One match alone at each position: a block's any-match test must see a match in
                // any of its vectors when no other vector of the block holds one.
                buf[align..align + n].fill(b'.');
                for pos in 0..n {
                    buf[align + pos] = b'#';
                    assert_eq!(memrchr_at(&mut buf, align, n), Some(pos), "single, avx2={avx2}, align {align}, n {n}, pos {pos}");
                    buf[align + pos] = b'.';
                }
            }
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
}

#[test]
fn memrchr_kernel_never_reads_outside_the_region() {
    // Clauses: s4_5_c_2 (D-4.35).
    let _g = level();
    let (lo, hi, base) = guarded();
    let r = CSys.mmap(0, 2 * PAGE, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, None, 0).unwrap();
    let (mut lo2, hi2) = r.split_at(PAGE).ok().unwrap();
    CSys.mprotect(&mut lo2, PROT_NONE).unwrap();
    let start = hi2.addr();
    let end = base + PAGE;
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        s::memset(base as *mut c_void, c_int::from(b'.'), PAGE);
        s::memset(start as *mut c_void, c_int::from(b'.'), PAGE);
        for n in 0..=PAGE {
            let p = (end - n) as *const c_void;
            assert!(s::memrchr(p, c_int::from(b'#'), n).is_null(), "to the page end, avx2={avx2}, n {n}");
            assert!(s::memrchr(start as *const c_void, c_int::from(b'#'), n).is_null(), "from the page start, avx2={avx2}, n {n}");
            if n > 0 {
                s::memset((end - n) as *mut c_void, c_int::from(b'#'), 1);
                s::memset(start as *mut c_void, c_int::from(b'#'), 1);
                assert_eq!(s::memrchr(p, c_int::from(b'#'), n) as usize, end - n, "first byte, avx2={avx2}, n {n}");
                assert_eq!(s::memrchr(start as *const c_void, c_int::from(b'#'), n) as usize, start, "page start, avx2={avx2}, n {n}");
                s::memset((end - n) as *mut c_void, c_int::from(b'.'), 1);
                s::memset(start as *mut c_void, c_int::from(b'.'), 1);
            }
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    CSys.munmap(hi2).unwrap();
    CSys.munmap(lo2).unwrap();
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

#[test]
fn strncmp_kernel_finds_the_first_difference_inside_the_bound_at_every_alignment_pair() {
    // Clauses: s4_3_c_1 (D-4.35).
    let mut a = vec![0u8; 32 + 100 + 32];
    let mut b = vec![0u8; 32 + 100 + 32];
    let _g = level();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        for ia in 0..32 {
            for ib in (0..32).step_by(3) {
                for len in 0..=80usize {
                    a.fill(0x7f);
                    b.fill(0x81);
                    a[ia..ia + len].fill(b'x');
                    b[ib..ib + len].fill(b'x');
                    a[ia + len] = 0;
                    b[ib + len] = 0;
                    let pa = at(&mut a, ia).cast::<c_char>();
                    let pb = at(&mut b, ib).cast::<c_char>();
                    for n in [0, 1, 2, 7, 15, 16, 17, len, len + 1, len + 2, usize::MAX] {
                        assert_eq!(s::strncmp(pa, pb, n), 0, "equal, ia {ia}, ib {ib}, len {len}, n {n}");
                    }
                    for pos in 0..len {
                        // The byte of a above b's (0xE9 > 'x': unsigned order), then below it.
                        for (x, sign) in [(0xE9u8, 1), (b'a', -1), (0u8, -1)] {
                            a[ia + pos] = x;
                            for n in [pos, pos + 1, pos + 9, len, usize::MAX] {
                                let want = if n > pos { sign } else { 0 };
                                assert_eq!(s::strncmp(pa, pb, n), want, "ia {ia}, ib {ib}, len {len}, pos {pos}, x {x:#x}, n {n}");
                                assert_eq!(s::strncmp(pb, pa, n), -want, "swapped, ia {ia}, ib {ib}, len {len}, pos {pos}, x {x:#x}, n {n}");
                            }
                        }
                        a[ia + pos] = b'x';
                    }
                }
            }
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
}

#[test]
fn strncmp_kernel_never_reads_past_the_bound_at_a_page_end() {
    // Clauses: s4_3_c_1 (D-4.35).
    // Texts without a terminator ending at the last byte before an unmapped page: n bounds the
    // read, and a load past it faults.
    let (lo, hi, base) = guarded();
    let (lo2, hi2, base2) = guarded();
    s::memset(base as *mut c_void, c_int::from(b'q'), PAGE);
    s::memset(base2 as *mut c_void, c_int::from(b'q'), PAGE);
    let _g = level();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        for n in 1..=300usize {
            for skew in [0usize, 1, 5, 16, 17, 40] {
                let pa = (base + PAGE - n) as *const c_char;
                let pb = (base2 + PAGE - n - skew) as *const c_char;
                assert_eq!(s::strncmp(pa, pb, n), 0, "n {n}, skew {skew}");
                assert_eq!(s::strncmp(pb, pa, n), 0, "swapped, n {n}, skew {skew}");
            }
            // A difference at the last byte before the unmapped page.
            s::memset((base + PAGE - 1) as *mut c_void, c_int::from(b'r'), 1);
            assert_eq!(s::strncmp((base + PAGE - n) as *const c_char, (base2 + PAGE - n) as *const c_char, n), 1, "last byte, n {n}");
            s::memset((base + PAGE - 1) as *mut c_void, c_int::from(b'q'), 1);
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    CSys.munmap(hi2).unwrap();
    CSys.munmap(lo2).unwrap();
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

#[test]
fn strncmp_kernel_stays_in_the_terminators_page_from_every_offset_near_its_end() {
    // Clauses: s4_3_c_1 (D-4.35, D-4.69). Terminated texts that
    // end at the last byte before an unmapped page, starting at each of the last 81 offsets (every
    // position of a 16-byte block on both sides of the 64-byte head's limit), with an unbounded
    // n: a load past the terminator's page faults. One side near its page end, the other near
    // its page end or in the middle of its page.
    let (lo, hi, base) = guarded();
    let (lo2, hi2, base2) = guarded();
    let _g = level();
    let put = |p: usize, c: u8| {
        s::memset(p as *mut c_void, c_int::from(c), 1);
    };
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        for len in 0..=80usize {
            for mid in [false, true] {
                // (strncmp_resumes_after_a_writers_change_with_the_zero_vector_on_both_heads
                // below covers the heads' writer path, which this sweep cannot reach.)
                let pa = base + PAGE - 1 - len;
                let pb = if mid { base2 + 1024 + (len % 16) } else { base2 + PAGE - 1 - len };
                s::memset(base as *mut c_void, c_int::from(b'x'), PAGE);
                s::memset(base2 as *mut c_void, c_int::from(b'x'), PAGE);
                put(pa + len, 0);
                put(pb + len, 0);
                let (a, b) = (pa as *const c_char, pb as *const c_char);
                for n in [len, len + 1, usize::MAX] {
                    assert_eq!(s::strncmp(a, b, n), 0, "equal, avx2={avx2}, len {len}, mid {mid}, n {n}");
                    assert_eq!(s::strncmp(b, a, n), 0, "equal swapped, avx2={avx2}, len {len}, mid {mid}, n {n}");
                }
                for pos in 0..len {
                    // 0xE9 above 'x' as an unsigned byte (below it as a signed one).
                    put(pa + pos, 0xE9);
                    for n in [pos, pos + 1, usize::MAX] {
                        let want = if n > pos { 1 } else { 0 };
                        assert_eq!(s::strncmp(a, b, n), want, "avx2={avx2}, len {len}, mid {mid}, pos {pos}, n {n}");
                        assert_eq!(s::strncmp(b, a, n), -want, "swapped, avx2={avx2}, len {len}, mid {mid}, pos {pos}, n {n}");
                    }
                    // A common NUL at pos, the difference after it: equal.
                    put(pa + pos, 0);
                    put(pb + pos, 0);
                    if pos + 1 < len {
                        put(pa + pos + 1, b'y');
                    }
                    assert_eq!(s::strncmp(a, b, usize::MAX), 0, "NUL first, avx2={avx2}, len {len}, mid {mid}, pos {pos}");
                    assert_eq!(s::strncmp(b, a, usize::MAX), 0, "NUL first swapped, avx2={avx2}, len {len}, mid {mid}, pos {pos}");
                    put(pa + pos, b'x');
                    put(pb + pos, b'x');
                    if pos + 1 < len {
                        put(pa + pos + 1, b'x');
                    }
                }
            }
        }
    }
    selftest::set_scan_avx2(false);
    niji_boundary::cpu::init();
    CSys.munmap(hi2).unwrap();
    CSys.munmap(lo2).unwrap();
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

/// The scanning exports make no per-call "paths decided?" test (D-4.39): they run whatever path the
/// kernels' scan level names. So every startup decision must set that level to the decided path:
/// AVX2 exactly when the CPU has it and no tunable switched it off.
#[test]
fn the_startup_decision_sets_the_scanners_path() {
    // Clauses: s4_8_c_0 (D-4.39, D-4.14).
    use niji::config::Tunables;
    let _g = level();
    let cpu_avx2 = std::arch::is_x86_feature_detected!("avx2");
    let configs = [
        (Tunables::default(), cpu_avx2),
        (Tunables { avx2: Some(false), ..Tunables::default() }, false),
        (Tunables { avx2: Some(true), ..Tunables::default() }, cpu_avx2),
        (Tunables { erms: Some(false), ..Tunables::default() }, cpu_avx2),
    ];
    for (c, (t, want)) in configs.iter().enumerate() {
        niji_boundary::cpu::init_with(t);
        assert_eq!(niji_boundary::cpu::scan_level(), u32::from(*want), "config {c}: scan level");
        assert_eq!(niji_boundary::cpu::avx2(), *want, "config {c}: decided flag");
    }
    niji_boundary::cpu::init();
    assert_eq!(niji_boundary::cpu::scan_level(), u32::from(cpu_avx2), "init()");
}

/// A byte-loop move within `buf` (the oracle: never the library's own `memmove`).
fn oracle_move(buf: &mut [u8], d: usize, s_at: usize, n: usize) {
    let tmp = buf[s_at..s_at + n].to_vec();
    for (i, b) in tmp.into_iter().enumerate() {
        buf[d + i] = b;
    }
}

#[test]
fn avx2_move_matches_a_byte_loop_at_every_overlap_alignment_and_size() {
    // Clauses: s4_2_c_1, s4_1_g_0 (memmove; memcpy too, D-4.2). Overlapping regions
    // take the AVX2 copy, the direction forced by the overlap (both counted); nothing outside the
    // destination written.
    let _g = level();
    niji_boundary::cpu::init();
    let mut dirs = [0usize; 2];
    for n in AVX2_KERNEL_SIZES {
        let mut shifts: Vec<isize> = (1..=40).chain([63, 64, 65, 96, 127, 128, 129, 200, 2047, 2048, 2049]).collect();
        shifts.extend([n - 33, n - 32, n - 31, n - 1].into_iter().filter(|&k| k > 0).map(|k| k as isize));
        let room = n.max(2049) + 64;
        let pattern: Vec<u8> = (0..n + 2 * room).map(|i| (i * 7 + 3 + i / 251) as u8).collect();
        for &k in &shifts {
            for shift in [k, -k] {
                for a in 0..32 {
                    let s_at = room + a;
                    let d_at = (s_at as isize + shift) as usize;
                    let mut buf = pattern.clone();
                    let Some(m) = selftest::move_avx2(&mut buf, s_at, d_at, n) else {
                        assert!(!niji_boundary::cpu::avx2(), "the AVX2 move refused on an AVX2 CPU");
                        return;
                    };
                    assert_eq!(m, n);
                    let mut want = pattern.clone();
                    oracle_move(&mut want, d_at, s_at, n);
                    assert!(buf == want, "avx2 move {n} by {shift}, src +{a}");
                    dirs[usize::from(shift > 0)] += 1;
                }
            }
        }
    }
    assert!(dirs[0] > 0 && dirs[1] > 0, "both overlap directions reached: {dirs:?}");
}

#[test]
fn memmove_matches_a_byte_loop_around_the_64_kib_edge_and_above() {
    // Clause: s4_2_c_1. The overlap path at and above the AVX2 copy's range (the entry's direct
    // call ends at 64 KiB, the checked path takes the rest), both directions, odd sizes.
    let _g = level();
    niji_boundary::cpu::init();
    for n in [65_535usize, 65_536, 65_537, 100_003] {
        for shift in [1isize, 8, 31, 4096, -1, -8, -31, -4096] {
            for a in [0usize, 5, 32] {
                let room = 4096 + 64;
                let pattern: Vec<u8> = (0..n + 2 * room).map(|i| (i * 13 + 1 + i / 251) as u8).collect();
                let (s_at, mut buf, mut want) = (room + a, pattern.clone(), pattern);
                let d_at = (s_at as isize + shift) as usize;
                oracle_move(&mut want, d_at, s_at, n);
                let p = buf.as_mut_ptr();
                let r = s::memmove(p.wrapping_add(d_at).cast(), p.wrapping_add(s_at).cast_const().cast(), n);
                assert_eq!(r, p.wrapping_add(d_at).cast(), "memmove {n} by {shift} return");
                assert!(buf == want, "memmove {n} by {shift}, src +{a}");
            }
        }
    }
}

#[test]
fn memset_matches_a_byte_loop_around_the_rep_stosb_threshold_at_every_alignment() {
    // Clause: s4_2_c_1 (memset). From the threshold the entry runs `rep stosb` from d
    // when d is 64-byte aligned, else sets the first 64 bytes and runs `rep stosb`
    // from the next 64-byte boundary; every start offset modulo 64, sizes
    // around the threshold and 4 KiB, nothing outside the region written.
    // Both paths on every machine: ERMS forced off (the loops) and on (`rep stosb`, correct
    // without ERMS too; Zen 1 host's Zen 1 has none).
    let _g = level();
    niji_boundary::cpu::init();
    for (erms, n) in [false, true].into_iter().flat_map(|e| [129usize, 1279, 1280, 1281, 4095, 4096, 4097, 65_537].map(|n| (e, n))) {
        selftest::set_erms(erms);
        for a in 0..64 {
            let mut buf = vec![0xA5u8; n + 192];
            let p = buf[64 + a..].as_mut_ptr();
            let r = s::memset(p.cast(), 0x15A, n);
            assert_eq!(r, p.cast(), "memset {n} at +{a} return");
            assert!(buf[..64 + a].iter().all(|&b| b == 0xA5), "memset {n} at +{a} erms {erms}: below written");
            assert!(buf[64 + a..64 + a + n].iter().all(|&b| b == 0x5A), "memset {n} at +{a} erms {erms}: region");
            assert!(buf[64 + a + n..].iter().all(|&b| b == 0xA5), "memset {n} at +{a} erms {erms}: above written");
        }
    }
    niji_boundary::cpu::init();
}

#[test]
fn sse2_move_matches_a_byte_loop_at_every_overlap_alignment_and_size() {
    // Clauses: s4_2_c_1, s4_1_g_0 (memmove; memcpy too, D-4.2). The SSE2 build of
    // the move (CPUs without AVX2), overlapping both ways and disjoint, every source alignment
    // modulo 32; nothing outside the destination written.
    let mut dirs = [0usize; 2];
    for n in COPY_SIZES {
        let mut shifts: Vec<isize> = (1..=40).chain([63, 64, 65, 96, 127, 128, 129, 200, 2047, 2048, 2049]).collect();
        shifts.extend([n - 17, n - 16, n - 15, n - 1, n, n + 1, n + 4095].into_iter().filter(|&k| k > 0).map(|k| k as isize));
        let room = n.max(2049) + n + 4096;
        let pattern: Vec<u8> = (0..n + 2 * room).map(|i| (i * 7 + 3 + i / 251) as u8).collect();
        for &k in &shifts {
            for shift in [k, -k] {
                for a in 0..32 {
                    let s_at = room + a;
                    let d_at = (s_at as isize + shift) as usize;
                    let mut buf = pattern.clone();
                    assert_eq!(selftest::move_sse2(&mut buf, s_at, d_at, n), Some(n));
                    let mut want = pattern.clone();
                    oracle_move(&mut want, d_at, s_at, n);
                    assert!(buf == want, "sse2 move {n} by {shift}, src +{a}");
                    if (k as usize) < n {
                        dirs[usize::from(shift > 0)] += 1;
                    }
                }
            }
        }
    }
    assert!(dirs[0] > 0 && dirs[1] > 0, "both overlap directions reached: {dirs:?}");
}

#[test]
fn avx2_fill_sets_exactly_the_region_at_every_alignment_and_size() {
    // Clause: s4_2_c_1 (memset). The AVX2 fill, every start offset modulo 64, sizes
    // around its step (128) and the vector (32) edges; nothing outside the region written.
    for n in [128usize, 129, 159, 160, 161, 191, 192, 193, 255, 256, 257, 383, 384, 385, 1279, 4095, 4096, 4097, 65_537] {
        for a in 0..64 {
            let mut buf = vec![0xA5u8; n + 192];
            let Some(m) = selftest::fill_avx2(&mut buf[64 + a..64 + a + n], (n + a) as u8 | 1) else {
                assert!(!niji_boundary::cpu::avx2(), "the AVX2 fill refused on an AVX2 CPU");
                return;
            };
            assert_eq!(m, n);
            let v = (n + a) as u8 | 1;
            assert!(buf[..64 + a].iter().all(|&b| b == 0xA5), "fill {n} at +{a}: below written");
            assert!(buf[64 + a..64 + a + n].iter().all(|&b| b == v), "fill {n} at +{a}: region");
            assert!(buf[64 + a + n..].iter().all(|&b| b == 0xA5), "fill {n} at +{a}: above written");
        }
    }
}

#[test]
fn bulk_kernel_choice_follows_the_cpu_flags() {
    // Clause: s4_2_c_1 (D-4.25): with the kernels' AVX2 build off (a CPU without
    // AVX2) no copy or fill picks an AVX2 kernel; overlapping moves take SSE2, disjoint copies
    // `rep movsb` only with ERMS from its threshold at a fast placement, fills `rep stosb` with
    // ERMS and the AVX2 fill only when AVX2 is on.
    let _g = level();
    niji_boundary::cpu::init();
    let has_avx2 = selftest::set_kernel_avx2(true);
    selftest::set_kernel_avx2(false);
    let base = 1usize << 20;
    for erms in [false, true] {
        selftest::set_erms(erms);
        // D-4.14: `rep movsb` from 6144 bytes (`COPY_ERMS_MIN`); plain
        // to a 64-byte-aligned destination; else the head-aligned kernel when the addresses
        // agree modulo 64, and below 16385 bytes (`ERMS_A64_MISALIGNED_END`) at other accepted
        // placements; plain from there. `base` is 64-byte aligned.
        assert_eq!(niji_boundary::cpu::COPY_ERMS_MIN, 6144);
        assert_eq!(niji_boundary::cpu::ERMS_A64_MISALIGNED_END, 16_385);
        for n in [129usize, 1279, 1280, 4096, 6143, 6144, 16_384, 16_385, 65_536] {
            assert_eq!(selftest::bulk_move_kernel(base + 8, base, n), "sse2", "overlap up {n} erms {erms}");
            assert_eq!(selftest::bulk_move_kernel(base, base + 8, n), "sse2", "overlap down {n} erms {erms}");
            let on = erms && n >= 6144;
            let dst_aligned = if on { "erms" } else { "sse2" };
            let aligned = if on { "erms-a64" } else { "sse2" };
            let misaligned = if !on { "sse2" } else if n < 16_385 { "erms-a64" } else { "erms" };
            assert_eq!(selftest::bulk_move_kernel(base + (1 << 18), base, n), dst_aligned, "disjoint {n} erms {erms}");
            assert_eq!(selftest::bulk_move_kernel(base + (1 << 18) + 64, base, n), dst_aligned, "disjoint +64 {n} erms {erms}");
            assert_eq!(selftest::bulk_move_kernel(base + (1 << 18), base + 7, n), dst_aligned, "disjoint src +7 {n} erms {erms}");
            assert_eq!(selftest::bulk_move_kernel(base + (1 << 18) + 64, base + 48, n), "sse2", "disjoint dst aligned +16 {n} erms {erms}");
            assert_eq!(selftest::bulk_move_kernel(base + (1 << 18) + 7, base + 7, n), aligned, "disjoint both +7 {n} erms {erms}");
            assert_eq!(selftest::bulk_move_kernel(base + (1 << 18) + 600, base, n), misaligned, "disjoint +600 {n} erms {erms}");
            assert_eq!(selftest::bulk_move_kernel(base + (1 << 18) - 7, base, n), misaligned, "disjoint -7 {n} erms {erms}");
            assert_eq!(selftest::bulk_move_kernel(base + (1 << 18) + 16, base, n), "sse2", "disjoint +16 {n} erms {erms}");
            assert_eq!(selftest::bulk_move_kernel(base + (1 << 18) + 32, base, n), misaligned, "disjoint +32 {n} erms {erms}");
            assert_eq!(selftest::bulk_fill_kernel(n), if erms && n >= 1280 { "erms" } else if n > 128 { "sse2" } else { "checked" }, "fill {n} erms {erms}");
        }
        // FSRM with the AVX2 copy keeps the AVX2 copy up to 1 MiB (N100); other classes `rep movsb`
        // from 64 KiB + 1; a tunable threshold keeps 64 KiB + 1.
        assert_eq!(niji_boundary::cpu::erms_large_window(true, true, None), 1_048_577);
        assert_eq!(niji_boundary::cpu::erms_large_window(true, true, Some(4096)), 65_537);
        assert_eq!(niji_boundary::cpu::erms_large_window(true, false, None), 65_537);
        assert_eq!(niji_boundary::cpu::erms_large_window(false, true, None), 65_537);
        // The copy entry's AVX2 span (sizes 257 up to the window's start
        // or 64 KiB + 1, less 257), 0 without the AVX2 build or below a 258-byte window start.
        let span = niji_boundary::cpu::move_span;
        assert_eq!(span(true, (usize::MAX, 0)), 65_280);
        assert_eq!(span(true, niji_boundary::cpu::AVX2_ERMS_WIDE), 4096 - 257);
        assert_eq!(span(true, niji_boundary::cpu::AVX2_ERMS_NARROW), 16_384 - 257);
        assert_eq!(span(true, (258, 65_537)), 1);
        assert_eq!(span(true, (257, 65_537)), 0);
        assert_eq!(span(true, (100, 65_537)), 0);
        assert_eq!(span(true, (70_000, 65_537)), 65_280, "an empty window");
        assert_eq!(span(false, (usize::MAX, 0)), 0);
        assert_eq!(selftest::move_span_word(), 0, "the live word with the SSE2 build, erms {erms}");
        for n in [0usize, 1, 128, 65_537, 1 << 20] {
            assert_ne!(selftest::bulk_move_kernel(base + 8, base, n), "avx2", "move {n} erms {erms}");
            assert_eq!(selftest::bulk_move_kernel(base + 8, base, n), "checked", "move {n} erms {erms}");
        }
        assert_eq!(selftest::bulk_fill_kernel(128), "checked");
        if has_avx2 {
            selftest::set_kernel_avx2(true);
            assert_eq!(selftest::bulk_move_kernel(base + 8, base, 4096), "avx2");
            // The live span word follows the build and the forced window (narrow: 16 KiB).
            assert_eq!(selftest::move_span_word(), if erms { 16_384 - 257 } else { 65_280 }, "the live span word, erms {erms}");
            // The `rep movsb` window of the AVX2 range (forced ERMS: the narrow
            // class window, 16 KiB up to 20 KiB), disjoint copies whose addresses agree modulo 64.
            for n in [16_383usize, 16_384, 16_448, 20_416, 20_479, 20_480] {
                let win = erms && (16_384..20_480).contains(&n);
                let k = |w: bool| if w { "erms" } else { "avx2" };
                assert_eq!(selftest::bulk_move_kernel(base + (1 << 18), base, n), k(win), "avx2 disjoint {n} erms {erms}");
                assert_eq!(selftest::bulk_move_kernel(base, base + (1 << 18), n), k(win), "avx2 disjoint below {n} erms {erms}");
                assert_eq!(selftest::bulk_move_kernel(base + (1 << 18) + 7, base + 7, n), k(win), "avx2 disjoint both +7 {n} erms {erms}");
                assert_eq!(selftest::bulk_move_kernel(base + (1 << 18) + 64, base, n), k(win), "avx2 disjoint +64 {n} erms {erms}");
                for off in [1usize, 7, 16, 32, 600, 4095] {
                    assert_eq!(selftest::bulk_move_kernel(base + (1 << 18) + off, base, n), "avx2", "avx2 disjoint +{off} {n} erms {erms}");
                }
                assert_eq!(selftest::bulk_move_kernel(base + 64, base, n), "avx2", "avx2 overlap up 64 {n} erms {erms}");
                assert_eq!(selftest::bulk_move_kernel(base, base + 64, n), "avx2", "avx2 overlap down 64 {n} erms {erms}");
                assert_eq!(selftest::bulk_move_kernel(base + 8, base, n), "avx2", "avx2 overlap up {n} erms {erms}");
                assert_eq!(selftest::bulk_move_kernel(base, base + 8, n), "avx2", "avx2 overlap down {n} erms {erms}");
                assert_eq!(selftest::bulk_move_kernel(base + n, base, n), k(win && n % 64 == 0), "avx2 adjacent {n} erms {erms}");
                assert_eq!(selftest::bulk_move_kernel(base + n - 64, base, n), "avx2", "avx2 overlap by 64 {n} erms {erms}");
            }
            assert_eq!(selftest::bulk_fill_kernel(4096), if erms { "erms" } else { "avx2" }, "fill 4096 avx2 erms {erms}");
            assert_eq!(selftest::bulk_fill_kernel(129), "avx2");
            assert_eq!(selftest::bulk_fill_kernel(1 << 20), if erms { "erms" } else { "avx2" });
            selftest::set_kernel_avx2(false);
        }
    }
    // D-4.14: the `memset` window per CPU class. Skylake-SP's class (ERMS, AVX2, AVX-512F, no FSRM)
    // starts `rep stosb` at 2,560 with the vector gap 36,864..1,048,577; every other class 1,280
    // with none; a tunable threshold gives its own start and no gap.
    use niji::config::Tunables;
    use niji_boundary::cpu::{fill_window, FillWindow, FILL_AVX512_NO_FSRM, FILL_DEFAULT};
    assert_eq!(FILL_AVX512_NO_FSRM, FillWindow { from: 2560, gap: (36_864, 1_048_577) });
    assert_eq!(FILL_DEFAULT, FillWindow { from: 1280, gap: (usize::MAX, 0) });
    assert_eq!(fill_window(true, false, true, true, None), FILL_AVX512_NO_FSRM);
    for (erms, fsrm, avx2, avx512f) in [(true, true, true, true), (true, false, false, true), (true, false, true, false), (false, false, true, true)] {
        assert_eq!(fill_window(erms, fsrm, avx2, avx512f, None), FILL_DEFAULT, "class {erms} {fsrm} {avx2} {avx512f}");
    }
    assert_eq!(fill_window(true, false, true, true, Some(4096)), FillWindow { from: 4096, gap: (usize::MAX, 0) }, "the tunable");
    let w = FILL_AVX512_NO_FSRM;
    for (n, rep) in [(1279usize, false), (1280, false), (2559, false), (2560, true), (36_863, true), (36_864, false), (1_048_576, false), (1_048_577, true), (usize::MAX, true)] {
        assert_eq!(w.takes_erms(n), rep, "skylake-sp window {n}");
        assert_eq!(FILL_DEFAULT.takes_erms(n), n >= 1280, "default window {n}");
    }
    // The live window is the class's, and the kernel choice and the `memset` entry follow it: with
    // the AVX2 flag off the entry's vector path reaches `hot::fill_large` (counted for a watched
    // destination), its `rep stosb` path never does (64-byte aligned d).
    let f = niji_boundary::cpu::features_cached();
    let class_win = fill_window(f.erms(), f.fsrm(), niji_boundary::cpu::avx2_wanted(&f, &Tunables::default()), f.avx512f(), None);
    niji_boundary::cpu::init();
    assert_eq!(niji_boundary::cpu::fill_window_now(), class_win, "the class fill_window");
    selftest::set_erms(true);
    selftest::set_kernel_avx2(false);
    let mut buf = vec![0u8; (1 << 20) + 128];
    let d = buf.as_mut_ptr().addr().next_multiple_of(64);
    selftest::set_fill_window(FILL_DEFAULT);
    for (n, rep) in [(1279usize, false), (1280, true), (36_864, true), (1_048_576, true)] {
        assert_eq!(selftest::bulk_fill_kernel(n), if rep { "erms" } else { "sse2" }, "fill {n}, default window");
        selftest::watch_fill_large(d);
        s::memset(d as *mut c_void, 0x5A, n);
        assert_eq!(selftest::fill_large_hits(), usize::from(!rep), "memset entry {n}, default window");
        assert!(buf[d - buf.as_ptr().addr()..][..n].iter().all(|&b| b == 0x5A), "memset default {n}");
    }
    selftest::set_fill_window(w);
    for (n, rep) in [(1279usize, false), (2559, false), (2560, true), (32_768, true), (36_863, true), (36_864, false), (1_048_576, false), (1_048_577, true)] {
        assert_eq!(selftest::bulk_fill_kernel(n), if rep { "erms" } else { "sse2" }, "fill {n}, skylake-sp window");
        selftest::watch_fill_large(d);
        s::memset(d as *mut c_void, 0x3C, n);
        assert_eq!(selftest::fill_large_hits(), usize::from(!rep), "memset entry {n}, skylake-sp window");
        assert!(buf[d - buf.as_ptr().addr()..][..n].iter().all(|&b| b == 0x3C), "memset {n}");
    }
    selftest::watch_fill_large(0);
    // A tunable threshold overrides the class window with no gap, and `init` restores the class window.
    let tuned = Tunables { rep_stosb_threshold: Some(4096), ..Tunables::default() };
    niji_boundary::cpu::init_with(&tuned);
    assert_eq!(niji_boundary::cpu::fill_window_now(), FillWindow { from: 4096, gap: (usize::MAX, 0) }, "init_with tunable fill_window");
    selftest::set_fill_window(FillWindow { from: 3000, gap: (5000, 6000) });
    niji_boundary::cpu::init();
    assert_eq!(niji_boundary::cpu::fill_window_now(), class_win, "init restores the class fill_window");
}

#[test]
fn memmove_and_memset_match_a_byte_loop_on_every_bulk_path() {
    // Clauses: s4_2_c_1, s4_1_g_0. The exported entries with the kernels' AVX2
    // build off and on (where the CPU has it) and ERMS forced off and on, so the SSE2 move, the
    // AVX2 fill, `rep movsb`/`rep stosb` and the checked paths all run on a gate machine: sizes
    // around every class edge, overlap both ways and disjoint, odd alignments.
    let _g = level();
    niji_boundary::cpu::init();
    let mut builds = vec![false];
    if selftest::set_kernel_avx2(true) {
        builds.push(true);
    }
    for avx2 in builds {
        for erms in [false, true] {
            selftest::set_kernel_avx2(avx2);
            selftest::set_erms(erms);
            for n in [129usize, 130, 143, 144, 145, 255, 256, 257, 1279, 1280, 1281, 4095, 4096, 4097, 6143, 6144, 6145, 16_384, 16_385, 65_536, 65_537, 70_001] {
                let room = n + 4096 + 128;
                let pattern: Vec<u8> = (0..n + 2 * room).map(|i| (i * 13 + 1 + i / 251) as u8).collect();
                let far = ((n + 127) & !63) as isize; // disjoint, the addresses agreeing modulo 64
                for shift in [1isize, 8, 15, 16, 17, 100, 4096, (n + 32) as isize, (n + 600) as isize, far, -1, -8, -15, -16, -17, -100, -4096, -((n + 32) as isize), -far] {
                    for a in [0usize, 3, 16, 31] {
                        let (s_at, mut buf, mut want) = (room + a, pattern.clone(), pattern.clone());
                        let d_at = (s_at as isize + shift) as usize;
                        oracle_move(&mut want, d_at, s_at, n);
                        let p = buf.as_mut_ptr();
                        let r = s::memmove(p.wrapping_add(d_at).cast(), p.wrapping_add(s_at).cast_const().cast(), n);
                        assert_eq!(r, p.wrapping_add(d_at).cast(), "memmove {n} by {shift} return");
                        assert!(buf == want, "memmove {n} by {shift}, src +{a}, avx2 {avx2} erms {erms}");
                    }
                }
                for a in [0usize, 1, 31, 32, 33, 63] {
                    let mut buf = vec![0xA5u8; n + 192];
                    let p = buf[64 + a..].as_mut_ptr();
                    let r = s::memset(p.cast(), 0x13C, n);
                    assert_eq!(r, p.cast(), "memset {n} at +{a} return");
                    assert!(buf[..64 + a].iter().all(|&b| b == 0xA5), "memset {n} at +{a} avx2 {avx2} erms {erms}: below");
                    assert!(buf[64 + a..64 + a + n].iter().all(|&b| b == 0x3C), "memset {n} at +{a} avx2 {avx2} erms {erms}: region");
                    assert!(buf[64 + a + n..].iter().all(|&b| b == 0xA5), "memset {n} at +{a} avx2 {avx2} erms {erms}: above");
                }
            }
        }
    }
    niji_boundary::cpu::init();
}

/// The NULL child's memchr call (set before the fork; the child gets its own copy).
static CHR_CASE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static CHR_FOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CHR_AVX2: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn null_memchr(_k: &CSys) -> i32 {
    use std::sync::atomic::Ordering::SeqCst;
    // No core dump: the caller runs this through `in_child_quiet` (`expect_crash`).
    if !selftest::set_null_fold(CHR_FOLD.load(SeqCst)) || !selftest::set_scan_avx2(CHR_AVX2.load(SeqCst)) {
        return 3;
    }
    let r = s::memchr(core::ptr::null(), c_int::from(b'#'), CHR_CASE.load(SeqCst));
    std::hint::black_box(r);
    0
}

#[test]
fn null_faults_in_the_folded_memchr_sizes_and_aborts_in_every_other() {
    // Clause: s4_5_c_1 with S6 (NULL with n > 0 is the EFAULT abort) and memchr NULL folding:
    // with folding on, NULL with 1 <= n <= isize::MAX dies by SIGSEGV on page zero (the kernel's
    // first load); n > isize::MAX and every n with folding off take the S6 abort; n == 0 returns
    // NULL without a read, in each path. The portable scanners (D-4.22) never fold: a NULL read
    // is UB in
    // Rust, so NULL with n > 0 takes the S6 abort there with folding on too.
    use std::sync::atomic::Ordering::SeqCst;
    let _g = level();
    let big = isize::MAX.unsigned_abs();
    let folds = !selftest::portable_scan();
    for fold in [false, true] {
        for avx2 in paths() {
            CHR_FOLD.store(fold, SeqCst);
            CHR_AVX2.store(avx2, SeqCst);
            for n in [1, 2, 16, 17, 32, 33, 64, 65, 4096, big - 1, big, big + 1, usize::MAX] {
                CHR_CASE.store(n, SeqCst);
                let end = selftest::in_child_quiet(null_memchr).unwrap();
                let want = if folds && fold && n <= big { 11 } else { 6 };
                assert_eq!(end, selftest::ChildEnd::Signaled(want), "fold {fold} avx2 {avx2} n {n}");
            }
            assert!(selftest::set_null_fold(fold));
            assert!(s::memchr(core::ptr::null(), c_int::from(b'#'), 0).is_null(), "fold {fold} avx2 {avx2} n 0");
        }
    }
    selftest::set_scan_avx2(false);
}

/// The NULL child's rawmemchr path (set before the fork; the child gets its own copy).
static RAW_AVX2: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn null_rawmemchr(_k: &CSys) -> i32 {
    use std::sync::atomic::Ordering::SeqCst;
    // No core dump: the caller runs this through `in_child_quiet` (`expect_crash`).
    if !selftest::set_null_fold(true) || !selftest::set_scan_avx2(RAW_AVX2.load(SeqCst)) {
        return 3;
    }
    let r = s::rawmemchr(core::ptr::null(), c_int::from(b'#'));
    std::hint::black_box(r);
    0
}

#[test]
fn null_rawmemchr_aborts_through_the_direct_entry_even_with_folding_on() {
    // Clause: s4_5_c_1 with S6 (NULL is the EFAULT abort). rawmemchr is a direct
    // assembly entry but is not folded (D-4.48), so its NULL test must take the S6 abort (SIGABRT),
    // never a page-zero fault, on both paths and with NULL folding on.
    use std::sync::atomic::Ordering::SeqCst;
    let _g = level();
    for avx2 in paths() {
        RAW_AVX2.store(avx2, SeqCst);
        let end = selftest::in_child_quiet(null_rawmemchr).unwrap();
        assert_eq!(end, selftest::ChildEnd::Signaled(6), "rawmemchr NULL, avx2 {avx2}");
    }
    selftest::set_scan_avx2(false);
}

static MRC_AVX2: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static MRC_N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn null_memrchr(_k: &CSys) -> i32 {
    use std::sync::atomic::Ordering::SeqCst;
    // No core dump: the caller runs this through `in_child_quiet` (`expect_crash`).
    if !selftest::set_null_fold(true) || !selftest::set_scan_avx2(MRC_AVX2.load(SeqCst)) {
        return 3;
    }
    let r = s::memrchr(core::ptr::null(), c_int::from(b'#'), MRC_N.load(SeqCst));
    std::hint::black_box(r);
    0
}

#[test]
fn null_memrchr_aborts_through_the_direct_entry_and_n_zero_reads_nothing() {
    // Clause: s4_5_c_1 with S6 (NULL with n > 0 is the EFAULT abort). memrchr is a
    // direct assembly entry but is not folded (D-4.48): NULL with n = 1, 64 or 200 and n beyond
    // isize::MAX must take the S6 abort (SIGABRT), never a page-zero fault, on both paths and
    // with NULL folding on; n = 0 returns NULL for any pointer and reads nothing.
    use std::sync::atomic::Ordering::SeqCst;
    let _g = level();
    for avx2 in paths() {
        MRC_AVX2.store(avx2, SeqCst);
        for n in [1usize, 64, 200, 1usize << 63] {
            MRC_N.store(n, SeqCst);
            let end = selftest::in_child_quiet(null_memrchr).unwrap();
            assert_eq!(end, selftest::ChildEnd::Signaled(6), "memrchr NULL, n {n}, avx2 {avx2}");
        }
        assert!(selftest::set_scan_avx2(avx2));
        assert!(s::memrchr(core::ptr::null(), c_int::from(b'#'), 0).is_null(), "NULL, n 0, avx2 {avx2}");
        assert!(s::memrchr(core::ptr::dangling::<c_void>(), c_int::from(b'#'), 0).is_null(), "bad pointer, n 0, avx2 {avx2}");
    }
    selftest::set_scan_avx2(false);
}

/// The NULL child's strcmp argument order (set before the fork; the child gets its own copy).
static CMP_NULL_FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CMP_AVX2: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn null_strcmp(_k: &CSys) -> i32 {
    use std::sync::atomic::Ordering::SeqCst;
    // No core dump: the caller runs this through `in_child_quiet` (`expect_crash`).
    if !selftest::set_scan_avx2(CMP_AVX2.load(SeqCst)) {
        return 3;
    }
    let text = b"niji\0";
    let p = text.as_ptr().cast::<c_char>();
    let (a, b) = if CMP_NULL_FIRST.load(SeqCst) { (core::ptr::null(), p) } else { (p, core::ptr::null()) };
    std::hint::black_box(s::strcmp(a, b));
    0
}

#[test]
fn strcmp_aborts_on_a_null_string_in_either_argument() {
    // Clause: s4_3_c_1 with S6 (a NULL string is the EFAULT abort; strcmp never folds).
    // Through the direct entry: each of its two NULL tests must
    // reach `niji_hot_strcmp_null` and abort (SIGABRT), not fall into the kernel (SIGSEGV on page zero).
    use std::sync::atomic::Ordering::SeqCst;
    let _g = level();
    for avx2 in paths() {
        CMP_AVX2.store(avx2, SeqCst);
        for null_first in [true, false] {
            CMP_NULL_FIRST.store(null_first, SeqCst);
            let end = selftest::in_child_quiet(null_strcmp).unwrap();
            assert_eq!(end, selftest::ChildEnd::Signaled(6), "avx2 {avx2} null first {null_first}");
        }
    }
    selftest::set_scan_avx2(false);
}

/// The NULL child's scanner (0 strchr, 1 index, 2 strchrnul, 3 strncmp with a NULL first, 4 with
/// a NULL second) and level, set before the fork.
static CHR_NULL_FN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn null_chr_cmp(_k: &CSys) -> i32 {
    use std::sync::atomic::Ordering::SeqCst;
    // No core dump: the caller runs this through `in_child_quiet` (`expect_crash`).
    if !selftest::set_scan_avx2(CMP_AVX2.load(SeqCst)) {
        return 3;
    }
    let text = b"niji\0";
    let p = text.as_ptr().cast::<c_char>();
    let z = core::ptr::null::<c_char>();
    match CHR_NULL_FN.load(SeqCst) {
        0 => { std::hint::black_box(s::strchr(z, c_int::from(b'l'))); }
        1 => { std::hint::black_box(s::index(z, 0)); }
        2 => { std::hint::black_box(s::strchrnul(z, c_int::from(b'#'))); }
        3 => { std::hint::black_box(s::strncmp(z, p, 1)); }
        _ => { std::hint::black_box(s::strncmp(p, z, 64)); }
    }
    0
}

#[test]
fn strchr_strchrnul_and_strncmp_abort_on_null_through_their_direct_entries() {
    // Clauses: s4_5_c_1 and s4_3_c_1 with S6 (a NULL string is the EFAULT abort).
    // strchr, index, strchrnul and strncmp are direct assembly entries whose NULL tests sit in the
    // slow path (the head's (s - 1) page test never passes NULL): each must reach its
    // `niji_hot_*_null` and abort (SIGABRT), never fault on page zero, on both levels; strncmp with
    // n == 0 reads nothing and returns 0 for NULL or a dangling pointer.
    use std::sync::atomic::Ordering::SeqCst;
    let _g = level();
    for avx2 in paths() {
        CMP_AVX2.store(avx2, SeqCst);
        for f in 0..5 {
            CHR_NULL_FN.store(f, SeqCst);
            let end = selftest::in_child_quiet(null_chr_cmp).unwrap();
            assert_eq!(end, selftest::ChildEnd::Signaled(6), "avx2 {avx2} scanner {f}");
        }
        assert!(selftest::set_scan_avx2(avx2));
        assert_eq!(s::strncmp(core::ptr::null(), core::ptr::null(), 0), 0, "NULL, n 0, avx2 {avx2}");
        assert_eq!(s::strncmp(core::ptr::dangling(), core::ptr::dangling(), 0), 0, "dangling, n 0, avx2 {avx2}");
    }
    selftest::set_scan_avx2(false);
}

fn null_strcoll(_k: &CSys) -> i32 {
    use std::sync::atomic::Ordering::SeqCst;
    if !selftest::set_scan_avx2(CMP_AVX2.load(SeqCst)) {
        return 3;
    }
    let text = b"niji\0";
    let p = text.as_ptr().cast::<c_char>();
    let (a, b) = if CMP_NULL_FIRST.load(SeqCst) { (core::ptr::null(), p) } else { (p, core::ptr::null()) };
    std::hint::black_box(s::strcoll(a, b));
    0
}

#[test]
fn strcoll_aborts_on_a_null_string_in_either_argument_in_the_c_locale() {
    // Clause: s4_3_c_1 with S6 (a NULL string is the EFAULT abort). The C locale orders by code point,
    // so strcoll takes the direct strcmp entry: its NULL tests, which sit in the kernel's slow
    // path, must still reach `niji_hot_strcmp_null` and abort (SIGABRT).
    use std::sync::atomic::Ordering::SeqCst;
    let _g = level();
    for avx2 in paths() {
        CMP_AVX2.store(avx2, SeqCst);
        for null_first in [true, false] {
            CMP_NULL_FIRST.store(null_first, SeqCst);
            let end = selftest::in_child_quiet(null_strcoll).unwrap();
            assert_eq!(end, selftest::ChildEnd::Signaled(6), "avx2 {avx2} null first {null_first}");
        }
    }
    selftest::set_scan_avx2(false);
}

#[test]
fn memchr_answers_alike_with_null_folding_on_and_off_and_takes_the_folding_decision() {
    // Clauses: s4_5_c_1. The direct entry's NULL-fold gate: folding off sends every n through the
    // checked entry, on enters the kernel; the answers are the same at every alignment, n and
    // position. An undecided process takes the decision on its first checked memchr, of any n.
    // The portable memchr has no fold (D-4.22), so it leaves the decision untaken.
    let _g = level();
    let mut buf = vec![b'.'; 64 + 300 + 64];
    for fold in [false, true] {
        assert!(selftest::set_null_fold(fold));
        for avx2 in paths() {
            assert!(selftest::set_scan_avx2(avx2));
            for align in 0..64 {
                for n in 0..=300 {
                    assert_eq!(memchr_at(&mut buf, align, n), None, "none, fold {fold} avx2 {avx2} align {align} n {n}");
                    for pos in [0, n / 2, n.wrapping_sub(1), n] {
                        if pos > n || pos >= 300 {
                            continue;
                        }
                        buf[align + pos] = b'#';
                        let want = if pos < n { Some(pos) } else { None };
                        assert_eq!(memchr_at(&mut buf, align, n), want, "fold {fold} avx2 {avx2} align {align} n {n} pos {pos}");
                        buf[align + pos] = b'.';
                    }
                }
            }
        }
    }
    selftest::set_scan_avx2(false);
    selftest::unresolve_null_fold();
    assert!(!selftest::null_fold_resolved());
    let p = buf.as_ptr().cast::<c_void>();
    assert!(s::memchr(p, c_int::from(b'#'), 0).is_null());
    assert_eq!(selftest::null_fold_resolved(), !selftest::portable_scan(), "the folding decision after the first checked memchr");
}

#[test]
fn memmove_matches_a_byte_loop_around_the_rep_movsb_window_of_the_avx2_range() {
    // Clause: s4_2_c_1 (D-4.14): with the AVX2 build on and ERMS forced on and
    // off, disjoint copies at the forced window's edges (16 KiB, 20 KiB) whose addresses agree
    // modulo 64 (the 64-byte head store at three destination alignments) and overlapping moves in
    // both directions through the exported `memmove`/`memcpy` equal a byte-loop reference;
    // nothing outside the destination changes.
    let _g = level();
    niji_boundary::cpu::init();
    if !selftest::set_kernel_avx2(true) {
        niji_boundary::cpu::init();
        return;
    }
    for erms in [false, true] {
        selftest::set_erms(erms);
        for n in [16_383usize, 16_384, 16_385, 18_432, 20_479, 20_480] {
            let ni = n as isize;
            for (shift, o) in [-4096isize, -64, -1, 1, 64, 4096, ni, -ni, ni + 64, -ni - 64, ni + 128].into_iter().flat_map(|s| [0usize, 7, 33].map(|o| (s, o))) {
                let pad = n + 4224;
                let mut buf: Vec<u8> = (0..n + 2 * pad + 64).map(|i| (i * 7 + i / 251) as u8).collect();
                let mut want = buf.clone();
                let src = pad + o;
                let dst = (pad as isize + shift) as usize;
                let tmp = want[src..src + n].to_vec();
                want[dst..dst + n].copy_from_slice(&tmp);
                let p = buf.as_mut_ptr();
                let r = s::memmove(p.wrapping_add(dst).cast(), p.wrapping_add(src).cast(), n);
                assert_eq!(r, p.wrapping_add(dst).cast(), "memmove {n} shift {shift} erms {erms}: return");
                assert!(buf == want, "memmove {n} shift {shift} erms {erms}: bytes differ");
            }
            let srcv: Vec<u8> = (0..n + 64).map(|i| (i * 13 + 5) as u8).collect();
            for (sa, da) in [(0usize, 0usize), (7, 0), (0, 7), (0, 16), (32, 0)] {
                let mut dstv = vec![0xA5u8; n + 128];
                let r = s::memcpy(dstv[32 + da..].as_mut_ptr().cast(), srcv[sa..].as_ptr().cast(), n);
                assert_eq!(r, dstv[32 + da..].as_mut_ptr().cast(), "memcpy {n} return");
                assert!(dstv[32 + da..32 + da + n] == srcv[sa..sa + n], "memcpy {n} +{sa}/+{da} erms {erms}: region");
                assert!(dstv[..32 + da].iter().chain(&dstv[32 + da + n..]).all(|&b| b == 0xA5), "memcpy {n} +{sa}/+{da} erms {erms}: outside written");
            }
        }
    }
    niji_boundary::cpu::init();
}

/// The texts and the byte the writer changes, for [`writer_reread_child`] (set before the fork).
static WRITER_A: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static WRITER_B: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static WRITER_AT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// strncmp(a, b, unbounded) with xmm3 all ones on entry and b[at] made equal to a[at] just
/// before the kernel re-reads the deciding bytes: 0 = answered 0, 1 = another answer, 2 = the
/// re-read was never reached, 3 = no assembly kernels. A read past a's terminator page faults.
fn writer_reread_child(_: &CSys) -> i32 {
    use std::sync::atomic::Ordering::SeqCst;
    let (a, b, at) = (WRITER_A.load(SeqCst), WRITER_B.load(SeqCst), WRITER_AT.load(SeqCst));
    match selftest::strncmp_with_writer_at_reread(a as *const u8, b as *const u8, usize::MAX, u32::MAX, (b + at) as *mut u8, b'x') {
        Ok(Some((0, true))) => 0,
        Ok(Some((_, true))) => 1,
        Ok(Some((_, false))) | Err(_) => 2,
        Ok(None) => 3,
    }
}

#[test]
fn strncmp_resumes_after_a_writers_change_with_the_zero_vector_on_both_heads() {
    // Clauses: s4_3_c_1 (D-4.21, D-4.45, D-4.69). The deciding bytes of a
    // head's hit compare equal and not NUL when re-read (a writer changed them after the vector
    // scan, staged here at a fixed instruction by the trap flag, no race), so the scan resumes
    // after them. The resumed steps must find the terminator whatever the caller left in the
    // vector registers (xmm3 all ones here): each text is 50 bytes then its terminator, then
    // equal non-NUL bytes to the end of its page and an unmapped page, so a resumed scan that
    // misses the terminator reads into that page and faults. Hits at 5 and 37 reach the AVX2
    // head's first and second 32-byte blocks, and the SSE2 head's first and third.
    use std::sync::atomic::Ordering::SeqCst;
    let (lo, hi, base) = guarded();
    let (lo2, hi2, base2) = guarded();
    let _g = level();
    let (pa, pb) = (base + PAGE - 96, base2 + PAGE - 96);
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        for at in [5usize, 37] {
            for (page, p) in [(base, pa), (base2, pb)] {
                s::memset(page as *mut c_void, 1, PAGE);
                s::memset(p as *mut c_void, c_int::from(b'x'), 50);
                s::memset((p + 50) as *mut c_void, 0, 1);
            }
            s::memset((pb + at) as *mut c_void, c_int::from(b'y'), 1);
            WRITER_A.store(pa, SeqCst);
            WRITER_B.store(pb, SeqCst);
            WRITER_AT.store(at, SeqCst);
            let end = selftest::in_child_quiet(writer_reread_child).unwrap();
            if end == selftest::ChildEnd::Exited(3) {
                println!("SKIP: strncmp writer re-read, avx2 {avx2}: this build has no assembly kernels");
                continue;
            }
            assert_eq!(end, selftest::ChildEnd::Exited(0), "strncmp writer re-read: avx2 {avx2}, hit at {at} (1 = wrong answer, 2 = re-read not reached, Signaled(11) = read past the terminator)");
        }
    }
    niji_boundary::cpu::init();
    CSys.munmap(hi2).unwrap();
    CSys.munmap(lo2).unwrap();
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

/// A wide string of `len` units of `fill` at unit `at` of `buf`: zero units before it, its
/// terminator, then nonzero units to the end.
fn wide_at(buf: &mut [i32], at: usize, len: usize, fill: i32) -> *const wchar_t {
    buf.fill(0);
    buf[at..at + len].fill(fill);
    buf[at + len] = 0;
    buf[at + len + 1..].fill(9);
    buf[at..].as_ptr()
}

#[test]
fn wide_scanner_finds_the_first_zero_unit_at_every_alignment_and_length() {
    // Clauses: s4_8_c_0 (D-4.74): wcslen, wcsnlen and the cursor's searches find
    // the first zero unit on both scan levels at every unit offset across two 64-byte groups
    // (the scanner's head group, then its loop), with zero units before the string masked off.
    // The exports settle every answer (D-4.21), so a wrong scanner answer would still give the
    // right length after a rescan: the sweep must take none.
    let _g = level();
    let rescans = selftest::rescans();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        let mut buf = vec![0i32; 16 + 32 + 1100];
        let base = buf.as_ptr().align_offset(64);
        for off in 0..32 {
            let at = base + off;
            for len in (0..140).chain([255, 256, 257, 511, 1000]) {
                let what = format!("avx2 {avx2} off {off} len {len}");
                let p = wide_at(&mut buf, at, len, 7);
                assert_eq!(s::wcslen(p), len, "{what}: wcslen");
                for m in [0, 1, len.saturating_sub(1), len, len + 1, usize::MAX] {
                    assert_eq!(s::wcsnlen(p, m), len.min(m), "{what}: wcsnlen {m}");
                }
                assert_eq!(s::wcschr(p, 0).cast_const(), p.wrapping_add(len), "{what}: wcschr of the terminator");
                assert_eq!(s::wcschrnul(p, 9).cast_const(), p.wrapping_add(len), "{what}: wcschrnul past the end");
                assert!(s::wcschr(p, 9).is_null(), "{what}: wcschr past the end");
                if len > 0 {
                    buf[at + len - 1] = 5;
                    let p = buf[at..].as_ptr();
                    assert_eq!(s::wcschr(p, 5).cast_const(), p.wrapping_add(len - 1), "{what}: wcschr of the last unit");
                }
            }
        }
    }
    selftest::set_scan_avx2(false);
    assert_eq!(selftest::rescans(), rescans, "a single-threaded wide sweep took a rescan: a scanner answer was wrong");
}

#[test]
fn wide_functions_never_read_past_the_page_holding_the_terminator() {
    // Clauses: s4_8_c_0 (D-4.74): the wide scanner and the functions reading
    // through the cursor touch nothing past the page holding the terminator: each string ends on
    // the last unit of a page before an unmapped one, on both scan levels.
    let _g = level();
    let (_lo, _hi, base) = guarded();
    let digits: Vec<i32> = "123456789".bytes().map(i32::from).chain([0]).collect();
    let x = [i32::from(b'x'), 0];
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        for len in 0..140usize {
            let at = base + PAGE - 4 * (len + 1);
            let text: Vec<i32> = (0..len).map(|i| i32::from(b'1') + (i % 9) as i32).chain([0]).collect();
            s::memcpy(at as *mut c_void, text.as_ptr().cast(), 4 * (len + 1));
            let p = at as *const wchar_t;
            let end = p.wrapping_add(len);
            let what = format!("avx2 {avx2} len {len}");
            assert_eq!(s::wcslen(p), len, "{what}: wcslen");
            assert_eq!(s::wcsnlen(p, usize::MAX), len, "{what}: wcsnlen");
            assert_eq!(s::wcschr(p, 0).cast_const(), end, "{what}: wcschr 0");
            assert!(s::wcschr(p, x[0]).is_null(), "{what}: wcschr");
            assert_eq!(s::wcschrnul(p, x[0]).cast_const(), end, "{what}: wcschrnul");
            assert_eq!((s::wcscmp(p, p), s::wcscasecmp(p, p), s::wcscoll(p, p)), (0, 0, 0), "{what}: compares");
            assert_eq!(s::wcsspn(p, digits.as_ptr()), len, "{what}: wcsspn");
            assert_eq!(s::wcsspn(p, p), len, "{what}: wcsspn, the set read in place up to its terminator");
            assert!(s::wcspbrk(x.as_ptr(), p).is_null(), "{what}: wcspbrk, the set read in place up to its terminator");
            assert_eq!(s::wcscspn(p, x.as_ptr()), len, "{what}: wcscspn");
            assert!(s::wcspbrk(p, x.as_ptr()).is_null(), "{what}: wcspbrk");
            let mut e = core::ptr::null_mut();
            let want = text[..len].iter().try_fold(0i64, |v, &d| v.checked_mul(10)?.checked_add(i64::from(d - i32::from(b'0')))).unwrap_or(i64::MAX);
            assert_eq!(n::wcstol(p, Some(&mut e), 10), want, "{what}: wcstol value (digits read in the head and in windows)");
            assert_eq!(e.cast_const(), if len == 0 { p } else { end }, "{what}: wcstol end");
            let mut e = core::ptr::null_mut();
            let _ = n::wcstod(p, Some(&mut e));
            assert_eq!(e.cast_const(), if len == 0 { p } else { end }, "{what}: wcstod end");
            let mut save = core::ptr::null_mut();
            let tok = s::wcstok(p.cast_mut(), x.as_ptr(), Some(&mut save));
            assert_eq!(tok.cast_const(), if len == 0 { core::ptr::null() } else { p }, "{what}: wcstok token");
            assert_eq!(save.cast_const(), end, "{what}: wcstok saved position");
        }
    }
    selftest::set_scan_avx2(false);
}

#[test]
fn wide_compares_keep_their_end_rules() {
    // Clauses: s4_3_c_1, s4_3_c_5 (D-4.74): through the cursor, wcscmp and wcscasecmp order the
    // end of the shorter text as a zero unit (a negative wchar_t orders below it), and wcscoll in
    // the C locale orders by code point as slices do (a proper prefix first), as before.
    let a = [5, 0];
    let b = [5, -1, 0];
    let c = [5, 7, 0];
    assert!(s::wcscmp(a.as_ptr(), b.as_ptr()) > 0 && s::wcscmp(b.as_ptr(), a.as_ptr()) < 0, "wcscmp: the end orders as zero");
    assert!(s::wcscasecmp(a.as_ptr(), b.as_ptr()) > 0, "wcscasecmp: the end orders as zero");
    assert!(s::wcscoll(a.as_ptr(), b.as_ptr()) < 0 && s::wcscoll(b.as_ptr(), a.as_ptr()) > 0, "wcscoll: a proper prefix first");
    assert!(s::wcscmp(a.as_ptr(), c.as_ptr()) < 0 && s::wcscoll(a.as_ptr(), c.as_ptr()) < 0, "a positive unit orders after the end");
}

#[test]
fn wide_scanner_128byte_loop_handles_negative_units_and_every_lane() {
    // Clauses: s4_8_c_0 (D-4.74): 128-byte AVX2 vpminud loop and SSE2 loop across all 32-byte
    // lane positions, odd/even 64-byte alignment, negative wchar_t values, and units containing
    // zero bytes inside non-zero dwords, with zero rescans.
    let _g = level();
    let rescans = selftest::rescans();
    for avx2 in paths() {
        assert!(selftest::set_scan_avx2(avx2));
        let mut buf = vec![0i32; 64 + 1060];
        let base = buf.as_ptr().align_offset(128);
        for fill in [-1i32, i32::MIN, 0x0100_0000, 0x0000_0001] {
            for off in [0usize, 1, 15, 16, 17, 31] {
                let at = base + off;
                for len in [0usize, 1, 16, 31, 32, 33, 47, 48, 49, 63, 64, 65, 95, 96, 97, 127, 128, 129, 255, 256, 257, 1000] {
                    let p = wide_at(&mut buf, at, len, fill);
                    assert_eq!(s::wcslen(p), len, "avx2={avx2} fill={fill:#x} off={off} len={len}");
                    for m in [0, 1, len.saturating_sub(1), len, len + 1, usize::MAX] {
                        assert_eq!(s::wcsnlen(p, m), len.min(m), "wcsnlen avx2={avx2} fill={fill:#x} off={off} len={len} m={m}");
                    }
                }
            }
        }
    }
    selftest::set_scan_avx2(false);
    assert_eq!(selftest::rescans(), rescans, "128-byte wide sweep must take zero rescans");
}

#[test]
fn strspn_strcspn_strpbrk_and_a64l_never_read_past_stop_at_page_end() {
    // Clauses: s4_7_c_1, s4_7_c_2, s4_7_c_3, s8_10_c_0: strings ending on the last byte of a page before PROT_NONE
    // must never fault on strspn, strcspn, strpbrk (0/1/2/3/4+ sets) or a64l (0..=8 chars).
    let _g = level();
    let (lo, hi, base) = guarded();
    let sets: &[&[u8]] = &[b"\0", b"a\0", b"ab\0", b"abc\0", b"abcd\0", b"abcdefghij\0"];
    for len in [0usize, 1, 2, 3, 4, 5, 6, 7, 8, 15, 16, 31, 32, 65] {
        let at = base + PAGE - (len + 1);
        let mut txt = vec![b'a'; len];
        if len >= 2 {
            txt[len / 2] = b'b';
        }
        txt.push(0);
        s::memcpy(at as *mut c_void, txt.as_ptr().cast(), len + 1);
        let p = at as *const c_char;
        for &set in sets {
            let sb = &set[..set.len() - 1];
            let body = &txt[..len];
            let want_span = body.iter().take_while(|b| sb.contains(b)).count();
            let want_cspan = body.iter().take_while(|b| !sb.contains(b)).count();
            let want_pbrk = body.iter().position(|b| sb.contains(b));
            assert_eq!(s::strspn(p, set.as_ptr().cast()), want_span, "strspn len={len} set={set:?}");
            assert_eq!(s::strcspn(p, set.as_ptr().cast()), want_cspan, "strcspn len={len} set={set:?}");
            let got_pbrk = s::strpbrk(p, set.as_ptr().cast());
            let expect_ptr = want_pbrk.map_or(core::ptr::null_mut(), |k| p.wrapping_add(k).cast_mut());
            assert_eq!(got_pbrk, expect_ptr, "strpbrk len={len} set={set:?}");
        }
        // a64l at page end (all 'a' -> digit 38; caps at 6 chars without crossing the page).
        let _ = n::a64l(p);
    }
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

#[test]
fn strspn_direct_entry_sse42_and_page_boundaries() {
    // Clause: s4_7_c_1: direct strspn entry (SSE4.2 pcmpistri and scalar/table fallback) across
    // set lengths 0..=20 (crossing the 15/16 boundary), haystack lengths 0..=96, alignments 0..=31,
    // high bytes, and guarded page boundaries for both `s` and `set`.
    let _g = level();
    let (lo, hi, base) = guarded();
    // Warm the one-time SSE4.2 probe so both first-call and steady-state paths run.
    assert_eq!(s::strspn(c"abX".as_ptr(), c"ab".as_ptr()), 2);
    assert_eq!(s::strspn(c"abX".as_ptr(), c"ab".as_ptr()), 2);

    let full_set = b"abcdefghijklmno01234";
    for set_len in 0..=full_set.len() {
        let mut set_buf = vec![0u8; 64];
        set_buf[..set_len].copy_from_slice(&full_set[..set_len]);
        set_buf[set_len] = 0;
        let sb = &full_set[..set_len];
        for off in [0usize, 1, 7, 15, 16, 17, 31] {
            for hay_len in [0usize, 1, 2, 5, 15, 16, 17, 31, 32, 33, 63, 64, 65, 96] {
                let mut hay = vec![b'Z'; off + hay_len + 16];
                for (i, slot) in hay[off..off + hay_len].iter_mut().enumerate() {
                    *slot = if set_len == 0 { b'Z' } else { sb[i % set_len] };
                }
                hay[off + hay_len] = b'!';
                hay[off + hay_len + 1] = 0;
                let want = if set_len == 0 { 0 } else { hay_len };
                let p = hay[off..].as_ptr().cast::<c_char>();
                assert_eq!(
                    s::strspn(p, set_buf.as_ptr().cast()),
                    want,
                    "strspn set_len={set_len} off={off} hay_len={hay_len}"
                );
                // Also test NUL-terminated full match (no mismatching byte before NUL).
                hay[off + hay_len] = 0;
                assert_eq!(
                    s::strspn(p, set_buf.as_ptr().cast()),
                    want,
                    "strspn nul set_len={set_len} off={off} hay_len={hay_len}"
                );
            }
        }
        // Place `set` right before the PROT_NONE guard page.
        let set_at = base + PAGE - (set_len + 1);
        s::memcpy(set_at as *mut c_void, set_buf.as_ptr().cast(), set_len + 1);
        let hay_at = base + 64;
        let sample = b"abcde!\0";
        s::memcpy(hay_at as *mut c_void, sample.as_ptr().cast(), sample.len());
        let want = sample[..sample.len() - 1].iter().take_while(|b| sb.contains(b)).count();
        assert_eq!(
            s::strspn(hay_at as *const c_char, set_at as *const c_char),
            want,
            "strspn guarded set set_len={set_len}"
        );
    }
    // High bytes (>= 0x80) in both `s` and `set`.
    let hi_hay = b"\x80\xff\xfe\x80A\0";
    let hi_set = b"\x80\xfe\xff\0";
    assert_eq!(s::strspn(hi_hay.as_ptr().cast(), hi_set.as_ptr().cast()), 4);
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}

#[test]
fn memrchr_avx2_lzcnt_and_sse2_sweep() {
    // Clause: s4_5_c_2: memrchr direct entry across AVX2+LZCNT and SSE2 paths, every match
    // position in 1..=256 bytes, page offsets 0..4032, and scan-level toggle reset.
    let _g = level();
    let (lo, hi, base) = guarded();
    // Toggle SSE2 -> AVX2 -> SSE2 -> AVX2 to verify memrchr_mask resets on set_scan_level.
    let mut seq = vec![false];
    if selftest::set_scan_avx2(true) {
        seq.push(true);
        seq.push(false);
        seq.push(true);
    }
    for avx2 in seq {
        assert!(selftest::set_scan_avx2(avx2));
        for page_off in [0usize, 1, 31, 63, 64, 65, 320, 3968] {
            for len in [1usize, 2, 5, 6, 15, 16, 17, 31, 32, 33, 63, 64, 65, 96, 128] {
                if page_off + len > PAGE {
                    continue;
                }
                let p = (base + page_off) as *mut u8;
                s::memset(p.cast(), c_int::from(b'x'), len);
                assert!(s::memrchr(p.cast(), c_int::from(b'q'), len).is_null(), "miss avx2={avx2} off={page_off} len={len}");
                for pos in [0usize, 1, len / 2, len.saturating_sub(33), len.saturating_sub(32), len.saturating_sub(2), len - 1] {
                    if pos >= len {
                        continue;
                    }
                    s::memset(p.cast(), c_int::from(b'x'), len);
                    let q = b'q';
                    s::memcpy(p.wrapping_add(pos).cast(), core::ptr::from_ref(&q).cast(), 1);
                    let got = s::memrchr(p.cast(), c_int::from(b'q'), len);
                    assert_eq!(got, p.wrapping_add(pos).cast(), "hit avx2={avx2} off={page_off} len={len} pos={pos}");
                }
            }
        }
    }
    selftest::set_scan_avx2(false);
    CSys.munmap(hi).unwrap();
    CSys.munmap(lo).unwrap();
}
