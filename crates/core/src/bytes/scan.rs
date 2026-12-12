//! The byte search and the unit comparisons behind `memchr`-style searches and `wmemcmp`:
//! loops LLVM never rewrites into a call to a mem* export, so they need no `no_builtins` guard
//! (D-4.11) and are compiled with the rest of the library (inlined across crates under LTO).

use core::cmp::Ordering;

/// Bytes examined per step of the search and compare loops (32 measured best).
const SCAN: usize = 32;

/// Words per scan block.
const WORDS: usize = SCAN / 8;

/// The little-endian words of one block.
fn words(b: &[u8]) -> [u64; WORDS] {
    core::array::from_fn(|i| b.get(i.saturating_mul(8)..i.saturating_mul(8).saturating_add(8)).and_then(|s| <[u8; 8]>::try_from(s).ok()).map_or(0, u64::from_le_bytes))
}

const LO: u64 = 0x0101_0101_0101_0101;
const HI: u64 = 0x8080_8080_8080_8080;

/// Nonzero where a byte of `v` is zero (the classic bit trick; exact for the lowest one).
fn zero_bytes(v: u64) -> u64 {
    v.wrapping_sub(LO) & !v & HI
}

/// `memchr` over bytes: the index of the first `x`, 32 bytes per step as four words read from
/// the slice (never beyond it).
pub fn find_u8(s: &[u8], x: u8) -> Option<usize> {
    let pat = LO.wrapping_mul(u64::from(x));
    let mut base = 0usize;
    let (blocks, rest) = s.as_chunks::<SCAN>();
    for b in blocks {
        if words(b).iter().fold(0, |acc, &w| acc | zero_bytes(w ^ pat)) != 0 {
            return b.iter().position(|&v| v == x).map(|i| base.wrapping_add(i));
        }
        base = base.wrapping_add(SCAN);
    }
    rest.iter().position(|&v| v == x).map(|i| base.wrapping_add(i))
}

/// Lexicographic order of bytes: equal blocks are skipped a word at a time.
pub fn compare_u8(a: &[u8], b: &[u8]) -> Ordering {
    let n = a.len().min(b.len());
    let mut skip = 0usize;
    for (x, y) in a.as_chunks::<SCAN>().0.iter().zip(b.as_chunks::<SCAN>().0.iter()) {
        let (p, q) = (words(x), words(y));
        if p.iter().zip(&q).fold(0, |acc, (a, b)| acc | (a ^ b)) != 0 {
            break;
        }
        skip = skip.wrapping_add(SCAN);
    }
    let (a, b) = (a.get(skip.min(n)..).unwrap_or(&[]), b.get(skip.min(n)..).unwrap_or(&[]));
    for (x, y) in a.iter().zip(b) {
        if x != y {
            return if x < y { Ordering::Less } else { Ordering::Greater };
        }
    }
    a.len().cmp(&b.len())
}

/// Lexicographic order of `wchar_t` units (a proper prefix is smaller).
pub fn compare_i32(a: &[i32], b: &[i32]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        if x != y {
            return if x < y { Ordering::Less } else { Ordering::Greater };
        }
    }
    a.len().cmp(&b.len())
}
