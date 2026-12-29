//! Text/number conversion, exact float formatting and parsing, integer and bit utilities
//! (spec §8; decisions D-8.1–D-8.9).

pub mod bigint;
pub mod float;
pub mod format;
pub mod parse;

#[cfg(test)]
mod glibc_diff;

pub use float::{Float, Format, Rounding, Value};

use crate::bytes::Unit as _;
use crate::text::Source;

/// C23 `<stdbit.h>` over one unsigned width (D-8.7: one generic implementation, five widths).
pub trait StdBit: Copy + Eq {
    /// Width in bits.
    const WIDTH: u32;
    /// `stdc_leading_zeros`.
    fn leading_zeros_(self) -> u32;
    /// `stdc_leading_ones`.
    fn leading_ones_(self) -> u32;
    /// `stdc_trailing_zeros`.
    fn trailing_zeros_(self) -> u32;
    /// `stdc_trailing_ones`.
    fn trailing_ones_(self) -> u32;
    /// `stdc_count_ones`.
    fn count_ones_(self) -> u32;
    /// True if zero.
    fn is_zero_(self) -> bool;
    /// True if all ones.
    fn is_max_(self) -> bool;
    /// `stdc_bit_floor`.
    fn bit_floor_(self) -> Self;
    /// `stdc_bit_ceil` (0 if not representable, ⚑ ARB per C23).
    fn bit_ceil_(self) -> Self;
}

macro_rules! stdbit {
    ($($t:ty),*) => {$(
        impl StdBit for $t {
            const WIDTH: u32 = <$t>::BITS;
            fn leading_zeros_(self) -> u32 { self.leading_zeros() }
            fn leading_ones_(self) -> u32 { self.leading_ones() }
            fn trailing_zeros_(self) -> u32 { self.trailing_zeros() }
            fn trailing_ones_(self) -> u32 { self.trailing_ones() }
            fn count_ones_(self) -> u32 { self.count_ones() }
            fn is_zero_(self) -> bool { self == 0 }
            fn is_max_(self) -> bool { self == <$t>::MAX }
            fn bit_floor_(self) -> $t { if self == 0 { 0 } else { <$t>::MAX.checked_shr(self.leading_zeros()).unwrap_or(0) ^ <$t>::MAX.checked_shr(self.leading_zeros().saturating_add(1)).unwrap_or(0) } }
            fn bit_ceil_(self) -> $t { if self <= 1 { 1 } else { self.checked_next_power_of_two().unwrap_or(0) } }
        }
    )*};
}
stdbit!(u8, u16, u32, u64);

/// `stdc_first_leading_one`: 1-based index from the most significant end, 0 if none.
pub fn first_leading_one<T: StdBit>(x: T) -> u32 {
    if x.is_zero_() { 0 } else { x.leading_zeros_().saturating_add(1) }
}

/// Return 1-based MSB index of the highest clear bit, or 0 if all set.
pub fn first_leading_zero<T: StdBit>(x: T) -> u32 {
    if x.is_max_() { 0 } else { x.leading_ones_().saturating_add(1) }
}

/// `stdc_first_trailing_one` (also `ffs` on the unsigned reinterpretation, D-8.7).
pub fn first_trailing_one<T: StdBit>(x: T) -> u32 {
    if x.is_zero_() { 0 } else { x.trailing_zeros_().saturating_add(1) }
}

/// Return 1-based LSB index of the lowest clear bit, or 0 if all set.
pub fn first_trailing_zero<T: StdBit>(x: T) -> u32 {
    if x.is_max_() { 0 } else { x.trailing_ones_().saturating_add(1) }
}

/// Return the population count of clear bits in an unsigned C23 integer.
pub fn count_zeros<T: StdBit>(x: T) -> u32 {
    T::WIDTH.saturating_sub(x.count_ones_())
}

/// Report whether an unsigned C23 integer is an exact power of two.
pub fn has_single_bit<T: StdBit>(x: T) -> bool {
    x.count_ones_() == 1
}

/// `stdc_bit_width`: 1 + floor(log2 x), 0 for 0.
pub fn bit_width<T: StdBit>(x: T) -> u32 {
    T::WIDTH.saturating_sub(x.leading_zeros_())
}

