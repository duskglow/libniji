//! The one-pass directive interpreter (design A of `docs/plans/STDIO-ENGINE-DESIGN-ANALYSIS.md`,
//! D-12.36): the format is walked once; each directive is decoded into a [`Conv`] held in
//! registers, its arguments are read from the `va_list` in order, and its field is written to the
//! [`Out`] with its padding. There is no whole-format parse, no argument array and no second
//! pass. Integers, `%p`, `%c` and strings, the commonest conversions, are written from a stack
//! scratch without the inline [`Field`](super::Field); every other conversion takes the field
//! path ([`super::conv_piece`]), the code [`super::render_from`] runs.
//!
//! The loop numbers arguments as [`super::parse_from`] does for a format without positional
//! arguments, and writes the same units: a format it does not take ([`skim`]) goes to the
//! whole-format path.

/// The arguments of a call, read in order (a C `va_list`).
pub trait VaArgs {
    /// The next integer or pointer: the register slot's 64 bits.
    fn int(&mut self) -> u64;
    /// The next `double`'s bits.
    fn double(&mut self) -> u64;
    /// The next `long double`'s 80 bits, in the low bits.
    fn long_double(&mut self) -> u128;
}

use super::{builtin_class, conv_piece, int_bits, is_conversion, next_pct, signed, unsigned, Arg, Class, Conv, Count, Env, Field, Flags, Len, Out, Unit};

/// Where [`walk`] takes its arguments: in order from a `va_list` ([`InOrder`]), or by index from
/// the arguments read after a types pre-pass ([`ByIndex`], a format that names them by position).
pub trait Source {
    /// Specifications may name arguments by position (`%n$`, `*m$`).
    const POSITIONAL: bool;
    /// The argument numbered `i` (as [`super::parse_from`] numbers them), of class `class`.
    fn arg(&mut self, i: usize, class: Class) -> Arg;
    /// The integer argument numbered `i` (0 for an argument of another class).
    fn int(&mut self, i: usize) -> u64;
}

/// The arguments in order from a `va_list`: each read when its specification is reached.
pub struct InOrder<'a, V: VaArgs + ?Sized>(pub &'a mut V);

impl<V: VaArgs + ?Sized> Source for InOrder<'_, V> {
    const POSITIONAL: bool = false;

    #[inline(always)]
    fn arg(&mut self, _: usize, class: Class) -> Arg {
        match class {
            Class::Double => Arg::Double(self.0.double()),
            Class::LongDouble => Arg::LongDouble(self.0.long_double()),
            Class::Int | Class::User { .. } => Arg::Int(self.0.int()),
        }
    }

    #[inline(always)]
    fn int(&mut self, _: usize) -> u64 {
        self.0.int()
    }
}

/// Arguments already read, by index (their classes from the format's types pre-pass).
pub struct ByIndex<'a>(pub &'a [Arg]);

impl Source for ByIndex<'_> {
    const POSITIONAL: bool = true;

    #[inline(always)]
    fn arg(&mut self, i: usize, _: Class) -> Arg {
        self.0.get(i).copied().unwrap_or(Arg::Int(0))
    }

    #[inline(always)]
    fn int(&mut self, i: usize) -> u64 {
        self.0.get(i).map_or(0, |&a| int_of(a))
    }
}

/// The integer an argument holds (0 for another class, as the whole-format path reads it).
#[inline(always)]
fn int_of(a: Arg) -> u64 {
    if let Arg::Int(v) = a { v } else { 0 }
}

/// What [`skim`] found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Skim {
    /// [`walk`] takes the format with its arguments in order.
    InOrder,
    /// A specification may name an argument by position, and none may be a floating conversion:
    /// [`walk`] takes the format after a types pre-pass, the arguments by index.
    Positional,
    /// Only the whole-format path decides it.
    Whole,
}
use crate::error::{Errno, Result};
use crate::num::format::{self as nf, Case};

/// `%`.
const PCT: u32 = 0x25;

/// [`skim`]'s classes of ASCII units inside a directive; any other unit is a letter.
const SK_LETTER: u8 = 0;
/// A digit: a run of 10 may be a width or precision past `INT_MAX`.
const SK_DIGIT: u8 = 1;
/// `$`: the directive may name an argument by position.
const SK_DOLLAR: u8 = 2;
/// A flag, `*`, `.` or a length modifier's letter: passed over.
const SK_PASS: u8 = 3;
/// `n`: a letter, which a fortified call's rule needs the whole format for.
const SK_COUNT: u8 = 4;
/// A floating conversion letter.
const SK_FLOATING: u8 = 5;
/// `w`: C23 `wN` / `wfN` length modifier prefix (`f` right after it is part of the modifier).
const SK_W: u8 = 6;
/// `%`: literal `%%` at the start of a directive, or a `%` inside a directive (whole-format path).
const SK_PCT: u8 = 7;

