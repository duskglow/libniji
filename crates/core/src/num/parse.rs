//! Text to number (spec §8.1–§8.3; decisions D-8.1–D-8.3). Generic over the code unit, so the
//! wide forms are the same functions.
//!
//! Results are typed outcomes, not sentinels: the boundary turns them into `endptr`, `ERANGE`
//! and the C clamping rules.

#![allow(clippy::as_conversions, clippy::arithmetic_side_effects)] // digit arithmetic on bounded values

use crate::bytes::Unit;
use crate::text::{self, Held, Known, Source};
use crate::num::bigint::Big;
use crate::num::float::{round, Float, Format, Rounded, Rounding, Value};

/// Which revision of the C grammar base 0 follows (D-8.1).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Dialect {
    /// C99–C17: `0x` hexadecimal, leading `0` octal.
    #[default]
    C99,
    /// C23 (`__isoc23_*`): also `0b` binary.
    C23,
}

/// What an integer parse found.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// A value in range.
    Ok,
    /// No digits: nothing consumed.
    NoDigits,
    /// Out of range: the value is clamped.
    Overflow,
    /// The base is not 0 or 2..=36 (`EINVAL`).
    InvalidBase,
}

/// An integer parse result.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ParsedInt<V> {
    /// The value (clamped on overflow, 0 when nothing was parsed).
    pub value: V,
    /// Units consumed (0 when no digits).
    pub used: usize,
    /// Outcome.
    pub status: Status,
}

/// An unsigned parse also reports a leading minus sign, which the C contract applies modulo
/// 2^64 (D-8.2, applied by `niji-legacy`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ParsedUnsigned {
    /// Magnitude and outcome.
    pub parsed: ParsedInt<u64>,
    /// A `-` preceded the digits.
    pub negated: bool,
}

/// `isspace` in the `"C"` locale.
pub fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

fn byte_at<T: Unit>(s: &[T], i: usize) -> u8 {
    s.get(i).and_then(|c| c.as_byte()).unwrap_or(0)
}

fn digit_value(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some(u32::from(b - b'0')),
        b'a'..=b'z' => Some(u32::from(b - b'a') + 10),
        b'A'..=b'Z' => Some(u32::from(b - b'A') + 10),
        _ => None,
    }
}

/// `mag * base + d`, saturating with `over` set.
#[inline(always)]
pub(crate) fn accumulate(mag: &mut u64, over: &mut bool, base: u32, d: u32) {
    match mag.checked_mul(u64::from(base)).and_then(|m| m.checked_add(u64::from(d))) {
        Some(m) => *mag = m,
        None => {
            *over = true;
            *mag = u64::MAX;
        }
    }
}

/// What [`read_integer`] read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct IntText {
    /// A `-` came first.
    pub neg: bool,
    /// The magnitude, saturated at `u64::MAX`.
    pub mag: u64,
    /// The magnitude did not fit in 64 bits.
    pub over: bool,
    /// Digits taken (the `0` of a `0x`/`0b` prefix counts; 0: no number).
    pub digits: usize,
    /// The only digit is a prefix's `0`, and its `x`/`b` was taken too: the number ends one
    /// unit before the units taken (`strtol` reads `0x` with no hexadecimal digit as `0`).
    pub bare_prefix: bool,
}

/// The value of `u` as a digit of `base` (2 to 36).
#[inline(always)]
pub(crate) fn digit_of(u: Option<u32>, base: u32) -> Option<u32> {
    // One load for every unit, digit or not, so the unit that ends a run costs what a digit does.
    let d = u32::from(*DIGIT_VALUE.get(usize::try_from(u?).ok()?)?);
    (d < base).then_some(d)
}

/// A base the digit table reads, 2 to 36: no other value can be built, so a unit that is no
/// digit of any base (the zero unit among them: value 36) is never a digit of a `Radix`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Radix(u32);

impl Radix {
    /// Base 2.
    pub const TWO: Self = Self(2);
    /// Base 8.
    pub const EIGHT: Self = Self(8);
    /// Base 10.
    pub const TEN: Self = Self(10);
    /// Base 16.
    pub const SIXTEEN: Self = Self(16);

    /// `base` as a radix; `None` outside 2 to 36.
    #[inline(always)]
    #[must_use]
    pub const fn new(base: u32) -> Option<Self> {
        if base >= 2 && base <= 36 { Some(Self(base)) } else { None }
    }

    /// The base, 2 to 36.
    #[inline(always)]
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Each byte's value as a digit (`0`-`9`, then `a`-`z` and `A`-`Z` as 10 to 35); 36 for a byte
/// that is no digit of any base.
#[allow(clippy::indexing_slicing)] // evaluated at compile time: an index out of range fails the build
const DIGIT_VALUE: [u8; 256] = {
    let mut t = [36u8; 256];
    let mut i = 0u8;
    while i < 10 {
        t[(b'0' + i) as usize] = i;
        i += 1;
    }
    let mut i = 0u8;
    while i < 26 {
        t[(b'a' + i) as usize] = 10 + i;
        t[(b'A' + i) as usize] = 10 + i;
        i += 1;
    }
    t
};

/// The integer at the cursor, without leading white space: an optional sign, a prefix (`0x`
/// under base 0 or 16; `0b` under base 0 and 2 when `bin`; a leading `0` makes base 0 octal),
/// then the digits of the base (`None`: by prefix). Each unit is taken only once it
/// continues the number, so the cursor stops on the first unit that does not (scanf's one unit
/// of pushback, spec §12.7; `strtol`'s end, spec §8.1, with [`IntText::bare_prefix`]).
/// `group`, when not empty, is a separator accepted after a digit (scanf's `'` flag): `None`
/// when one was begun and the input does not complete it (its units read so far are taken).
/// A field width is the cursor's to apply.
#[inline(always)]
pub(crate) fn read_integer<C: Source + ?Sized>(
    c: &mut C,
    base: Option<Radix>,
    bin: bool,
    group: &[u32],
) -> Option<IntText> {
    let mut u = c.peek();
    let neg = u == Some(u32::from(b'-'));
    if neg || u == Some(u32::from(b'+')) {
        c.bump();
        u = c.peek();
    }
    let b = base.map_or(0, Radix::get);
    let mut radix = base.unwrap_or(Radix::TEN);
    let mut digits = 0usize;
    let mut bare_prefix = false;
    if u == Some(u32::from(b'0')) && matches!(b, 0 | 2 | 16) {
        // The `0` of a prefix is a digit: `0x` alone is 0.
        c.bump();
        digits = 1;
        u = c.peek();
        let l = u.and_then(|x| u8::try_from(x).ok()).map_or(0, |b| b.to_ascii_lowercase());
        let to = match l {
            b'x' if b != 2 => Some(Radix::SIXTEEN),
            b'b' if bin && (b == 2 || b == 0) => Some(Radix::TWO),
            _ => None,
        };
        if let Some(to) = to {
            radix = to;
            bare_prefix = true;
            c.bump();
            u = c.peek();
        } else if b == 0 {
            radix = Radix::EIGHT;
        }
    }
    let base = radix.get();
    let (mut mag, mut over) = (0u64, false);
    let before = digits;
    loop {
        if digit_of(u, base).is_some() {
            let (n, next) = c.digits(radix, &mut mag, &mut over);
            digits += n;
            u = next;
        }
        if digits > 0 && !group.is_empty() && u == group.first().copied() {
            for &s in group {
                if c.peek() != Some(s) {
                    return None;
                }
                c.bump();
            }
            u = c.peek();
            continue;
        }
        break;
    }
    // A prefix is bare when no digit of its base follows it.
    let bare_prefix = bare_prefix && digits == before;
    Some(IntText { neg, mag, over, digits, bare_prefix })
}

/// What [`strto_int`] read: the number, and the units from the start of the text to the end of
/// the number (0 when there is none: `*endptr` is the start).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct StrtoInt {
    /// The number as [`read_integer`] read it.
    pub text: IntText,
    /// Units from the start of the text to the end of the number.
    pub used: usize,
}