/// Quotient and remainder, truncated toward zero; `None` for division by zero or the one
/// overflowing case (`MIN / -1`), which the boundary turns into a diagnostic (D-8.6).
pub fn div_rem(n: i64, d: i64) -> Option<(i64, i64)> {
    Some((n.checked_div(d)?, n.checked_rem(d)?))
}

/// The radix-64 alphabet of `l64a`/`a64l` (spec §8.10).
const RADIX64: &[u8; 64] = b"./0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// `l64a`: up to six radix-64 digits of the low 32 bits of `n`, least significant first; the
/// empty text for 0. Returns the digit count written into `out`.
pub fn l64a(n: i64, out: &mut [u8; 6]) -> usize {
    let mut v = u64::from_le_bytes(n.to_le_bytes()) & 0xffff_ffff;
    let mut len = 0usize;
    while v != 0 {
        if let (Some(slot), Some(&c)) = (out.get_mut(len), usize::try_from(v & 63).ok().and_then(|d| RADIX64.get(d))) {
            *slot = c;
        }
        v >>= 6;
        len = len.saturating_add(1);
    }
    len
}

/// Byte-to-digit table for [`RADIX64`]: 0..=63 for valid digits, -1 for every other byte
/// (including NUL, so callers stop on `< 0` without a separate terminator test).
#[allow(clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions)]
const A64L_TABLE: [i8; 256] = {
    let mut t = [-1i8; 256];
    let mut i = 0usize;
    while i < RADIX64.len() {
        t[RADIX64[i] as usize] = i as i8;
        i += 1;
    }
    t
};

/// Radix-64 digit value (`0..=63`) of byte `b` in [`RADIX64`], or `-1` when invalid (including 0).
#[inline(always)]
pub fn a64l_digit(b: u8) -> i8 {
    A64L_TABLE.get(usize::from(b)).copied().unwrap_or(-1)
}

/// The value of `u` in [`RADIX64`]: one table lookup for bytes, `None` outside the alphabet.
#[inline(always)]
fn radix64_value(u: u32) -> Option<u32> {
    let b = u8::try_from(u).ok()?;
    u32::try_from(a64l_digit(b)).ok()
}

/// `a64l`: the value of up to six radix-64 digits (least significant first) at the cursor,
/// stopping at the first unit outside the alphabet; the 32-bit result is sign-extended. Only the
/// units the value needs are read.
#[inline(always)]
pub fn a64l<C: Source + ?Sized>(c: &mut C) -> i64 {
    let mut v: u32 = 0;
    for shift in [0u32, 6, 12, 18, 24, 30] {
        let Some(d) = c.step().and_then(|u| radix64_value(u.as_code())) else { break };
        v |= d.wrapping_shl(shift);
    }
    i64::from(i32::from_le_bytes(v.to_le_bytes()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions)]
mod tests {
    use super::*;
    use crate::text::Known;

    #[test]
    fn a64l_table_decodes_full_alphabet_stops_at_invalid_and_caps_at_six() {
        // Clauses: s8_10_c_0 (POSIX a64l/l64a alphabet, 6-char cap, invalid stop, 32-bit sign extension).
        for (i, &ch) in RADIX64.iter().enumerate() {
            assert_eq!(a64l_digit(ch), i as i8, "digit {i} ({ch:#x})");
            assert_eq!(a64l(&mut Known::new(&[ch][..])), i as i64);
        }
        for b in 0u8..=255 {
            if !RADIX64.contains(&b) {
                assert_eq!(a64l_digit(b), -1, "non-alphabet byte {b:#x}");
            }
        }
        assert_eq!(a64l(&mut Known::new(&b""[..])), 0);
        assert_eq!(a64l(&mut Known::new(&b"!zzz"[..])), 0);
        assert_eq!(a64l(&mut Known::new(&b"/!zzz"[..])), 1);
        // 7th character is ignored.
        assert_eq!(a64l(&mut Known::new(&b"zzzzzz1"[..])), a64l(&mut Known::new(&b"zzzzzz"[..])));
        // Bit 31 set sign-extends to negative i64; round-trip with l64a.
        for val in [0i64, 1, 63, 64, 0x1234_5678, i64::from(i32::MAX), i64::from(i32::MIN), -1, -42] {
            let mut buf = [0u8; 6];
            let n = l64a(val, &mut buf);
            assert_eq!(a64l(&mut Known::new(&buf[..n])), val, "round-trip {val}");
        }
        assert_eq!(radix64_value(0x100), None);
    }
}