/// The class of an ASCII character in a directive, for [`SKIM_CLASS`].
const fn skim_class(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => SK_DIGIT,
        b'$' => SK_DOLLAR,
        b'-' | b'+' | b' ' | b'#' | b'\'' | b'I' | b'*' | b'.' | b'h' | b'l' | b'L' | b'q' | b'j' | b'z' | b'Z'
        | b't' => SK_PASS,
        b'w' => SK_W,
        b'%' => SK_PCT,
        b'n' => SK_COUNT,
        b'a' | b'A' | b'e' | b'E' | b'f' | b'F' | b'g' | b'G' => SK_FLOATING,
        _ => SK_LETTER,
    }
}

/// [`skim_class`] of each ASCII character: one load per unit (the `match` itself, in the skim's
/// loop, was a chain of compares per unit).
static SKIM_CLASS: [u8; 128] = {
    let mut table = [SK_LETTER; 128];
    let mut c = 0u8;
    let mut rest: &mut [u8] = &mut table;
    while let [slot, tail @ ..] = rest {
        *slot = skim_class(c);
        c = c.wrapping_add(1);
        rest = tail;
    }
    table
};

/// How [`walk`] may take `fmt`, from a skim of each directive's characters: [`Skim::Positional`]
/// when a directive may name an argument by position (a `$`); [`Skim::Whole`] (the whole-format
/// path then decides, exactly) when a directive may give a width or precision past `INT_MAX` (a run of 10 or more digits: that
/// fails the call before any output, owner ruling R3), or, when `count_checked` (a fortified
/// call, whose `%n` rule needs the whole format before output), may be a `%n`. The skim may
/// decline a format the loop could take, never take one it could not: it passes over
/// every character [`super::parse_from`] can read before a conversion letter (flags, digits, `*`,
/// `.`, `$`, length modifiers), so the letter it stops at is at or before the parser's.
#[inline]
pub fn skim<U: Unit>(fmt: &[U], count_checked: bool) -> Skim {
    let class = |c: u32| usize::try_from(c).ok().and_then(|c| SKIM_CLASS.get(c)).copied().unwrap_or(SK_LETTER);
    let mut positional = false;
    let mut floating = false;
    let mut i = 0usize;
    loop {
        i = next_pct(fmt, i);
        let Some(after) = fmt.get(i + 1..) else { break };
        let mut units = after.iter();
        let mut run = 0u32;
        let mut after_w = false;
        let mut first = true;
        // Past the directive's flags, digits, counts and modifiers to its letter (`%` of `%%`
        // included; none at the end of the format).
        for &u in &mut units {
            let c: u32 = u.into();
            match class(c) {
                SK_DIGIT => {
                    run += 1;
                    if run >= 10 {
                        return Skim::Whole;
                    }
                    after_w = false;
                }
                SK_PASS => {
                    run = 0;
                    after_w = false;
                }
                SK_W => {
                    run = 0;
                    after_w = true;
                }
                SK_DOLLAR => {
                    positional = true;
                    run = 0;
                    after_w = false;
                }
                SK_COUNT if count_checked => return Skim::Whole,
                SK_FLOATING if after_w && c == u32::from(b'f') => {
                    run = 0;
                    after_w = false;
                }
                SK_FLOATING => {
                    floating = true;
                    break;
                }
                // `%%` consumes the second `%`; any `%` later in a directive (e.g. `%5%`, `%w%n`)
                // may terminate it or start the next, so fall back to the whole-format parser.
                SK_PCT if !first => return Skim::Whole,
                _ => break,
            }
            first = false;
        }
        i = fmt.len() - units.as_slice().len();
    }
    // A positional format with a floating conversion measured slower through the loop by index
    // (`%1$.2f` 2,030 instructions against 1,912 on the whole-format path; PRINTF-ONE-ENGINE).
    match (positional, floating) {
        (false, _) => Skim::InOrder,
        (true, false) => Skim::Positional,
        (true, true) => Skim::Whole,
    }
}