/// The `strtol`/`strtoul` grammar (spec §8.1) in one pass over the source: white space, then
/// [`read_integer`] (`0b` under base 0 and 2 in C23). `None`: an invalid base. Only the units
/// that continue the number are taken, so C text is never measured; the end comes from
/// [`Source::taken`].
#[inline(always)]
pub(crate) fn strto_int<C: Source + ?Sized>(c: &mut C, base: u32, dialect: Dialect) -> Option<StrtoInt> {
    let base = if base == 0 { None } else { Some(Radix::new(base)?) };
    let start = c.taken();
    while c.peek().and_then(|u| u8::try_from(u).ok()).is_some_and(is_space) {
        c.bump();
    }
    // With no group separator `read_integer` always answers.
    let text = read_integer(c, base, dialect == Dialect::C23, &[])?;
    let used = if text.digits == 0 { 0 } else { c.taken().saturating_sub(start).saturating_sub(usize::from(text.bare_prefix)) };
    Some(StrtoInt { text, used })
}

/// [`strto_int`]'s answer as `strtol` reports it: the value, clamped on overflow.
#[inline(always)]
pub(crate) fn strto_i64(r: Option<StrtoInt>) -> ParsedInt<i64> {
    let Some(StrtoInt { text: t, used }) = r else {
        return ParsedInt { value: 0, used: 0, status: Status::InvalidBase };
    };
    if t.digits == 0 {
        return ParsedInt { value: 0, used: 0, status: Status::NoDigits };
    }
    let limit = if t.neg { 1u64 << 63 } else { i64::MAX as u64 };
    if t.over || t.mag > limit {
        return ParsedInt { value: if t.neg { i64::MIN } else { i64::MAX }, used, status: Status::Overflow };
    }
    let value = if t.neg { (t.mag as i64).wrapping_neg() } else { t.mag as i64 };
    ParsedInt { value, used, status: Status::Ok }
}

/// [`strto_int`]'s answer as `strtoul` reports it: the magnitude, plus whether a `-` preceded it.
#[inline(always)]
pub(crate) fn strto_u64(r: Option<StrtoInt>) -> ParsedUnsigned {
    let Some(StrtoInt { text: t, used }) = r else {
        return ParsedUnsigned { parsed: ParsedInt { value: 0, used: 0, status: Status::InvalidBase }, negated: false };
    };
    let parsed = if t.digits == 0 {
        ParsedInt { value: 0, used: 0, status: Status::NoDigits }
    } else if t.over {
        ParsedInt { value: u64::MAX, used, status: Status::Overflow }
    } else {
        ParsedInt { value: t.mag, used, status: Status::Ok }
    };
    ParsedUnsigned { parsed, negated: t.neg && t.digits != 0 }
}

/// `strtol`/`strtoll`/`strtoimax` (all 64-bit on x86_64) on the text at the source, read up to
/// the first unit that ends the number (a slice comes in through [`Known`]).
pub fn parse_i64<C: Source + ?Sized>(c: &mut C, base: u32, dialect: Dialect) -> ParsedInt<i64> {
    strto_i64(strto_int(c, base, dialect))
}

/// The common `strtol` shapes in one pass (STRTOIMAX): base 10 or 0, no leading white space, at
/// most 18 decimal digits (no overflow possible), or no digits at all (bash's `legal_number`
/// probes names). `head` is the start of the text, `whole` whether it is all of it. `Some((value,
/// used))` when `head` decides the result exactly as [`parse_i64`] would (`used` 0 = no digits);
/// `None` sends the call to [`parse_i64`] (white space, a `0` under base 0, other bases, long or
/// undecided digit runs).
// TIER(num::parse::parse_i64): head-only base-10/0 integer parse avoiding whole-string scan.
pub fn parse_i64_short(head: &[u8], base: u32, whole: bool) -> Option<(i64, usize)> {
    if base != 10 && base != 0 {
        return None;
    }
    let (neg, start) = match head.first() {
        Some(b'-') => (true, 1),
        Some(b'+') => (false, 1),
        _ => (false, 0),
    };
    let Some(&c) = head.get(start) else {
        // The whole text is empty or a lone sign: no digits.
        return whole.then_some((0, 0));
    };
    if !c.is_ascii_digit() {
        // No digits: after a sign nothing is skipped; before one, white space is.
        if start == 0 && is_space(c) {
            return None;
        }
        return Some((0, 0));
    }
    if base == 0 && c == b'0' {
        return None;
    }
    let mut v: u64 = 0;
    let mut i = start;
    while let Some(&d) = head.get(i) {
        if !d.is_ascii_digit() {
            break;
        }
        if i - start == 18 {
            return None;
        }
        v = v * 10 + u64::from(d - b'0');
        i += 1;
    }
    if i == head.len() && !whole {
        return None;
    }
    let m = v as i64;
    Some((if neg { -m } else { m }, i))
}

/// `strtoul`/`strtoull`/`strtoumax`: the magnitude, plus whether a `-` preceded it (on the text
/// at the source, as [`parse_i64`]).
pub fn parse_u64<C: Source + ?Sized>(c: &mut C, base: u32, dialect: Dialect) -> ParsedUnsigned {
    strto_u64(strto_int(c, base, dialect))
}

/// Range outcome of a floating parse.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FloatRange {
    /// In range (possibly inexact).
    Ok,
    /// Overflow: ±HUGE_VAL or the largest finite value, per the rounding mode (`ERANGE`).
    Overflow,
    /// Underflow: a tiny inexact result, subnormal or zero (`ERANGE`).
    Underflow,
}

/// A floating parse result.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ParsedFloat {
    /// The value (+0 when nothing was parsed).
    pub value: Float,
    /// Units consumed (0 when no conversion).
    pub used: usize,
    /// Range outcome.
    pub range: FloatRange,
    /// The value differs from the exact one (IEEE inexact; with `range`, [`ParsedFloat::signals`]).
    /// The `double` fast path's single IEEE operation (Clinger's, D-8.13) raises its inexact in hardware
    /// and reports `false` here (D-8.12).
    pub inexact: bool,
}

/// The IEEE 754 exceptions a conversion signals (C Annex F.5, D-8.12): inexact when the result
/// is not exact, overflow when it rounds beyond the largest finite value, underflow when it is
/// tiny and inexact. The caller raises them once, after the conversion.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Signals {
    /// IEEE inexact.
    pub inexact: bool,
    /// IEEE overflow.
    pub overflow: bool,
    /// IEEE underflow.
    pub underflow: bool,
}

impl Signals {
    /// Both sets together.
    #[must_use]
    pub fn or(self, o: Signals) -> Signals {
        Signals { inexact: self.inexact | o.inexact, overflow: self.overflow | o.overflow, underflow: self.underflow | o.underflow }
    }
}

impl ParsedFloat {
    /// The exceptions this conversion signals. Overflow and underflow are always inexact.
    pub fn signals(&self) -> Signals {
        Signals { inexact: self.inexact, overflow: self.range == FloatRange::Overflow, underflow: self.range == FloatRange::Underflow }
    }
}

/// A floating parse result as the format's encoding: what the `strtod` family and scanf store
/// (D-8.13). Fields as in [`ParsedFloat`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ParsedBits {
    /// The value's encoding in the low bits (+0 when nothing was parsed).
    pub bits: u128,
    /// Units consumed (0 when no conversion).
    pub used: usize,
    /// Range outcome.
    pub range: FloatRange,
    /// As [`ParsedFloat::inexact`]; the hardware fast path (Clinger's) reports `false` and
    /// raises its inexact itself.
    pub inexact: bool,
}

impl ParsedBits {
    /// The exceptions this conversion signals, as [`ParsedFloat::signals`].
    pub fn signals(&self) -> Signals {
        Signals { inexact: self.inexact, overflow: self.range == FloatRange::Overflow, underflow: self.range == FloatRange::Underflow }
    }
}

/// Significant decimal digits kept exactly; later nonzero digits only set the sticky bit. Large
/// enough that no rounding boundary of `fmt` can fall strictly between the kept prefix and the
/// prefix plus one unit in its last place (the longest exact decimal expansion of a midpoint is
/// about `(prec + 1 - emin + prec) * log10(5)` significant digits).
fn kept_digits(fmt: Format) -> usize {
    match fmt.prec {
        0..=24 => 160,
        25..=53 => 820,
        _ => 12_000,
    }
}

const MAX_KEPT: usize = 12_000;

fn result(r: Rounded, used: usize) -> ParsedFloat {
    let range = if r.overflow {
        FloatRange::Overflow
    } else if r.underflow {
        FloatRange::Underflow
    } else {
        FloatRange::Ok
    };
    ParsedFloat { value: r.value, used, range, inexact: r.inexact }
}

fn eq_ignore_case<T: Unit>(s: &[T], at: usize, word: &[u8]) -> bool {
    word.iter().enumerate().all(|(k, &w)| byte_at(s, at + k).to_ascii_lowercase() == w) && at + word.len() <= s.len()
}

/// Whether the radix `radix` (one or more units) starts at `i`.
#[inline]
fn radix_at<T: Unit>(s: &[T], i: usize, radix: &[T]) -> bool {
    // The first unit inline: most text has no radix at `i`, and most radixes are one unit.
    match (s.get(i), radix.first()) {
        (Some(c), Some(r)) if c == r => radix.len() == 1 || s.get(i..).is_some_and(|rest| rest.starts_with(radix)),
        _ => false,
    }
}

/// `strtod`-family parsing into `fmt`, correctly rounded in `mode` (spec §8.2). `radix` is the
/// locale's radix character (D-8.3), in the string's units: the multibyte decimal point for
/// byte strings (several bytes in some locales), the wide one for wide strings.
pub fn parse_float<T: Unit>(s: &[T], radix: &[T], fmt: Format, mode: Rounding, dialect: Dialect) -> ParsedFloat {
    let p = parse_float_bits(s, radix, fmt, mode, dialect);
    ParsedFloat { value: Float::unpack(p.bits, fmt), used: p.used, range: p.range, inexact: p.inexact }
}

/// [`parse_float`] as the format's encoding: the one float-parse core of strtof, strtod,
/// strtold, their wide forms and scanf (D-8.13). A decimal number is read in one pass into its
/// first 19 significant digits; Clinger's exact fast path or the power-of-five product
/// ([`product`]) settles it, and only inputs neither can settle take the big-number path.
#[inline(always)]
pub fn parse_float_bits<T: Unit>(s: &[T], radix: &[T], fmt: Format, mode: Rounding, dialect: Dialect) -> ParsedBits {
    parse_float_inner(s, true, radix, fmt, mode, dialect)
        .unwrap_or(ParsedBits { bits: 0, used: 0, range: FloatRange::Ok, inexact: false })
}

/// Whether a non-empty parse ending at `used` in `head` is final: `whole` is the full text, or
/// the parse stopped before the lookahead tail (`8 + radix.len()` units) or on a unit that
/// starts no continuation, and not at a NaN's `(`.
#[inline(always)]
fn token_complete<T: Unit>(head: &[T], whole: bool, radix: &[T], used: usize) -> bool {
    if whole {
        return true;
    }
    if byte_at(head, used) == b'(' {
        return false;
    }
    let room = used.saturating_add(8).saturating_add(radix.len()) <= head.len();
    let stopped = || {
        head.get(used).is_some_and(|&u| {
            u.as_byte().is_none_or(|b| !b.is_ascii_alphanumeric() && b != b'(') && radix.first() != Some(&u)
        })
    };
    room || stopped()
}

#[inline(always)]
fn parse_float_inner<T: Unit>(
    s: &[T],
    whole: bool,
    radix: &[T],
    fmt: Format,
    mode: Rounding,
    dialect: Dialect,
) -> Option<ParsedBits> {
    // `byte_at` reads 0 past the end and for a unit that is not a byte: neither is a space,
    // sign, digit or exponent marker, so the scans stop there without separate length checks.
    let mut i = 0usize;
    while is_space(byte_at(s, i)) {
        i += 1;
    }
    let neg = byte_at(s, i) == b'-';
    if neg || byte_at(s, i) == b'+' {
        i += 1;
    }
    let c = byte_at(s, i);
    if c.is_ascii_digit() && (c != b'0' || byte_at(s, i + 1) | 0x20 != b'x') {
        return decimal(s, i, neg, whole, radix, fmt, mode);
    }
    let p = rare(s, i, neg, radix, fmt, mode, dialect);
    if p.used == 0 && radix_at(s, i, radix) {
        return decimal(s, i, neg, whole, radix, fmt, mode);
    }
    Some(p)
}

/// [`parse_float_bits`] from the first units of a text that may go on past them (`whole`: `head`
/// is all of it), so strtod need not measure the text first (D-12.37). `None` when the head
/// cannot decide the parse: no number in it, a number that stops within `8 + radix.len()` units
/// of its end (the parse looks that far past the last unit it takes, at most: "inf" before
/// "inity", an exponent's marker, sign and digit, a hex prefix's `x`, radix and digit) on a
/// letter, a digit or the radix's first unit (any other unit starts no continuation), or one
/// that stops at a NaN's `(` (a payload runs to its `)`, however far).
#[inline(always)]
// TIER(num::parse::parse_float_text): head-only float parse avoiding whole-string length scan.
pub fn parse_float_head<T: Unit>(head: &[T], whole: bool, radix: &[T], fmt: Format, mode: Rounding, dialect: Dialect) -> Option<ParsedBits> {
    let p = parse_float_inner(head, whole, radix, fmt, mode, dialect)?;
    if whole || (p.used > 0 && token_complete(head, false, radix, p.used)) {
        return Some(p);
    }
    // No number: final once the white space and the `8 + radix.len()` units after it are in
    // the head (the furthest a parse that takes nothing looks: sign, radix and digit, "inf",
    // "nan", a hex prefix), so text that is no number is not read to its end.
    let lead = head.iter().take_while(|c| c.as_byte().is_some_and(is_space)).count();
    (p.used == 0 && lead.saturating_add(8).saturating_add(radix.len()) <= head.len()).then_some(p)
}

/// The `strtod` family on the text at the cursor: [`parse_float_head`] on the known units,
/// reading on while the parse could still reach past them, so the text is read only about as far
/// as the number (the slice parse is the core, on a head of the text). Each retry at least
/// doubles the known units ([`text::more`]), so the parses together cost a few times one parse
/// of what was read. Once the known units reach the end ([`Held::ended`]) they are parsed as the
/// whole text.
pub fn parse_float_text<C: Held + ?Sized>(t: &mut C, radix: &[C::Unit], fmt: Format, mode: Rounding, dialect: Dialect) -> ParsedBits {
    // The whole text is known (a slice, a short C text): one parse over it.
    if t.ended() {
        return parse_float_bits(t.known(), radix, fmt, mode, dialect);
    }
    loop {
        let whole = t.ended();
        let head = t.known();
        if (whole || !head.is_empty()) && let Some(p) = parse_float_head(head, whole, radix, fmt, mode, dialect) {
            return p;
        }
        text::more(t);
    }
}

fn bits_of(p: ParsedFloat, fmt: Format) -> ParsedBits {
    ParsedBits { bits: p.value.pack(fmt), used: p.used, range: p.range, inexact: p.inexact }
}