/// Render `fmt` (one [`skim`] took; [`ByIndex`] for a [`Skim::Positional`] one, whose pre-pass
/// found no error) with its arguments from `src`: the units output.
#[inline]
pub fn walk<U: Unit, O: Out<U>, S: Source>(fmt: &[U], src: &mut S, env: &mut dyn Env, out: &mut O) -> Result<usize> {
    let at = |i: usize| fmt.get(i).map_or(0, |&u| u.into());
    let ch = |i: usize| u8::try_from(at(i)).unwrap_or(0);
    // A decimal number at `j`: its value (saturated) and the index after it.
    let number = |mut j: usize| -> (Option<usize>, usize) {
        let mut v: Option<usize> = None;
        while let d @ b'0'..=b'9' = ch(j) {
            v = Some(v.unwrap_or(0).saturating_mul(10).saturating_add(usize::from(d - b'0')));
            j += 1;
        }
        (v, j)
    };
    let mut total = 0usize;
    let mut i = 0usize;
    // The next argument a specification without a position takes.
    let mut next = 0usize;
    // `*` counts of specifications that were not conversions: the whole-format parse numbers
    // them, so in order they are read (as `int`s) before the next conversion's own arguments.
    let mut skipped = 0usize;
    loop {
        let lit = i;
        i = next_pct(fmt, i);
        if lit < i {
            let s = fmt.get(lit..i).unwrap_or(&[]);
            out.put(s);
            total += s.len();
        }
        if i >= fmt.len() {
            return Ok(total);
        }
        let start = i;
        i += 1;
        if at(i) == PCT {
            out.put(fmt.get(i..i + 1).unwrap_or(&[]));
            total += 1;
            i += 1;
            continue;
        }
        // `n$`: the argument's position.
        let mut pos = None;
        if S::POSITIONAL
            && let (Some(n), j) = number(i)
                && ch(j) == b'$' && n > 0 {
                    pos = Some(n - 1);
                    i = j + 1;
                }
        // A `*` count's argument: `*m$`, or the next one.
        let mut star_at = |i: &mut usize| -> usize {
            if S::POSITIONAL
                && let (Some(m), j) = number(*i)
                    && ch(j) == b'$' && m > 0 {
                        *i = j + 1;
                        return m - 1;
                    }
            next += 1;
            next - 1
        };
        let mut flags = Flags::default();
        loop {
            match ch(i) {
                b'-' => flags.left = true,
                b'+' => flags.plus = true,
                b' ' => flags.space = true,
                b'#' => flags.alt = true,
                b'0' => flags.zero = true,
                b'\'' => flags.group = true,
                b'I' => flags.i18n = true,
                _ => break,
            }
            i += 1;
        }
        let (mut width, mut wstar) = (0usize, None);
        if ch(i) == b'*' {
            i += 1;
            wstar = Some(star_at(&mut i));
        } else if let (Some(w), j) = number(i) {
            width = w;
            i = j;
        }
        let (mut prec, mut pstar) = (None, None);
        if ch(i) == b'.' {
            i += 1;
            if ch(i) == b'*' {
                i += 1;
                pstar = Some(star_at(&mut i));
            } else {
                let (v, j) = number(i);
                prec = Some(v.unwrap_or(0));
                i = j;
            }
        }
        let len = match ch(i) {
            b'h' if ch(i + 1) == b'h' => {
                i += 2;
                Len::Char
            }
            b'h' => {
                i += 1;
                Len::Short
            }
            b'l' if ch(i + 1) == b'l' => {
                i += 2;
                Len::LongLong
            }
            b'l' => {
                i += 1;
                Len::Long
            }
            b'L' | b'q' => {
                i += 1;
                Len::LongDouble
            }
            b'j' => {
                i += 1;
                Len::Max
            }
            b'z' | b'Z' => {
                i += 1;
                Len::Size
            }
            b't' => {
                i += 1;
                Len::Ptrdiff
            }
            b'w' => {
                let fast = ch(i + 1) == b'f';
                match number(if fast { i + 2 } else { i + 1 }) {
                    (Some(n), j) => {
                        i = j;
                        let n = u16::try_from(n).unwrap_or(0);
                        if fast { Len::Fast(n) } else { Len::Bits(n) }
                    }
                    _ => Len::None,
                }
            }
            _ => Len::None,
        };
        if i >= fmt.len() {
            // The format ends inside a specification.
            return Err(Errno::EINVAL);
        }
        let letter = at(i);
        if letter == PCT || !is_conversion(letter) {
            // `%` after flags, width or precision prints `%`; any other letter is not a
            // conversion and the specification is output as it is.
            let from = if letter == PCT { i } else { start };
            i += 1;
            let s = fmt.get(from..i).unwrap_or(&[]);
            out.put(s);
            total += s.len();
            skipped += usize::from(wstar.is_some()) + usize::from(pstar.is_some());
            continue;
        }
        i += 1;
        if !S::POSITIONAL {
            for _ in 0..skipped {
                let _ = src.int(0);
            }
            skipped = 0;
        }
        // A `*` count is an `int`: a negative width left-justifies, a negative precision is
        // taken as none.
        if let Some(k) = wstar {
            let v = star(src.int(k));
            flags.left |= v < 0;
            width = usize::try_from(v.unsigned_abs()).unwrap_or(0);
        }
        if let Some(k) = pstar {
            prec = usize::try_from(star(src.int(k))).ok();
        }
        // The conversion's argument (none for `%m`), read by the conversion.
        let k = pos.unwrap_or(next);
        if pos.is_none() && letter != u32::from(b'm') {
            next += 1;
        }
        let s = Spec { flags, width, prec, len, letter: u8::try_from(letter).unwrap_or(0), span: (start, i) };
        directive(fmt, s, src, k, env, out, &mut total)?;
    }
}