/// Infinity, NaN, hexadecimal, a number that starts with the radix, or no number (`s[i]` is
/// not a decimal digit that starts a decimal number).
#[cold]
#[inline(never)]
fn rare<T: Unit>(s: &[T], i: usize, neg: bool, radix: &[T], fmt: Format, mode: Rounding, dialect: Dialect) -> ParsedBits {
    // Infinity and NaN.
    if eq_ignore_case(s, i, b"inf") {
        let used = if eq_ignore_case(s, i, b"infinity") { i + 8 } else { i + 3 };
        return bits_of(ParsedFloat { value: Float { neg, value: Value::Inf }, used, range: FloatRange::Ok, inexact: false }, fmt);
    }
    if eq_ignore_case(s, i, b"nan") {
        let mut used = i + 3;
        let mut payload = 0u128;
        if byte_at(s, used) == b'(' && used < s.len() {
            let start = used + 1;
            let mut j = start;
            while j < s.len() && (byte_at(s, j).is_ascii_alphanumeric() || byte_at(s, j) == b'_') {
                j += 1;
            }
            if byte_at(s, j) == b')' && j < s.len() {
                let seq = s.get(start..j).unwrap_or(&[]);
                let p = parse_u64(&mut Known::new(seq), 0, dialect);
                if p.parsed.used == seq.len() && p.parsed.status == Status::Ok {
                    payload = u128::from(p.parsed.value);
                }
                used = j + 1;
            }
        }
        return bits_of(ParsedFloat { value: Float { neg, value: Value::Nan { payload, quiet: true } }, used, range: FloatRange::Ok, inexact: false }, fmt);
    }
    // Hexadecimal.
    if byte_at(s, i) == b'0' && byte_at(s, i + 1).eq_ignore_ascii_case(&b'x') {
        let hex_start = i + 2;
        let has_digit = digit_value(byte_at(s, hex_start)).is_some_and(|d| d < 16) && hex_start < s.len()
            || (radix_at(s, hex_start, radix) && digit_value(byte_at(s, hex_start + radix.len())).is_some_and(|d| d < 16) && hex_start + radix.len() < s.len());
        if has_digit {
            return bits_of(parse_hex(s, hex_start, neg, radix, fmt, mode), fmt);
        }
        // "0x" without digits: the "0" is the number.
        return bits_of(result(round(neg, 0, 0, false, fmt, mode), i + 1), fmt);
    }
    ParsedBits { bits: 0, used: 0, range: FloatRange::Ok, inexact: false }
}

/// Up to `most` decimal digits from `s[i..]` appended to `w` (one end test per digit, over a
/// subslice): how many were taken.
#[inline(always)]
fn take_digits<T: Unit>(s: &[T], i: usize, most: usize, w: &mut u64) -> usize {
    let rest = s.get(i..s.len().min(i + most)).unwrap_or(&[]);
    let mut n = 0;
    for &c in rest {
        let d = c.as_byte().unwrap_or(0).wrapping_sub(b'0');
        if d > 9 {
            break;
        }
        *w = *w * 10 + u64::from(d);
        n += 1;
    }
    n
}

/// A decimal number from `start` (a digit, or the radix), in one pass: its first 19
/// significant digits `w`, the power of ten `e10` of `w`'s last digit, and whether a nonzero
/// digit was dropped. The number ends where the grammar ends it: digits with at most one radix
/// (consumed even with no digit after it), then an exponent only when `e`/`E` is followed by an
/// optional sign and at least one digit.
/// Clinger's single-operation IEEE rounding when both significand and power of ten are exact.
#[inline(always)]
fn exact_hw_float(w: u64, e10: i64, neg: bool, used: usize, fmt: Format) -> Option<ParsedBits> {
    let k = e10.unsigned_abs() as usize;
    if let (true, Some(&p)) = (fmt.prec == Format::F64.prec && w <= 1 << 53, EXACT_POW10.get(k)) {
        let x = if e10 >= 0 { w as f64 * p } else { w as f64 / p };
        let x = if neg { -x } else { x };
        return Some(ParsedBits { bits: u128::from(x.to_bits()), used, range: FloatRange::Ok, inexact: false });
    }
    if let (true, Some(&p)) = (fmt.prec == Format::F32.prec && w <= 1 << 24, EXACT_POW10_F32.get(k)) {
        let x = if e10 >= 0 { w as f32 * p } else { w as f32 / p };
        let x = if neg { -x } else { x };
        return Some(ParsedBits { bits: u128::from(x.to_bits()), used, range: FloatRange::Ok, inexact: false });
    }
    None
}

#[inline(always)]
fn decimal<T: Unit>(
    s: &[T], start: usize, neg: bool, whole: bool, radix: &[T], fmt: Format, mode: Rounding,
) -> Option<ParsedBits> {
    let mut i = start;
    let mut w = 0u64;
    let mut e10 = 0i64;
    let mut truncated = false;
    // Leading zeros are not significant; then at most SMALL digits go into `w` (bounded by
    // position, so the loop keeps no count), and the rest only scale or set `truncated`.
    while byte_at(s, i) == b'0' {
        i += 1;
    }
    let first = i;
    i += take_digits(s, i, SMALL, &mut w);
    // Significant digits in `w`.
    let nd = i - first;
    loop {
        let d = byte_at(s, i).wrapping_sub(b'0');
        if d > 9 {
            break;
        }
        e10 += 1;
        truncated |= d != 0;
        i += 1;
    }
    let mut digits = i - start;
    if radix_at(s, i, radix) {
        i += radix.len();
        let frac = i;
        if w == 0 {
            while byte_at(s, i) == b'0' {
                i += 1;
            }
            e10 -= (i - frac) as i64;
        }
        let taken = take_digits(s, i, SMALL - nd, &mut w);
        i += taken;
        e10 -= taken as i64;
        loop {
            let d = byte_at(s, i).wrapping_sub(b'0');
            if d > 9 {
                break;
            }
            truncated |= d != 0;
            i += 1;
        }
        digits += i - frac;
    }
    if digits == 0 {
        return Some(ParsedBits { bits: 0, used: 0, range: FloatRange::Ok, inexact: false });
    }
    let mut used = i;
    if byte_at(s, i) | 0x20 == b'e'
        && let Some((e, end)) = exponent(s, i + 1) {
            e10 = e10.saturating_add(e);
            used = end;
        }
    if !token_complete(s, whole, radix, used) {
        return None;
    }
    if !truncated && mode == Rounding::Nearest
        && let Some(p) = exact_hw_float(w, e10, neg, used, fmt)
    {
        return Some(p);
    }
    if w == 0 {
        return Some(bits_of(result(round(neg, 0, 0, false, fmt, mode), used), fmt));
    }
    if let Some(r) = product(w, e10, truncated, neg, fmt, mode) {
        return Some(bits_of(result(r, used), fmt));
    }
    let zero = Float { neg, value: Value::Zero };
    let fallback = ParsedFloat { value: zero, used: 0, range: FloatRange::Ok, inexact: false };
    Some(bits_of(parse_decimal(s, start, neg, radix, fmt, mode).unwrap_or(fallback), fmt))
}

/// `w × 10^q` (`w != 0`) correctly rounded to `fmt` in `mode`, or `None` when the product
/// cannot settle it (then the big-number path does). With `truncated`, the significand is
/// known only to lie strictly between `w` and `w + 1` (a nonzero digit was dropped).
///
/// The method is Eisel and Lemire's (D. Lemire, "Number Parsing at a Gigabyte per Second",
/// SP&E 51(8), 2021), generalized to every rounding mode and to the x87 format by bounding
/// the error (D-8.13). `10^q = 5^q × 2^q`, and [`POW5`] holds `5^q` as a 128-bit `T` with
/// `5^q = (T + f) × 2^b`, `0 <= f < 1`, `f = 0` exactly for `0 <= q <= 55`. With `w` shifted
/// left to fill 64 bits (`wn`), the exact value is `wn × (T + f)` in units of `2^(b + q − lz)`,
/// which lies in `[P, P + wn)` for the 192-bit `P = wn × T`. In units of 2^64 the value is in
/// `[H, H + err)` with `H = P >> 64` and `err = 2` (`2^(64 + lz) + 3` with `truncated`: `(wn +
/// 2^lz) × (T + 1)` bounds it). Unless the value is exact, it is strictly above `H` and not a
/// dyadic rational on a rounding boundary, so if `[H, H + err)` keeps every bit down to the
/// first bit below the format's precision, `H` with a sticky bit rounds as the value does in
/// every mode, subnormal and overflowing results included.
#[inline(never)]
fn product(w: u64, q: i64, truncated: bool, neg: bool, fmt: Format, mode: Rounding) -> Option<Rounded> {
    if fmt.prec > 64 || q < i64::from(POW5_MIN) || q > i64::from(POW5_MAX) {
        return None;
    }
    let q = q as i32;
    if !truncated && (-27..0).contains(&q) {
        // w × 10^q is a dyadic rational exactly when 5^-q divides w: w × inv(5^-q) mod 2^64 is
        // then the exact quotient, and at most (2^64 − 1) / 5^-q (H. S. Warren, "Hacker's
        // Delight", 2nd ed., §10-17: exact division by a constant).
        let &(inv, max) = INV_POW5.get(q.unsigned_abs() as usize)?;
        let quo = w.wrapping_mul(inv);
        if quo <= max {
            return Some(round(neg, u128::from(quo), q, false, fmt, mode));
        }
    }
    let lz = w.leading_zeros();
    let wn = w << lz;
    let t = *POW5.get((q - POW5_MIN) as usize)?;
    let hi = u128::from(wn) * (t >> 64);
    let lo = u128::from(wn) * (t & u128::from(u64::MAX));
    let h = hi + (lo >> 64);
    let e2 = 64 + floor_log2_pow5(q) - 127 + q - lz as i32;
    if !truncated && (0..=55).contains(&q) {
        return Some(round(neg, h, e2, lo as u64 != 0, fmt, mode));
    }
    let err: u128 = if truncated { (1u128 << (64 + lz)) + 3 } else { 2 };
    let below = 128 - h.leading_zeros() - fmt.prec - 1;
    let room = 1u128 << below;
    if (h & (room - 1)) + err > room {
        return None;
    }
    Some(round(neg, h, e2, true, fmt, mode))
}