/// A `*` argument's `int`.
#[inline(always)]
fn star(raw: u64) -> i32 {
    i32::from_ne_bytes(u32::try_from(raw & 0xFFFF_FFFF).unwrap_or(0).to_ne_bytes())
}

/// A decoded conversion, its `*` counts resolved: a negative `*` width is in `flags.left`.
#[derive(Clone, Copy)]
struct Spec {
    flags: Flags,
    width: usize,
    prec: Option<usize>,
    len: Len,
    letter: u8,
    span: (usize, usize),
}

/// A field's ASCII prefix: a sign, `0x` (or `0X`, `0b`, `0B`), or both for `%p`.
#[derive(Default)]
struct Prefix {
    b: [u8; 3],
    n: usize,
}

impl Prefix {
    #[inline(always)]
    fn push(&mut self, x: u8) {
        if let Some(slot) = self.b.get_mut(self.n) {
            *slot = x;
            self.n += 1;
        }
    }

    #[inline(always)]
    fn as_slice(&self) -> &[u8] {
        self.b.get(..self.n).unwrap_or(&[])
    }
}

/// Spaces and zeros for padding, written a piece at a time.
const SPACES: &[u8; 32] = b"                                ";
const ZEROS: &[u8; 32] = b"00000000000000000000000000000000";

/// Write `n` copies of `b` (a space or `0`).
#[inline]
fn run<U: Unit, O: Out<U>>(out: &mut O, b: u8, n: usize) {
    let src: &[u8; 32] = if b == b'0' { ZEROS } else { SPACES };
    let mut left = n;
    while left > 0 {
        let k = left.min(src.len());
        U::put_ascii(out, src.get(..k).unwrap_or(&[]));
        left -= k;
    }
}