fn parse_hex<T: Unit>(s: &[T], start: usize, neg: bool, radix: &[T], fmt: Format, mode: Rounding) -> ParsedFloat {
    let mut q: u128 = 0;
    let mut exp: i64 = 0;
    let mut sticky = false;
    let mut i = start;
    let mut seen_radix = false;
    loop {
        let b = byte_at(s, i);
        if i >= s.len() {
            break;
        }
        if !seen_radix && radix_at(s, i, radix) {
            seen_radix = true;
            i += radix.len();
            continue;
        }
        let Some(d) = digit_value(b).filter(|&d| d < 16) else { break };
        if q >> 120 == 0 {
            q = (q << 4) | u128::from(d);
            if seen_radix {
                exp -= 4;
            }
        } else {
            sticky |= d != 0;
            if !seen_radix {
                exp += 4;
            }
        }
        i += 1;
    }
    let mut used = i;
    // Optional binary exponent.
    if byte_at(s, i).eq_ignore_ascii_case(&b'p') && i < s.len()
        && let Some((e, end)) = exponent(s, i + 1) {
            exp = exp.saturating_add(e);
            used = end;
        }
    let exp = exp.clamp(-1_000_000, 1_000_000) as i32;
    result(round(neg, q, exp, sticky, fmt, mode), used)
}

/// A decimal exponent's digits after the marker: (value clamped to ±10^9, end).
fn exponent<T: Unit>(s: &[T], mut i: usize) -> Option<(i64, usize)> {
    let mut eneg = false;
    match byte_at(s, i) {
        b'-' => {
            eneg = true;
            i += 1;
        }
        b'+' => i += 1,
        _ => {}
    }
    let start = i;
    let mut e: i64 = 0;
    while i < s.len() && byte_at(s, i).is_ascii_digit() {
        e = (e * 10 + i64::from(byte_at(s, i) - b'0')).min(1_000_000_000);
        i += 1;
    }
    (i > start).then_some((if eneg { -e } else { e }, i))
}

/// The mantissa of a decimal number from `start`: whether it has a digit, where it ends, and
/// `dexp`, such that the value is 0.d1d2... × 10^dexp once the first nonzero digit is seen.
/// `keep` receives each significant digit with its index (leading zeros are not significant).
struct Mantissa {
    any_digit: bool,
    end: usize,
    dexp: i64,
    significant: usize,
}

fn scan_mantissa<T: Unit>(s: &[T], start: usize, radix: &[T], mut keep: impl FnMut(usize, u8)) -> Mantissa {
    let mut m = Mantissa { any_digit: false, end: start, dexp: 0, significant: 0 };
    let mut seen_radix = false;
    let mut i = start;
    while i < s.len() {
        let b = byte_at(s, i);
        if !seen_radix && radix_at(s, i, radix) {
            seen_radix = true;
            i += radix.len();
            continue;
        }
        if !b.is_ascii_digit() {
            break;
        }
        m.any_digit = true;
        let d = b - b'0';
        if m.significant == 0 && d == 0 {
            if seen_radix {
                m.dexp -= 1;
            }
        } else {
            if !seen_radix {
                m.dexp += 1;
            }
            keep(m.significant, d);
            m.significant += 1;
        }
        i += 1;
    }
    m.end = i;
    m
}

/// Significant digits a `u64` always holds.
const SMALL: usize = 19;

/// The big-number path for a decimal number (inputs the core cannot settle). Out of line: its
/// digit buffer must not enlarge the core's frame.
#[cold]
#[inline(never)]
fn parse_decimal<T: Unit>(s: &[T], start: usize, neg: bool, radix: &[T], fmt: Format, mode: Rounding) -> Option<ParsedFloat> {
    // Most inputs have at most 19 significant digits: they are read into a u64, with no digit
    // buffer (the common case; the exact rounding below is the same either way).
    let mut small = 0u64;
    let m = scan_mantissa(s, start, radix, |k, d| {
        if k < SMALL {
            small = small * 10 + u64::from(d);
        }
    });
    if !m.any_digit {
        return None;
    }
    if m.significant <= SMALL {
        let (dexp, used) = exponent_part(s, &m);
        return Some(finish(dexp, used, Big::from_u128(u128::from(small)), m.significant, false, neg, fmt, mode));
    }
    let mut kept = [0u8; MAX_KEPT];
    let limit = kept_digits(fmt);
    let mut truncated = false;
    let m = scan_mantissa(s, start, radix, |k, d| {
        if k < limit {
            if let Some(slot) = kept.get_mut(k) {
                *slot = d;
            }
        } else {
            truncated |= d != 0;
        }
    });
    let nkept = m.significant.min(limit);
    // N = the kept digits.
    let mut n = Big::zero();
    for chunk in kept.get(..nkept).unwrap_or(&[]).chunks(19) {
        let mut v = 0u64;
        for &d in chunk {
            v = v * 10 + u64::from(d);
        }
        n.mul_add_small(10u64.pow(chunk.len() as u32), v);
    }
    let (dexp, used) = exponent_part(s, &m);
    Some(finish(dexp, used, n, nkept, truncated, neg, fmt, mode))
}

/// The decimal exponent after the mantissa folded into its `dexp`, and where the number ends.
fn exponent_part<T: Unit>(s: &[T], m: &Mantissa) -> (i64, usize) {
    let i = m.end;
    if byte_at(s, i).eq_ignore_ascii_case(&b'e') && i < s.len()
        && let Some((e, end)) = exponent(s, i + 1) {
            return (m.dexp.saturating_add(e), end);
        }
    (m.dexp, i)
}

/// log10(2) × 10^12, truncated (0.301029995663981...).
const LOG10_2_E12: i64 = 301_029_995_663;

/// Powers of ten a `double` holds exactly.
const EXACT_POW10: [f64; 23] = [1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22];

/// Powers of ten a `float` holds exactly.
const EXACT_POW10_F32: [f32; 11] = [1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10];

/// The range of [`POW5`]: every `q` for which `w × 10^q` (`1 <= w < 10^19`) can round to a
/// finite nonzero `double`, or to the least subnormal in a directed mode (`10^-343 × (10^19 −
/// 1)` is below half of `2^-1074`; `10^309` overflows). Outside it (and for x87 values beyond
/// it), [`product`] defers to the big-number path.
const POW5_MIN: i32 = -343;
const POW5_MAX: i32 = 308;
const POW5_LEN: usize = (POW5_MAX - POW5_MIN + 1) as usize;

/// `floor(q × log2(5))` for `|q| <= 400`: `q × round(2^32 × log2(5)) >> 32`; checked against
/// the exact bit lengths for every entry of [`POW5`] when the table is built.
const fn floor_log2_pow5(q: i32) -> i32 {
    ((q as i64 * 9_972_605_231) >> 32) as i32
}

/// `5^q` for `POW5_MIN <= q <= POW5_MAX` as `T` in `[2^127, 2^128)` with `5^q = (T + f) ×
/// 2^(floor_log2_pow5(q) − 127)`, `0 <= f < 1`: the top 128 bits, truncated (exact for `0 <= q
/// <= 55`, where `5^q < 2^128`). Built at compile time from the definition (10.4 KiB).
static POW5: [u128; POW5_LEN] = table::pow5_table();