/// One conversion `s` of [`walk`], its argument numbered `k` in `src`.
#[inline(always)]
fn directive<U: Unit, O: Out<U>, S: Source>(fmt: &[U], s: Spec, src: &mut S, k: usize, env: &mut dyn Env, out: &mut O, total: &mut usize) -> Result<()> {
    let (letter, prec, left, width) = (s.letter, s.prec, s.flags.left, s.width);
    let wide_arg = matches!(letter, b'C' | b'S') || s.len == Len::Long;
    // The field: an ASCII prefix (sign, `0x`), zeros, then the body.
    let mut pre = Prefix::default();
    let mut dbuf = [0u8; 64];
    let mut zeros = 0usize;
    let mut zero_ok = false;
    let body: &[u8] = match letter {
        b'd' | b'i' | b'u' | b'o' | b'x' | b'X' | b'b' | b'B' if !s.flags.group && !s.flags.i18n => {
            let bits = int_bits(s.len);
            let raw = src.int(k);
            let (neg, mag) = if matches!(letter, b'd' | b'i') {
                let v = signed(raw, bits);
                (v < 0, u64::try_from(v.unsigned_abs()).unwrap_or(u64::MAX))
            } else {
                (false, unsigned(raw, bits))
            };
            let radix = match letter {
                b'o' => 8,
                b'x' | b'X' => 16,
                b'b' | b'B' => 2,
                _ => 10,
            };
            let case = if matches!(letter, b'X' | b'B') { Case::Upper } else { Case::Lower };
            let digits: &[u8] = if mag == 0 && prec == Some(0) { &[] } else { nf::u64_digits(&mut dbuf, mag, radix, case) };
            // Precision: the minimum number of digits.
            let mut min = prec.unwrap_or(0);
            if letter == b'o' && s.flags.alt && digits.first() != Some(&b'0') {
                min = min.max(digits.len() + 1);
            }
            if neg {
                pre.push(b'-');
            } else if matches!(letter, b'd' | b'i') && s.flags.plus {
                pre.push(b'+');
            } else if matches!(letter, b'd' | b'i') && s.flags.space {
                pre.push(b' ');
            }
            if s.flags.alt && mag != 0 && matches!(letter, b'x' | b'X' | b'b' | b'B') {
                pre.push(b'0');
                pre.push(letter);
            }
            zeros = min.saturating_sub(digits.len());
            zero_ok = s.flags.zero && !left && prec.is_none();
            digits
        }
        b'p' => {
            let v = src.int(k);
            if v == 0 {
                b"(nil)"
            } else {
                if s.flags.plus {
                    pre.push(b'+');
                } else if s.flags.space {
                    pre.push(b' ');
                }
                pre.push(b'0');
                pre.push(b'x');
                nf::u64_digits(&mut dbuf, v, 16, Case::Lower)
            }
        }
        b'c' if !U::WIDE && !wide_arg => {
            let v = src.int(k);
            if let Some(b) = dbuf.first_mut() {
                *b = u8::try_from(v & 0xFF).unwrap_or(0);
            }
            dbuf.get(..1).unwrap_or(&[])
        }
        b's' if !U::WIDE && !wide_arg => {
            let addr = usize::try_from(src.int(k)).unwrap_or(0);
            if addr == 0 {
                // `(null)` (GNU), unless the precision is too short to hold it.
                if prec.is_none_or(|p| p >= 6) { b"(null)" } else { &[] }
            } else {
                let t = env.text(addr, prec);
                t.get(..prec.unwrap_or(t.len()).min(t.len())).unwrap_or(&[])
            }
        }
        b's' | b'S' if U::WIDE && wide_arg => {
            let addr = usize::try_from(src.int(k)).unwrap_or(0);
            if addr == 0 {
                if prec.is_none_or(|p| p >= 6) { b"(null)" } else { &[] }
            } else {
                let w = env.wide(addr, prec);
                let w = w.get(..prec.unwrap_or(w.len()).min(w.len())).unwrap_or(&[]);
                let pad = width.saturating_sub(w.len());
                if !left {
                    run(out, b' ', pad);
                }
                let mut units = [U::default(); 32];
                for chunk in w.chunks(units.len()) {
                    for (u, &x) in units.iter_mut().zip(chunk) {
                        *u = U::from_raw(u32::from_ne_bytes(x.to_ne_bytes()));
                    }
                    out.put(units.get(..chunk.len()).unwrap_or(&[]));
                }
                if left {
                    run(out, b' ', pad);
                }
                *total = total.saturating_add(w.len()).saturating_add(pad);
                return Ok(());
            }
        }
        b'n' => {
            let addr = usize::try_from(src.int(k)).unwrap_or(0);
            env.store_count(addr, s.len, *total);
            return Ok(());
        }
        _ => {
            // `%m` takes no argument.
            let arg = if letter == b'm' { Arg::Int(0) } else { src.arg(k, builtin_class(u32::from(letter), s.len)) };
            return general(fmt, s, arg, env, out, total);
        }
    };
    let pre = pre.as_slice();
    let len = pre.len().saturating_add(zeros).saturating_add(body.len());
    let pad = width.saturating_sub(len);
    if !left && !zero_ok {
        run(out, b' ', pad);
    }
    if !pre.is_empty() {
        U::put_ascii(out, pre);
    }
    if zero_ok {
        run(out, b'0', pad);
    }
    run(out, b'0', zeros);
    U::put_ascii(out, body);
    if left {
        run(out, b' ', pad);
    }
    *total = total.saturating_add(len).saturating_add(pad);
    Ok(())
}