/// For `1 <= n <= 27` (every `5^n` below `2^64`): the inverse of `5^n` modulo `2^64` and
/// `(2^64 − 1) / 5^n` (exact division and the divisibility test, [`product`]). Entry 0 unused.
static INV_POW5: [(u64, u64); 28] = table::inv_pow5_table();

#[allow(clippy::indexing_slicing, clippy::cast_possible_truncation)] // compile-time only: indices are loop bounds below the array lengths
mod table {
    use super::{floor_log2_pow5, POW5_LEN, POW5_MAX, POW5_MIN};

    /// The top 128 bits of the little-endian limbs `x` (truncated; a value of one or two limbs
    /// is shifted up whole) and the bit length of `x` (nonzero).
    const fn top128(x: &[u64]) -> (u128, i32) {
        let mut k = x.len();
        while k > 0 && x[k - 1] == 0 {
            k -= 1;
        }
        let lz = x[k - 1].leading_zeros();
        let bits = (k as i32) * 64 - lz as i32;
        let a = x[k - 1] as u128;
        let b = if k >= 2 { x[k - 2] as u128 } else { 0 };
        let c = if k >= 3 { x[k - 3] as u128 } else { 0 };
        // The window a:b:c shifted so that its top bit is bit 191; its top 128 bits.
        let hi = (a << 64 | b) << lz;
        let lo = if lz == 0 { 0 } else { c >> (64 - lz) };
        (hi | lo, bits)
    }

    pub(super) const fn pow5_table() -> [u128; POW5_LEN] {
        let mut out = [0u128; POW5_LEN];
        // q >= 0: x = 5^q exactly (5^308 < 2^716 < 2^768).
        let mut x = [0u64; 12];
        x[0] = 1;
        let mut q = 0;
        while q <= POW5_MAX {
            let (t, bits) = top128(&x);
            assert!(bits - 1 == floor_log2_pow5(q));
            out[(q - POW5_MIN) as usize] = t;
            let mut carry = 0u128;
            let mut k = 0;
            while k < x.len() {
                let v = x[k] as u128 * 5 + carry;
                x[k] = v as u64;
                carry = v >> 64;
                k += 1;
            }
            assert!(carry == 0);
            q += 1;
        }
        // q < 0: y = floor(2^1023 / 5^n) by repeated division by 5, since floor(floor(a / b) /
        // c) = floor(a / (b × c)); 5^343 < 2^797, so y keeps more than 128 bits.
        let mut y = [0u64; 16];
        y[15] = 1 << 63;
        let mut n = 1;
        while n <= -POW5_MIN {
            let mut rem = 0u128;
            let mut k = y.len();
            while k > 0 {
                k -= 1;
                let v = rem << 64 | y[k] as u128;
                y[k] = (v / 5) as u64;
                rem = v % 5;
            }
            let (t, bits) = top128(&y);
            // 5^-n = (T + f) × 2^(bits − 128 − 1023), and that exponent must be
            // floor(log2(5^-n)) − 127.
            assert!(bits - 128 - 1023 == floor_log2_pow5(-n) - 127);
            out[(-n - POW5_MIN) as usize] = t;
            n += 1;
        }
        out
    }

    pub(super) const fn inv_pow5_table() -> [(u64, u64); 28] {
        let mut out = [(0u64, 0u64); 28];
        let mut p = 1u64;
        let mut n = 1;
        while n < 28 {
            p *= 5;
            // Newton's iteration for the inverse modulo 2^64 of an odd p: p is its own inverse
            // to 3 bits, and each step doubles the correct bits.
            let mut inv = p;
            let mut k = 0;
            while k < 5 {
                inv = inv.wrapping_mul(2u64.wrapping_sub(p.wrapping_mul(inv)));
                k += 1;
            }
            assert!(p.wrapping_mul(inv) == 1);
            out[n] = (inv, u64::MAX / p);
            n += 1;
        }
        out
    }
}

/// The value `n` (the first `nkept` significant digits, `truncated` if nonzero digits were
/// dropped) × 10^(dexp − nkept), correctly rounded; the number ends at `used`.
#[allow(clippy::too_many_arguments)]
fn finish(dexp: i64, used: usize, mut n: Big, nkept: usize, truncated: bool, neg: bool, fmt: Format, mode: Rounding) -> ParsedFloat {
    if nkept == 0 {
        return result(round(neg, 0, 0, false, fmt, mode), used);
    }
    // Certain overflow and certain underflow, decided with margin from the format's range.
    // Integer arithmetic only: a floating-point operation here would raise inexact into the
    // caller's environment (D-8.12), and there is no float-to-integer conversion to raise
    // invalid (D-10.95). log10(2) to 12 places; truncation toward zero as before. The products
    // stay below 2^53 (|emax + 1| <= 16384, |emin - prec| <= 16495, times 3.1e11).
    let max10 = i64::from(fmt.emax + 1) * LOG10_2_E12 / 1_000_000_000_000 + 2;
    let min10 = i64::from(fmt.emin() - fmt.prec as i32) * LOG10_2_E12 / 1_000_000_000_000 - 2;
    if dexp - 1 > max10 {
        return result(round(neg, 1, fmt.emax + 2, false, fmt, mode), used);
    }
    if dexp < min10 {
        return result(round(neg, 0, 0, true, fmt, mode), used);
    }
    let e10 = dexp - nkept as i64;
    let r = if e10 >= 0 {
        n.mul_pow10(e10 as u32);
        let (top, shift, rest) = n.top128();
        round(neg, top, shift as i32, rest || truncated, fmt, mode)
    } else {
        let k = (-e10) as u32;
        let mut den = Big::from_u128(1);
        den.mul_pow5(k);
        // Align so that the quotient has prec+3 or prec+4 bits.
        let want = den.bit_len() as i64 + i64::from(fmt.prec) + 3 - n.bit_len() as i64;
        let mut exp2 = -(k as i64);
        if want >= 0 {
            n.shl(want as u32);
            exp2 -= want;
        } else {
            den.shl((-want) as u32);
            exp2 -= want;
        }
        let q = n.div_small_quotient(&den);
        let sticky = !n.is_zero() || truncated;
        round(neg, q, exp2 as i32, sticky, fmt, mode)
    };
    result(r, used)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, clippy::as_conversions, clippy::byte_char_slices)]
mod tests {
    use super::*;

    fn f64_of(s: &str) -> (f64, usize, FloatRange) {
        let p = parse_float(s.as_bytes(), b".", Format::F64, Rounding::Nearest, Dialect::C99);
        (f64::from_bits(p.value.pack(Format::F64) as u64), p.used, p.range)
    }

    #[test]
    fn decimal_matches_rust_parsing() {
        let samples = [
            "0", "1", "-1", "0.1", "1e23", "8.98846567431158e307", "2.2250738585072011e-308", "2.2250738585072014e-308",
            "4.9406564584124654e-324", "2.4703282292062327e-324", "2.4703282292062328e-324", "1.7976931348623157e308",
            "1.7976931348623158e308", "9007199254740993", "123456789012345678901234567890", "0.000000000000000000000000001",
            "3.14159265358979323846264338327950288419716939937510", "1e-400", "1e400", ".5", "5.", "00000.000001e6",
        ];
        for t in samples {
            let want: f64 = t.parse().unwrap();
            let (got, used, _) = f64_of(t);
            assert_eq!(got.to_bits(), want.to_bits(), "{t}");
            assert_eq!(used, t.len(), "{t}");
        }
    }

    /// The exact fast path (at most 2^53, |exponent| ≤ 22) and the short-input path (at most 19
    /// digits) agree with Rust's correctly rounded parser, across and beyond their limits, and
    /// other rounding modes still take the exact path.
    #[test]
    fn fast_paths_match_rust_parsing() {
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for _ in 0..200_000 {
            let digits = 1 + next() % 20;
            let v = next() % 10u64.pow(digits.min(19) as u32);
            let e = (next() % 61) as i64 - 30;
            let t = format!("{v}e{e}");
            let want: f64 = t.parse().unwrap();
            let (got, used, _) = f64_of(&t);
            assert_eq!(got.to_bits(), want.to_bits(), "{t}");
            assert_eq!(used, t.len(), "{t}");
            let frac = format!("{}.{:0>5}", v / 100_000, v % 100_000);
            let want: f64 = frac.parse().unwrap();
            assert_eq!(f64_of(&frac).0.to_bits(), want.to_bits(), "{frac}");
        }
        // 0.3's nearest double is below 0.3, so rounding up differs: the fast path must not apply.
        let up = parse_float(b"0.3", b".", Format::F64, Rounding::Up, Dialect::C99);
        let near = parse_float(b"0.3", b".", Format::F64, Rounding::Nearest, Dialect::C99);
        assert_ne!(up.value, near.value, "Up is not Nearest for 0.3");
    }