/// Any other conversion: the field path of [`super::render_from`], out of line so that its
/// inline field is set up only when it runs.
#[inline(never)]
fn general<U: Unit, O: Out<U>>(fmt: &[U], s: Spec, arg: Arg, env: &mut dyn Env, out: &mut O, total: &mut usize) -> Result<()> {
    let letter = u32::from(s.letter);
    let own = s.letter != b'm';
    let prec = s.prec.map_or(Count::None, Count::Fixed);
    let c = Conv { flags: s.flags, width: Count::Fixed(s.width), prec, len: s.len, user: 0, letter, arg: 0, nargs: usize::from(own), custom: false, span: s.span };
    let mut body: Field<U> = Field::new();
    conv_piece(fmt, c, &[arg], env, out, total, &mut body)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::super::{parse_into, render, ErrorText, Parsed, Piece, Plain, Rounding};
    use super::*;

    extern crate std;
    use std::vec::Vec;

    /// Strings at "addresses" 1, 2, 3 (any other non-null address reads the last).
    const TEXTS: [&[u8]; 3] = [b"", b"abc", b"a longer string, past the widths"];
    const WIDES: [&[i32]; 3] = [&[], &[0x61, 0x3b1, 0x63], &[0x41; 45]];

    struct WalkEnv;

    impl Env for WalkEnv {
        fn text(&mut self, addr: usize, max: Option<usize>) -> &'static [u8] {
            let t = TEXTS[(addr - 1).min(2)];
            &t[..max.unwrap_or(t.len()).min(t.len())]
        }
        fn wide(&mut self, addr: usize, max: Option<usize>) -> &'static [i32] {
            let t = WIDES[(addr - 1).min(2)];
            &t[..max.unwrap_or(t.len()).min(t.len())]
        }
        fn store_count(&mut self, _: usize, _: Len, _: usize) {}
        fn error_text(&mut self, out: &mut ErrorText) -> Result<()> {
            out.extend_from_slice(b"Some error")
        }
        fn radix(&self) -> &[u8] {
            b"."
        }
        fn thousands(&self) -> &[u8] {
            b","
        }
        fn grouping(&self) -> &[u8] {
            b"\x03"
        }
        fn digit(&self, _: u8) -> &[u8] {
            b""
        }
        fn encode(&self, wc: u32, out: &mut [u8; 16]) -> Option<usize> {
            out[0] = u8::try_from(wc).ok()?;
            Some(1)
        }
        fn decode(&self, text: &[u8]) -> Option<(u32, usize)> {
            text.first().map(|&b| (u32::from(b), 1))
        }
        fn rounding(&self) -> Rounding {
            Rounding::Nearest
        }
    }

    /// Wide output collected.
    struct Wide(Vec<u32>);

    impl Out<u32> for Wide {
        fn put(&mut self, s: &[u32]) {
            self.0.extend_from_slice(s);
        }
    }

    /// A `va_list` of three register classes, each read in order (as the x86-64 one is).
    struct Seq<'a> {
        ints: &'a [u64],
        dbls: &'a [u64],
        lds: &'a [u128],
        read: [usize; 3],
    }

    impl VaArgs for Seq<'_> {
        fn int(&mut self) -> u64 {
            self.read[0] += 1;
            self.ints[(self.read[0] - 1) % self.ints.len()]
        }
        fn double(&mut self) -> u64 {
            self.read[1] += 1;
            self.dbls[(self.read[1] - 1) % self.dbls.len()]
        }
        fn long_double(&mut self) -> u128 {
            self.read[2] += 1;
            self.lds[(self.read[2] - 1) % self.lds.len()]
        }
    }

    /// The whole-format path: parse, read every argument by its class, render.
    fn whole<U: Unit, O: Out<U>>(fmt: &[U], va: &mut Seq<'_>, out: &mut O) -> Result<usize> {
        let mut parsed: Parsed = Parsed::new();
        parse_into(fmt, &mut Plain, &mut parsed)?;
        let args: Vec<Arg> = parsed
            .classes
            .iter()
            .map(|c| match c {
                Class::Double => Arg::Double(va.double()),
                Class::LongDouble => Arg::LongDouble(va.long_double()),
                _ => Arg::Int(va.int()),
            })
            .collect();
        render(fmt, &parsed, &args, &mut WalkEnv, out)
    }

    /// What the boundary does with `fmt`: the loop in order, or by index after the types pre-pass
    /// (the whole-format parse; its errors are the call's), or the whole-format path.
    fn routed<U: Unit, O: Out<U>>(fmt: &[U], va: &mut Seq<'_>, out: &mut O) -> Result<usize> {
        match skim(fmt, false) {
            Skim::InOrder => walk(fmt, &mut InOrder(va), &mut WalkEnv, out),
            Skim::Positional => {
                let mut parsed: Parsed = Parsed::new();
                parse_into(fmt, &mut Plain, &mut parsed)?;
                if parsed.overflow {
                    return Err(Errno::EOVERFLOW);
                }
                let args: Vec<Arg> = parsed
                    .classes
                    .iter()
                    .map(|c| match c {
                        Class::Double => Arg::Double(va.double()),
                        Class::LongDouble => Arg::LongDouble(va.long_double()),
                        _ => Arg::Int(va.int()),
                    })
                    .collect();
                walk(fmt, &mut ByIndex(&args), &mut WalkEnv, out)
            }
            Skim::Whole => whole(fmt, va, out),
        }
    }

    const INTS: [&[u64]; 4] = [
        &[0, 1, 2],
        &[u64::MAX, 0xFFFF_FFFF_FFFF_FFF9, 3, 0x8000_0000_0000_0009],
        &[0x7F, 0x1_0000_0003, 0xFFFF_FFFF_0000_0000, 0x1234_5678_0000_0012],
        &[65, 5, 0xFFFF_FFFF_FFFF_FF80, 0x7FFF_FFFF_FFFF_FFFF],
    ];
    const DBLS: &[u64] = &[0, 0xC004_0000_0000_0000, 0x7E37_E43C_8800_759C, 0x7FF8_0000_0000_0000, 0x4009_21F9_F01B_866E];
    const LDS: &[u128] = &[0x3FFF_C000_0000_0000_0000, 0, 0xC000_8000_0000_0000_0000];

    /// Every narrow and wide output of `fmt`, its count and its error, and how many arguments of
    /// each class were read: the same through [`walk`] as through the whole-format path.
    fn check(fmt: &[u8]) -> usize {
        let wfmt: Vec<u32> = fmt.iter().map(|&b| u32::from(b)).collect();
        for ints in INTS {
            let mut a = Seq { ints, dbls: DBLS, lds: LDS, read: [0; 3] };
            let mut b = Seq { ints, dbls: DBLS, lds: LDS, read: [0; 3] };
            let (mut wo, mut ro) = (Vec::new(), Vec::new());
            let w = routed(fmt, &mut a, &mut wo);
            let r = whole(fmt, &mut b, &mut ro);
            let name = std::string::String::from_utf8_lossy(fmt);
            assert_eq!((w, &wo), (r, &ro), "{name} with {ints:x?}");
            // A failed call stops reading where it fails (the `va_list` is indeterminate
            // afterwards, C17 7.16p3), the whole-format path reads every argument first.
            if r.is_ok() {
                assert_eq!(a.read, b.read, "arguments read for {name}");
            }
            let (mut wo, mut ro) = (Wide(Vec::new()), Wide(Vec::new()));
            let w = routed(&wfmt[..], &mut Seq { ints, dbls: DBLS, lds: LDS, read: [0; 3] }, &mut wo);
            let r = whole(&wfmt[..], &mut Seq { ints, dbls: DBLS, lds: LDS, read: [0; 3] }, &mut ro);
            assert_eq!((w, &wo.0), (r, &ro.0), "wide {name} with {ints:x?}");
        }
        INTS.len()
    }

    /// s12_6_c_2, s12_6_c_3, s12_6_c_4, s12_6_c_5: the one-pass loop writes the units, returns
    /// the count or error, and reads the arguments that the whole-format path does, for every
    /// conversion letter (and letters that are not conversions), length modifier, flag, literal
    /// and `*` width and precision, alone and after other directives, byte and wide output.
    #[test]
    fn the_walk_writes_what_the_whole_format_path_writes() {
        let flags = ["", "-", "0", "+", " ", "#", "-0", "+ #", "'", "I"];
        let widths = ["", "7", "*", "40"];
        let precs = ["", ".", ".0", ".3", ".*", ".30"];
        let lens = ["", "hh", "h", "l", "ll", "L", "z", "j", "t", "w8", "w16", "wf8", "w"];
        let letters = "diouxXbBpcsSCmnfFeEgGaA%y";
        let mut checked = 0usize;
        for f in flags {
            for w in widths {
                for p in precs {
                    for l in lens {
                        for c in letters.chars() {
                            let d = std::format!("%{f}{w}{p}{l}{c}");
                            checked += check(d.as_bytes());
                        }
                    }
                }
            }
        }
        // Sequences: specifications that are not conversions (their `*` counts numbered),
        // literal text, `%%`, a format ending inside a specification.
        for fmt in [
            &b"x%*yz%d|%s"[..],
            b"%.*%%d%c",
            b"a%*.*yb%d%*.*d",
            b"%%%d%%",
            b"text only",
            b"",
            b"%5%%d",
            b"%5%%1$d",
            b"%5%%n",
            b"%5%%1$n",
            b"%5%%10000000000d",
            b"%wf32%%n",
            b"%-%%1$d",
            b"%d%",
            b"ab%-*.*s",
            b"%*.*hhn%d",
            b"%s%ls%c%lc%p%m%f%Lf%a",
            b"%'d %'10.3d %I5d",
            b"%2$s %1$d",
            b"%1$*2$d|%1$-*2$x",
            b"%1$.*2$f|%3$c",
            b"%3$d%1$d",
            b"%1$d %d %d",
            b"%*d %1$d",
            b"%2$ld %1$Lf",
            b"%1$m%2$s",
            b"%1$s%1$d%1$f",
            b"%4097$d",
            b"%0$d %1$d",
            b"%1$2147483648d",
            b"%2$*1$y%1$d",
        ] {
            checked += check(fmt);
        }
        // Positional specifications of every letter, with literal and `*m$` counts.
        for f in ["", "-", "0", "#", "+"] {
            for w in ["", "5", "*3$", "*"] {
                for p in ["", ".2", ".*3$"] {
                    for c in letters.chars() {
                        let d = std::format!("%2${f}{w}{p}{c}|%1$d|%3$c");
                        checked += check(d.as_bytes());
                    }
                }
            }
        }
        assert!(checked > 100_000, "{checked}");
    }

    /// no spec clause: the skim sends to the whole-format path every format whose positional
    /// arguments, overflowing counts or (fortified) `%n` that path decides before output.
    #[test]
    fn the_skim_declines_what_only_the_whole_format_path_decides() {
        for (fmt, fortified, takes) in [
            (&b"%d %s"[..], true, true),
            (b"%1$d", false, false),
            (b"%*1$d", false, false),
            (b"%.*2$d", false, false),
            (b"%2147483648d", false, false),
            (b"%.2147483648d", false, false),
            (b"%2147483647d", false, false),
            (b"%000000000005d", false, false),
            (b"%n", false, true),
            (b"%n", true, false),
            (b"%5hhn", true, false),
            (b"%hhhn", true, false),
            (b"%dn", true, true),
            (b"$%d$", false, true),
            (b"%1$.2f", false, false),
            (b"%2$s %1$e", false, false),
            (b"%2$d %1$G", false, false),
            (b"%1$*2$A", false, false),
        ] {
            // A positional format with a floating conversion (any of `aAeEfFgG`) stays on the
            // whole-format path (ruling #9594); one without is walked by index.
            if fmt.contains(&b'$') && fmt.iter().any(|b| b"aAeEfFgG".contains(b)) {
                assert_eq!(skim(fmt, fortified), Skim::Whole, "{}", std::string::String::from_utf8_lossy(fmt));
            }
            if fmt.contains(&b'$') && fmt.len() < 8 && !fortified && fmt.last() == Some(&b'd') {
                assert_eq!(skim(fmt, fortified), if fmt.windows(2).any(|w| w == b"1$" || w == b"2$") { Skim::Positional } else { Skim::InOrder });
            }
            assert_eq!(skim(fmt, fortified) == Skim::InOrder, takes, "{}", std::string::String::from_utf8_lossy(fmt));
            let mut p: Parsed = Parsed::new();
            parse_into(fmt, &mut Plain, &mut p).unwrap();
            let counts = p.pieces.iter().any(|x| matches!(x, Piece::Conv(c) if c.letter == u32::from(b'n')));
            // What the skim takes, the parse does not need: no position, no overflow, and no
            // `%n` under the fortified rule.
            if takes {
                assert!(!p.positional && !p.overflow && !(fortified && counts));
            }
        }
    }

    /// s0_6_c0_5_0, s12_6_c_2: fortified `skim` sends C23 `%wf<N>n`, `%w<N>n` and directives with
    /// an internal `%` to the whole-format path so `%n`, positional arguments and overflowing
    /// counts cannot desync from `parse_from`, while keeping unfortified `%wf<N>n`, positional
    /// `%wf<N>d` and literal `%%n` on their direct paths.
    #[test]
    fn skim_fortified_c23_wf_and_invalid_prefix_count() {
        for fmt in [
            &b"%wf8n"[..],
            b"%wf16n",
            b"%wf32n",
            b"%wf64n",
            b"ab%wf32n",
            b"%w8n",
            b"%w16n",
            b"%w32n",
            b"%w64n",
            b"%1$wf32n",
            b"%w%n",
            b"%wf%n",
            b"%5-%n",
            b"%h-%n",
            b"%5%%1$d",
            b"%5%%n",
            b"abc%5%%n",
            b"%5%%1$n",
            b"%5%%10000000000d",
            b"%wf32%%n",
            b"%-%%1$d",
        ] {
            let name = std::string::String::from_utf8_lossy(fmt);
            assert_eq!(skim(fmt, true), Skim::Whole, "fortified {name}");
            let wide: Vec<u32> = fmt.iter().map(|&b| u32::from(b)).collect();
            assert_eq!(skim(&wide, true), Skim::Whole, "wide fortified {name}");
        }
        // Any `%` inside a directive (not leading `%%`) also falls back to `Skim::Whole` when
        // unfortified so a following positional, `%n`, or overflowing directive matches `parse_from`.
        for fmt in [
            &b"%5%%1$d"[..],
            b"%5%%n",
            b"%5%%1$n",
            b"%5%%10000000000d",
            b"%wf32%%n",
            b"%-%%1$d",
        ] {
            let name = std::string::String::from_utf8_lossy(fmt);
            assert_eq!(skim(fmt, false), Skim::Whole, "unfortified {name}");
            let wide: Vec<u32> = fmt.iter().map(|&b| u32::from(b)).collect();
            assert_eq!(skim(&wide, false), Skim::Whole, "wide unfortified {name}");
        }
        let mut out = Vec::new();
        let mut va = Seq { ints: &[42], dbls: DBLS, lds: LDS, read: [0; 3] };
        assert_eq!(routed(b"%5%%1$d", &mut va, &mut out), Ok(3));
        assert_eq!(out, b"%42");
        let mut over = Vec::new();
        assert_eq!(routed(b"%5%%10000000000d", &mut va, &mut over), Err(Errno::EOVERFLOW));
        assert!(over.is_empty());
        assert_eq!(skim(b"%wf32n", false), Skim::InOrder);
        assert_eq!(skim(b"%%n", true), Skim::InOrder);
        assert_eq!(skim(b"%1$wf32d", true), Skim::Positional);
        assert_eq!(skim(b"%1$wf8f", false), Skim::Whole);
        let wide_pct: Vec<u32> = b"%%n".iter().map(|&b| u32::from(b)).collect();
        assert_eq!(skim(&wide_pct, true), Skim::InOrder);
    }
}