    #[test]
    fn special_forms_and_prefixes() {
        assert_eq!(f64_of("  -inFinity!").1, 11);
        assert!(f64_of("nan(123)").0.is_nan());
        assert_eq!(f64_of("nan(12").1, 3, "an unterminated payload is not consumed");
        assert_eq!(f64_of("0x1p-1074").0, 5e-324);
        assert_eq!(f64_of("0x1.8p1").0, 3.0);
        assert_eq!(f64_of("0xg").1, 1, "0x without digits parses the 0");
        assert_eq!(f64_of("1e").1, 1, "an exponent without digits is not consumed");
        assert_eq!(f64_of("abc").1, 0);
        assert_eq!(f64_of("1e400").2, FloatRange::Overflow);
        assert_eq!(f64_of("1e-400").2, FloatRange::Underflow);
        assert_eq!(f64_of("4.9406564584124654e-324").2, FloatRange::Underflow);
    }

    #[test]
    fn integers() {
        let p = parse_i64(&mut Known::new(b"  -0x1F z".as_slice()), 0, Dialect::C99);
        assert_eq!((p.value, p.used, p.status), (-31, 7, Status::Ok));
        let p = parse_i64(&mut Known::new(b"0b101".as_slice()), 0, Dialect::C99);
        assert_eq!((p.value, p.used), (0, 1), "C99: 0b is not a prefix");
        let p = parse_i64(&mut Known::new(b"0b101".as_slice()), 0, Dialect::C23);
        assert_eq!((p.value, p.used), (5, 5));
        let p = parse_i64(&mut Known::new(b"9223372036854775808".as_slice()), 10, Dialect::C99);
        assert_eq!((p.value, p.status), (i64::MAX, Status::Overflow));
        let p = parse_i64(&mut Known::new(b"-9223372036854775808".as_slice()), 10, Dialect::C99);
        assert_eq!((p.value, p.status), (i64::MIN, Status::Ok));
        let u = parse_u64(&mut Known::new(b"-1".as_slice()), 10, Dialect::C99);
        assert_eq!((u.parsed.value, u.negated), (1, true));
        assert_eq!(parse_i64(&mut Known::new(b"+".as_slice()), 10, Dialect::C99).status, Status::NoDigits);
        assert_eq!(parse_i64(&mut Known::new(b"1".as_slice()), 37, Dialect::C99).status, Status::InvalidBase);
        assert_eq!(parse_i64(&mut Known::new(b"zz".as_slice()), 36, Dialect::C99).value, 35 * 36 + 35);
    }

    const MODES: [Rounding; 4] = [Rounding::Nearest, Rounding::Down, Rounding::Up, Rounding::Zero];
    const FORMATS: [Format; 3] = [Format::F32, Format::F64, Format::F80];

    /// The big-number path alone, the reference the core is checked against: the same front
    /// end, then `parse_decimal` for every decimal number (no Clinger, no product).
    fn big_path(s: &[u8], radix: &[u8], fmt: Format, mode: Rounding) -> ParsedBits {
        let mut i = 0;
        while is_space(byte_at(s, i)) {
            i += 1;
        }
        let neg = byte_at(s, i) == b'-';
        if neg || byte_at(s, i) == b'+' {
            i += 1;
        }
        let c = byte_at(s, i);
        let starts = c.is_ascii_digit() && (c != b'0' || byte_at(s, i + 1) | 0x20 != b'x') || (!c.is_ascii_alphabetic() && radix_at(s, i, radix));
        if !starts {
            return parse_float_bits(s, radix, fmt, mode, Dialect::C99);
        }
        match parse_decimal(s, i, neg, radix, fmt, mode) {
            Some(p) => bits_of(p, fmt),
            None => ParsedBits { bits: 0, used: 0, range: FloatRange::Ok, inexact: false },
        }
    }

    /// The core gives the big path's encoding, length and range for `s`; their inexact flags
    /// differ only where Clinger's hardware operation raises its own (to nearest, float or
    /// double, in range).
    fn agrees(s: &[u8], radix: &[u8], fmt: Format, mode: Rounding) {
        let got = parse_float_bits(s, radix, fmt, mode, Dialect::C99);
        let want = big_path(s, radix, fmt, mode);
        let show = || format!("{:?} radix {:?} {fmt:?} {mode:?}: got {got:x?} want {want:x?}", String::from_utf8_lossy(s), String::from_utf8_lossy(radix));
        assert_eq!((got.bits, got.used, got.range), (want.bits, want.used, want.range), "{}", show());
        if got.inexact != want.inexact {
            assert!(!got.inexact && mode == Rounding::Nearest && fmt != Format::F80 && want.range == FloatRange::Ok, "inexact: {}", show());
        }
    }

    /// Published hard cases: the double boundaries (largest finite, least normal and subnormal,
    /// and the halfway points next to them), 2^53 + 1 (Clinger's paper and Lemire's both
    /// discuss the exact-halfway integer), long inputs that decide on a digit far past the
    /// 19th (Lemire §11: the truncated significand), and exact dyadic values the product must
    /// not report as inexact.
    /// x87 inputs at the product's exact range edge, found by solving `w × 5^q mod 2^k` for a
    /// small residue: below `q = 55` the product's low half alone holds the inexact bits (its
    /// sticky decides directed rounding); at `q = 56` the truncated `5^q` puts the product just
    /// under a rounding boundary that the exact value reaches.
    const EDGE: [&str; 6] = [
        "2333040513002930935e40", "6528509357480266575e52", "4178245988787370608e55", "261140374299210663e56",
        "4178245988787370608e56", "8356491977574741216e56",
    ];

    const HARD: [&str; 40] = [
        "2.2250738585072011e-308", "2.2250738585072012e-308", "2.2250738585072014e-308", "2.2250738585072009e-308",
        "4.9406564584124654e-324", "2.4703282292062327e-324", "2.4703282292062328e-324", "4.9406564584124654e-325",
        "1.7976931348623157e308", "1.7976931348623158e308", "1.7976931348623159e308", "1.797693134862315807e308",
        "9007199254740993", "9007199254740993.0000000000000000001", "9007199254740992.9999999999999999999", "9007199254740995",
        "18014398509481987", "1.00000000000000011102230246251565404236316680908203125", "1.00000000000000011102230246251565404236316680908203124",
        "1.00000000000000011102230246251565404236316680908203126", "7450580596923828125e-27", "0.5", "0.000244140625", "1.5e-45",
        "3.4028235677973366e38", "3.4028234663852886e38", "1.4012984643248170709e-45", "7.0064923216240853546e-46",
        "16777217", "16777217.000000000001", "33554435", "1e23", "8.98846567431158e307", "123456789012345678901234567890",
        "6.103515625e-05", "1.18973149535723176502e4932", "3.64519953188247460253e-4951", "1e-400", "1e400", "0.1",
    ];

    #[test]
    fn core_agrees_with_big_path_on_forms_and_hard_cases() {
        let forms = [
            "938033", " \t-42", "+7", "-0", "0", "007", "9007199254740992", "123 456", "12\n", "5,5", "77abc", "12e0", "1.5e1", "1e", "1e+", "2E-x", "00x5", "5.", "5..5",
            "3.14159", "-2.5e-3", ".5", "+.25", "12.5", "12e3", "12E3", "9999999999999999999", "1234567890123456789", "1e22", "1e-22", "0.000", "-0.0", "-0e-5", "4.35",
            "12345678901234567890", "1.2345678901234567890", "0x1A", "0X1p3", "1e-23", "", "-", " +", ".", "-.e5", "inf", "nan", "e5", "1e999999999999", "0e999999999",
            "00000000000000000000000000001", "0.00000000000000000000000000001e10", "1000000000000000000000000000000e-30",
        ];
        for s in forms.iter().chain(HARD.iter()).chain(EDGE.iter()) {
            for fmt in FORMATS {
                for mode in MODES {
                    agrees(s.as_bytes(), b".", fmt, mode);
                    agrees(s.as_bytes(), b",", fmt, mode);
                }
            }
        }
        for fmt in FORMATS {
            agrees("1\u{66b}25".as_bytes(), "\u{66b}".as_bytes(), fmt, Rounding::Nearest);
            agrees("1\u{66b}".as_bytes(), "\u{66b}".as_bytes(), fmt, Rounding::Nearest);
        }
        // The locale's radix (spec §8.2, D-8.3): "5,5" is 5.5 with radix ",", 5 with "."; a
        // multibyte radix matches whole (U+066A shares its first byte with the radix U+066B).
        let f = |s: &str, radix: &str| {
            let p = parse_float_bits(s.as_bytes(), radix.as_bytes(), Format::F64, Rounding::Nearest, Dialect::C99);
            (f64::from_bits(p.bits as u64), p.used)
        };
        assert_eq!(f("5,5", ","), (5.5, 3));
        assert_eq!(f("5,5", "."), (5.0, 1));
        assert_eq!(f("1\u{66b}25", "\u{66b}"), (1.25, 5));
        assert_eq!(f("1\u{66a}25", "\u{66b}"), (1.0, 1));
        assert_eq!(f("\u{66b}5", "\u{66b}"), (0.5, 3));
        // An exact dyadic value through the product is exact (no inexact, no underflow).
        let p = parse_float_bits(b"7450580596923828125e-27", b".", Format::F64, Rounding::Up, Dialect::C99);
        assert_eq!((f64::from_bits(p.bits as u64), p.inexact), (2f64.powi(-27), false));
        let p = parse_float_bits(b"0.5", b".", Format::F80, Rounding::Down, Dialect::C99);
        assert!(!p.inexact && p.range == FloatRange::Ok);
    }

    #[test]
    fn core_agrees_with_big_path_on_generated_strings() {
        // Deterministic random strings over the characters that steer the scan.
        let alphabet = b"0123456789000999..,eE+- \txX";
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        for _ in 0..20_000 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let len = (state >> 59) as usize + 1;
            let mut s = [0u8; 32];
            let mut r = state;
            for slot in s.iter_mut().take(len) {
                r = r.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                *slot = alphabet[(r >> 33) as usize % alphabet.len()];
            }
            for fmt in FORMATS {
                for mode in MODES {
                    agrees(&s[..len], b".", fmt, mode);
                    agrees(&s[..len], b",", fmt, mode);
                }
            }
        }
    }

    /// The product settles ordinary inputs in every mode and format it serves (the big path is
    /// only for the rest), exact dyadic values exactly. No spec clause: D-8.13's cost claim.
    #[test]
    fn product_settles_ordinary_inputs() {
        let cases = [(314_159, -5, false), (1, 300, false), (1, -300, false), (31_415_926_535_897_932, -16, false), (1_234_567_890_123_456_789, -10, true), (25, 40, false)];
        for fmt in FORMATS {
            for mode in MODES {
                for (w, q, truncated) in cases {
                    assert!(product(w, q, truncated, false, fmt, mode).is_some() || fmt == Format::F80 && truncated, "{w}e{q} {fmt:?} {mode:?}");
                }
                let r = product(5, -1, false, false, fmt, mode).unwrap();
                assert!(!r.inexact, "0.5 is exact ({fmt:?} {mode:?})");
            }
        }
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            // SplitMix64.
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    fn push_int(buf: &mut Vec<u8>, v: i64) {
        buf.extend_from_slice(v.to_string().as_bytes());
    }

    /// One random input for `fmt` into `buf`: a significand of 1 to 25 digits (more than 19
    /// leaves a truncated significand) with a radix somewhere and an exponent across the
    /// format's range (mostly where the power-of-five table applies); or, every fourth input,
    /// the exact decimal expansion of a representable value or of a midpoint between two
    /// neighbours, cut to 1 to 40 digits, possibly bumped one unit in its last digit (the
    /// inputs closest to a rounding boundary).
    fn generate(rng: &mut Rng, fmt: Format, buf: &mut Vec<u8>) {
        buf.clear();
        if rng.below(2) == 0 {
            buf.push(b'-');
        }
        if rng.below(4) != 0 {
            let most = if rng.below(3) == 0 { 25 } else { 19 };
            let nd = 1 + rng.below(most) as usize;
            let point = rng.below(nd as u64 + 1) as usize;
            for k in 0..nd {
                if k == point {
                    buf.push(b'.');
                }
                buf.push(b'0' + rng.below(10) as u8);
            }
            let span = if rng.below(8) == 0 { i64::from(fmt.emax) * 31 / 100 + 30 } else { (i64::from(fmt.emax) * 31 / 100 + 30).min(360) };
            buf.push(b'e');
            push_int(buf, rng.below(2 * span as u64 + 1) as i64 - span);
            return;
        }
        // A representable value m × 2^e, or the midpoint (2m + 1) × 2^(e − 1).
        let prec = fmt.prec;
        let emin_lsb = fmt.emin() - (prec as i32 - 1);
        let emax_lsb = fmt.emax - (prec as i32 - 1);
        let wide = rng.below(8) == 0 || fmt == Format::F32;
        let (lo, hi) = if wide { (emin_lsb, emax_lsb) } else { (emin_lsb.max(-1140), emax_lsb.min(1000)) };
        let e = lo + rng.below((hi - lo + 1) as u64) as i32;
        let m = u128::from(rng.next()) & ((1u128 << prec) - 1) | if e == emin_lsb && rng.below(2) == 0 { 0 } else { 1u128 << (prec - 1) };
        let m = m.max(1);
        let (mant, exp) = if rng.below(2) == 0 { (m, e) } else { (2 * m + 1, e - 1) };
        let d = crate::num::format::exact(mant, exp);
        let digits = d.digits();
        let keep = (1 + rng.below(40) as usize).min(digits.len());
        let mut cut: Vec<u8> = digits[..keep].iter().map(|&x| b'0' + x).collect();
        if rng.below(3) == 0 {
            // One unit more in the last kept digit (carrying).
            let mut k = cut.len();
            loop {
                if k == 0 {
                    cut.insert(0, b'1');
                    break;
                }
                k -= 1;
                if cut[k] == b'9' {
                    cut[k] = b'0';
                } else {
                    cut[k] += 1;
                    break;
                }
            }
            buf.extend_from_slice(b"0.");
            buf.extend_from_slice(&cut);
            buf.push(b'e');
            push_int(buf, i64::from(d.exp10) + i64::from(cut.len() > keep));
        } else {
            buf.extend_from_slice(b"0.");
            buf.extend_from_slice(&cut);
            buf.push(b'e');
            push_int(buf, i64::from(d.exp10));
        }
    }

    /// Random cross-check of the core against the big path: `NIJI_FLOAT_XCHECK` inputs per
    /// format (default 20,000; D-8.13 records the 10^7-per-format run), each in all four modes,
    /// on every available thread.
    #[test]
    fn core_agrees_with_big_path_on_random_inputs() {
        let n: u64 = std::env::var("NIJI_FLOAT_XCHECK").ok().and_then(|v| v.parse().ok()).unwrap_or(20_000);
        let threads = std::thread::available_parallelism().map_or(1, usize::from).clamp(1, 32) as u64;
        for (fi, fmt) in FORMATS.into_iter().enumerate() {
            std::thread::scope(|sc| {
                for t in 0..threads {
                    sc.spawn(move || {
                        let mut rng = Rng(0x5EED_0000 + (fi as u64) * 1_000 + t);
                        let mut buf = Vec::with_capacity(64);
                        let mut k = t;
                        while k < n {
                            generate(&mut rng, fmt, &mut buf);
                            for mode in MODES {
                                agrees(&buf, b".", fmt, mode);
                            }
                            k += threads;
                        }
                    });
                }
            });
            println!("float cross-check: {fmt:?}: {n} inputs x 4 modes agree");
        }
    }
}
