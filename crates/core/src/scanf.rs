//! Formatted input (spec §12.7; D-12.6, D-12.13): the `scanf` format language over byte input
//! (`scanf`, `fscanf`, `sscanf`) or wide input (`wscanf`, `fwscanf`, `swscanf`). Design record:
//! D-12.24.
//!
//! [`scan`] walks the format one directive at a time (white space, an ordinary unit, or a
//! conversion specification decoded on the spot into a `Spec`; no pre-pass, no allocation). Each
//! conversion is a small state machine over the [`Input`], which yields one unit at a time with
//! one unit of pushback: a field ends at the first unit that cannot continue it, and that unit is
//! given back. A field that ends while it is only the start of a number (`1e`, `0x` as a floating
//! number, `-`) is consumed and the conversion fails (spec §12.7, D-12.13). Values go to a
//! [`Sink`], which owns the caller's pointer arguments: the engine names an argument by its index,
//! so positional (`%2$d`) and sequential conversions are one model.
//!
//! Integer fields accumulate a saturating 64-bit magnitude, then fit it to the destination's
//! width: signed values out of range store the nearest bound, unsigned ones clamp the magnitude
//! and negate modulo 2^N (D-12.6). Floating fields are checked and normalised to ASCII here and
//! converted by the exact float engine (D-8.5), correctly rounded in the caller's rounding mode.
//! A `%[` set is compiled to a 256-bit map of the units below 256; a wide set naming higher units
//! is also tested against its text in the format. Text for a caller's buffer is stored in chunks
//! as it is converted, so a long field needs no buffer of its own size; `%m` text is collected.

use crate::ctype::{self, Class};
use crate::error::{Errno, Result};
use crate::locale::Locale;
use crate::mem::{InlineVec, TryVec};
use crate::num::float::{Format, Rounding};
use crate::num::parse::{parse_float_bits, read_integer, Dialect, FloatRange, Radix, Signals};
use crate::text::Source;
use crate::text::{self, Decoded, Encoding, MbState};

/// The symbol set a call came through (spec §12.7, ⚑ COMPAT).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Set {
    /// The plain names: `%a` before `s`, `S` or `[` allocates (the pre-C99 GNU meaning).
    #[default]
    Gnu,
    /// `__isoc99_*`: `%a` is a floating conversion.
    C99,
    /// `__isoc23_*`: also `%i` accepts a `0b` prefix.
    C23,
}

/// A unit of a format: a byte (the narrow functions) or a `wchar_t` (the wide ones). The input
/// has the same kind of unit as the format.
pub trait FmtUnit: crate::bytes::Unit {
    /// True for `wchar_t` formats (and wide input).
    const WIDE: bool;
    /// The unit's value: a byte, or a code point.
    fn code(self) -> u32;
    /// Units as bytes: `Some` for byte units (fields scanned in place), `None` for wide ones.
    fn narrow(s: &[Self]) -> Option<&[u8]>;
}

impl FmtUnit for u8 {
    const WIDE: bool = false;
    #[inline]
    fn code(self) -> u32 {
        u32::from(self)
    }
    #[inline(always)]
    fn narrow(s: &[u8]) -> Option<&[u8]> {
        Some(s)
    }
}

impl FmtUnit for i32 {
    const WIDE: bool = true;
    #[inline(always)]
    fn narrow(_: &[i32]) -> Option<&[u8]> {
        None
    }
    #[inline]
    fn code(self) -> u32 {
        // The bits as they are: a negative `wchar_t` is no character and matches nothing.
        u32::from_ne_bytes(self.to_ne_bytes())
    }
}

/// What an [`Input`] lends the scan.
pub enum Lent<'s, U> {
    /// The units available now, never empty (a stream's read window, or a bounded chunk of a
    /// string); `true` when they reach the end of the input.
    Units(&'s [U], bool),
    /// One unit (an input decoded one character at a time, a wide stream).
    One(U),
    /// The end of the input.
    End,
}

/// The text being scanned: a string, or a stream whose lock the caller holds. It lends a window
/// of what is available, and is told how much of it the scan took
/// (D-12.37), as the output side holds a window of the stream's buffer (D-12.19): one call per
/// window, not one per unit. A unit the scan looked at but did not take stays in the input
/// (the one unit of pushback of spec §12.7).
pub trait Input<'s> {
    /// The input's unit (the format's).
    type Unit: FmtUnit;
    /// Take the first `used` units of what was lent last (all of them), then lend what
    /// follows. `Err` on a read or encoding error, which is an input failure like the end of
    /// input.
    fn lend(&mut self, used: usize) -> Result<Lent<'s, Self::Unit>>;
    /// The scan is over: take the first `used` units of what was lent last; the rest stay
    /// unread.
    fn finish(&mut self, used: usize);
}

/// The caller's objects, named by the pointer arguments.
pub trait Sink {
    /// The address held by pointer argument `n` (1-based); 0 when there is none.
    fn pointer(&mut self, n: usize) -> usize;
    /// Store the low `size` bytes of `value` (an integer of that size) at `addr`.
    fn int(&mut self, addr: usize, size: usize, value: u64);
    /// Store `data` at `addr` (text, or the bytes of a floating value).
    fn bytes(&mut self, addr: usize, data: &[u8]);
    /// Store wide characters (`wchar_t`) at `addr`.
    fn wide(&mut self, addr: usize, data: &[u32]);
    /// `%m`: a new allocation holding `data`, its address stored in the pointer at `addr`.
    fn alloc_bytes(&mut self, addr: usize, data: &[u8]) -> Result<()>;
    /// `%m` for wide characters.
    fn alloc_wide(&mut self, addr: usize, data: &[u32]) -> Result<()>;
    /// `%m` that failed: a null pointer stored at `addr`.
    fn null(&mut self, addr: usize);
}

/// What a scan needs from the caller's environment.
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    /// The calling thread's locale: white space, the radix and thousands separator, and the
    /// multibyte encoding of `%ls` (byte input) and `%s` (wide input).
    pub loc: &'a Locale,
    /// The locale's multibyte encoding.
    pub enc: Encoding,
    /// The rounding mode of floating conversions.
    pub rounding: Rounding,
    /// The symbol set.
    pub set: Set,
}

/// How a scan ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// The number of assignments made.
    Assigned(usize),
    /// An input failure (end of input, a read or encoding error) before the first conversion
    /// completed: `EOF`.
    InputFailure,
}

/// The result of [`scan`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Scanned {
    /// How it ended.
    pub outcome: Outcome,
    /// An error to report through `errno` (a read error, or `EILSEQ`), whatever the outcome.
    pub error: Option<Errno>,
    /// The IEEE exceptions the float conversions signalled, for the caller to raise (D-8.12).
    pub signals: Signals,
    /// A floating conversion's result was out of range: `errno` is `ERANGE`, as `strtod`
    /// reports it (D-12.26), unless `error` names an error, which is reported instead.
    pub range: bool,
}

// ------------------------------------------------------------------------------ the format

/// The unit at `i` of a format, `None` past its end.
fn at<F: FmtUnit>(fmt: &[F], i: usize) -> Option<u32> {
    fmt.get(i).map(|u| u.code())
}

/// Whether `u` is the ASCII character `c`.
fn is(u: Option<u32>, c: u8) -> bool {
    u == Some(u32::from(c))
}

/// `u` as a byte, `None` when it is none or above 255.
fn byte(u: Option<u32>) -> Option<u8> {
    u.and_then(|c| u8::try_from(c).ok())
}

/// The ASCII lower case of `u`; 0 when it is none or not ASCII.
fn lower(u: Option<u32>) -> u8 {
    byte(u).filter(u8::is_ascii).map_or(0, |b| b.to_ascii_lowercase())
}

/// The value of `u` as an ASCII digit of `base` (2 to 16).
fn digit(u: Option<u32>, base: u32) -> Option<u32> {
    char::from_u32(u?)?.to_digit(base)
}

/// A decimal number at `*i` of the format, advancing past it; `None` without a digit.
fn number<F: FmtUnit>(fmt: &[F], i: &mut usize) -> Option<usize> {
    let mut n: Option<usize> = None;
    while let Some(d) = digit(at(fmt, *i), 10) {
        let d = usize::try_from(d).unwrap_or(0);
        n = Some(n.unwrap_or(0).saturating_mul(10).saturating_add(d));
        *i = i.saturating_add(1);
    }
    n
}

/// A length modifier.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Len {
    /// `hh`.
    Char,
    /// `h`.
    Short,
    /// None given.
    Int,
    /// `l`.
    Long,
    /// `ll`, `q`, `L`.
    LongLong,
    /// `j`, `z`, `Z`, `t` (and `%p`).
    Max,
}

impl Len {
    /// The size in bytes of an integer destination (x86_64).
    fn int_size(self) -> usize {
        match self {
            Len::Char => 1,
            Len::Short => 2,
            Len::Int => 4,
            Len::Long | Len::LongLong | Len::Max => 8,
        }
    }

    /// The format of a floating destination and the bytes stored (`long double` is the x87
    /// 80-bit format; its padding is left alone).
    fn float(self) -> (Format, usize) {
        match self {
            Len::Long => (Format::F64, 8),
            Len::LongLong => (Format::F80, 10),
            Len::Char | Len::Short | Len::Int | Len::Max => (Format::F32, 4),
        }
    }
}

/// What a specification converts.
#[derive(Clone, Copy)]
enum Conv {
    /// An integer in `base` (`None`: by its prefix); `bin`: by prefix also takes a `0b` prefix.
    Int { base: Option<Radix>, signed: bool, bin: bool },
    /// `a e f g` and their capitals.
    Float,
    /// `c`, `C`.
    Chars,
    /// `s`, `S`.
    Str,
    /// `[`: the set's text is `fmt[start..end]`.
    Set { neg: bool, start: usize, end: usize },
    /// `n`.
    Count,
    /// `%%`.
    Percent,
}

/// One conversion specification: `%[n$][*'][width][m][len]conv`.
#[derive(Clone, Copy)]
struct Spec {
    /// The positional argument (`%n$`).
    arg: Option<usize>,
    /// `*`: convert, assign nothing.
    skip: bool,
    /// `'`: accept the locale's thousands separator after a digit.
    group: bool,
    /// `None`: not given (or 0).
    width: Option<usize>,
    /// `m` (or the plain set's `%a` before `s`, `S`, `[`).
    alloc: bool,
    len: Len,
    /// A text conversion into `wchar_t` (`l`, `S`, `C`).
    wide: bool,
    conv: Conv,
}

/// Decode the specification after a `%` (`start` is the index after it): the specification and
/// the index after it, or `None` when it is not a valid one.
fn spec<F: FmtUnit>(fmt: &[F], start: usize, set: Set) -> Option<(Spec, usize)> {
    let mut s = Spec { arg: None, skip: false, group: false, width: None, alloc: false, len: Len::Int, wide: false, conv: Conv::Percent };
    let mut i = start;
    if is(at(fmt, i), b'%') {
        return Some((s, i.saturating_add(1)));
    }
    let mut j = i;
    let pos = number(fmt, &mut j).filter(|_| is(at(fmt, j), b'$'));
    if let Some(n) = pos {
        if n == 0 {
            return None;
        }
        s.arg = Some(n);
        i = j.saturating_add(1);
    }
    loop {
        match byte(at(fmt, i)) {
            Some(b'*') => s.skip = true,
            Some(b'\'') => s.group = true,
            _ => break,
        }
        i = i.saturating_add(1);
    }
    s.width = number(fmt, &mut i).filter(|&w| w > 0);
    if is(at(fmt, i), b'm') {
        s.alloc = true;
        i = i.saturating_add(1);
    }
    let (len, used) = match (byte(at(fmt, i)), byte(at(fmt, i.saturating_add(1)))) {
        (Some(b'h'), Some(b'h')) => (Len::Char, 2),
        (Some(b'h'), _) => (Len::Short, 1),
        (Some(b'l'), Some(b'l')) => (Len::LongLong, 2),
        (Some(b'l'), _) => (Len::Long, 1),
        (Some(b'q' | b'L'), _) => (Len::LongLong, 1),
        (Some(b'j' | b'z' | b'Z' | b't'), _) => (Len::Max, 1),
        _ => (Len::Int, 0),
    };
    s.len = len;
    i = i.saturating_add(used);
    let mut conv = byte(at(fmt, i))?;
    i = i.saturating_add(1);
    if conv == b'a' && set == Set::Gnu && matches!(byte(at(fmt, i)), Some(b's' | b'S' | b'[')) {
        s.alloc = true;
        conv = byte(at(fmt, i))?;
        i = i.saturating_add(1);
    }
    s.conv = match conv {
        b'd' => Conv::Int { base: Some(Radix::TEN), signed: true, bin: false },
        b'i' => Conv::Int { base: None, signed: true, bin: set == Set::C23 },
        b'o' => Conv::Int { base: Some(Radix::EIGHT), signed: false, bin: false },
        b'u' => Conv::Int { base: Some(Radix::TEN), signed: false, bin: false },
        b'x' | b'X' => Conv::Int { base: Some(Radix::SIXTEEN), signed: false, bin: false },
        b'b' => Conv::Int { base: Some(Radix::TWO), signed: false, bin: true },
        b'p' => {
            s.len = Len::Max;
            Conv::Int { base: Some(Radix::SIXTEEN), signed: false, bin: false }
        }
        b'a' | b'A' | b'e' | b'E' | b'f' | b'F' | b'g' | b'G' => Conv::Float,
        b'c' => Conv::Chars,
        b'C' => {
            s.wide = true;
            Conv::Chars
        }
        b's' => Conv::Str,
        b'S' => {
            s.wide = true;
            Conv::Str
        }
        b'[' => {
            let (neg, set_start, end) = set_bounds(fmt, i)?;
            i = end.saturating_add(1);
            Conv::Set { neg, start: set_start, end }
        }
        b'n' => Conv::Count,
        _ => return None,
    };
    if matches!(s.conv, Conv::Chars | Conv::Str | Conv::Set { .. }) {
        s.wide |= s.len == Len::Long;
    } else if s.alloc {
        return None;
    }
    Some((s, i))
}

/// The bounds of a set after `%[` (`i` is the index after the `[`): negated, the start of its
/// text, and the index of its closing `]`; `None` when it is not closed. A `]` first (after any
/// `^`) is a member.
fn set_bounds<F: FmtUnit>(fmt: &[F], i: usize) -> Option<(bool, usize, usize)> {
    let neg = is(at(fmt, i), b'^');
    let start = if neg { i.saturating_add(1) } else { i };
    let mut k = if is(at(fmt, start), b']') { start.saturating_add(1) } else { start };
    loop {
        let u = at(fmt, k)?;
        if u == u32::from(b']') {
            return Some((neg, start, k));
        }
        k = k.saturating_add(1);
    }
}

/// Call `f(lo, hi)` for each member range of the set text `fmt[start..end]`: `a-z` is a range
/// when `a <= z`, a reversed one is its three characters, and a `-` first or last is a member.
fn set_items<F: FmtUnit>(fmt: &[F], start: usize, end: usize, mut f: impl FnMut(u32, u32)) {
    let mut k = start;
    while k < end {
        let Some(c) = at(fmt, k) else { break };
        let after = k.saturating_add(2);
        let range_end = at(fmt, after).filter(|_| after < end && is(at(fmt, k.saturating_add(1)), b'-'));
        if let Some(hi) = range_end {
            if c <= hi {
                f(c, hi);
            } else {
                f(c, c);
                f(u32::from(b'-'), u32::from(b'-'));
                f(hi, hi);
            }
            k = k.saturating_add(3);
            continue;
        }
        f(c, c);
        k = k.saturating_add(1);
    }
}

/// A compiled `%[` set.
struct ScanSet {
    /// Members below 256, one bit each.
    map: [u64; 4],
    neg: bool,
    start: usize,
    end: usize,
    /// A range reaches above 255 (wide formats only): such units are tested against the text.
    high: bool,
}

impl ScanSet {
    fn new<F: FmtUnit>(fmt: &[F], neg: bool, start: usize, end: usize) -> ScanSet {
        let mut map = [0u64; 4];
        let mut high = false;
        set_items(fmt, start, end, |lo, hi| {
            high |= hi > 255;
            let mut c = lo;
            while let Some(b) = u8::try_from(c).ok().filter(|_| c <= hi) {
                if let Some(word) = map.get_mut(usize::from(b.wrapping_shr(6))) {
                    *word |= 1u64.wrapping_shl(u32::from(b & 63));
                }
                c = c.saturating_add(1);
            }
        });
        ScanSet { map, neg, start, end, high }
    }

    fn contains<F: FmtUnit>(&self, fmt: &[F], u: u32) -> bool {
        let member = match u8::try_from(u) {
            Ok(b) => self.map.get(usize::from(b.wrapping_shr(6))).is_some_and(|w| w.wrapping_shr(u32::from(b & 63)) & 1 == 1),
            Err(_) if self.high => {
                let mut hit = false;
                set_items(fmt, self.start, self.end, |lo, hi| hit |= (lo..=hi).contains(&u));
                hit
            }
            Err(_) => false,
        };
        member != self.neg
    }
}

// ------------------------------------------------------------------------------- the input

/// The input as the scan reads it (D-12.37): the units the [`Input`] lent last and the scan's
/// position in them, its count of units taken and its first error. A unit is looked at
/// ([`Reader::peek`]) before it is taken ([`Reader::bump`]); one that is not taken stays in the
/// input.
struct Reader<'a, 's, F: FmtUnit, I: Input<'s, Unit = F> + ?Sized> {
    input: &'a mut I,
    loc: &'a Locale,
    /// Wide input (white space is a wide class).
    wide: bool,
    /// The units lent last (empty when one unit was lent alone).
    win: &'s [F],
    /// Units of what was lent last that are taken.
    pos: usize,
    /// Units lent last: `win.len()`, or 1 for a unit lent alone.
    len: usize,
    /// A unit lent alone ([`Lent::One`]).
    held: Option<F>,
    /// What was lent last reaches the end of the input.
    last: bool,
    /// Units taken before what was lent last.
    done: usize,
    /// The input ended or failed: no further reads.
    ended: bool,
    error: Option<Errno>,
}

impl<'s, F: FmtUnit, I: Input<'s, Unit = F> + ?Sized> Reader<'_, 's, F, I> {
    /// The next unit, not taken; `None` at the end of input (or after an error).
    #[inline(always)]
    fn peek(&mut self) -> Option<u32> {
        match self.win.get(self.pos) {
            Some(u) => Some(u.code()),
            None => self.refill(),
        }
    }

    /// Take the unit [`Reader::peek`] returned.
    #[inline(always)]
    fn bump(&mut self) {
        self.pos = self.pos.saturating_add(1);
    }

    /// Take `n` units of [`Reader::rest`].
    #[inline(always)]
    fn advance(&mut self, n: usize) {
        self.pos = self.pos.saturating_add(n);
    }

    /// The units lent and not taken (empty when a unit was lent alone).
    #[inline(always)]
    fn rest(&self) -> &'s [F] {
        self.win.get(self.pos..).unwrap_or(&[])
    }

    /// Units taken so far (`%n`).
    fn used(&self) -> usize {
        self.done.saturating_add(self.pos)
    }

    /// Past what was lent: the unit lent alone if it is not taken, else what the input lends
    /// next (everything lent before is taken).
    #[inline(never)]
    fn refill(&mut self) -> Option<u32> {
        if self.pos < self.len {
            return self.held.map(FmtUnit::code);
        }
        if self.ended || self.last {
            self.ended = true;
            return None;
        }
        let taken = self.pos;
        self.done = self.done.saturating_add(taken);
        self.pos = 0;
        self.win = &[];
        self.len = 0;
        self.held = None;
        let lent = self.input.lend(taken);
        match lent {
            Ok(Lent::Units(w, last)) if !w.is_empty() => {
                self.win = w;
                self.len = w.len();
                self.last = last;
                w.first().map(|u| u.code())
            }
            Ok(Lent::One(u)) => {
                self.held = Some(u);
                self.len = 1;
                Some(u.code())
            }
            Ok(_) => {
                self.ended = true;
                None
            }
            Err(e) => {
                self.ended = true;
                self.error = self.error.or(Some(e));
                None
            }
        }
    }

    fn space(&self, c: u32) -> bool {
        is_space(c, self.wide, self.loc)
    }

    /// Skip white space; false at the end of input.
    fn skip_space(&mut self) -> bool {
        while let Some(c) = self.peek() {
            if !self.space(c) {
                return true;
            }
            self.bump();
        }
        false
    }
}

impl<'s, F: FmtUnit, I: Input<'s, Unit = F> + ?Sized> Source for Reader<'_, 's, F, I> {
    type Unit = F;
    #[inline(always)]
    fn peek(&mut self) -> Option<u32> {
        Reader::peek(self)
    }
    #[inline(always)]
    fn bump(&mut self) {
        Reader::bump(self);
    }
    #[inline(always)]
    fn taken(&self) -> usize {
        self.used()
    }
}

fn is_space(c: u32, wide: bool, loc: &Locale) -> bool {
    if wide {
        ctype::is_w(c, Class::SPACE, loc)
    } else {
        u8::try_from(c).is_ok_and(|b| ctype::classes(b, loc).intersects(Class::SPACE))
    }
}

/// Where a floating field's units come from: the input (copied, normalised, as they are
/// taken), or the units already lent (scanned in place, nothing copied).
trait Src: Source {
    /// Keep a unit of the normalised text.
    fn keep(&mut self, b: u8) -> Result<()>;
}

/// A floating field read from the input and copied: for a field that straddles what the input
/// lent, a wide input, or one with group separators.
struct Copied<'r, R: Source + ?Sized> {
    r: &'r mut R,
    text: TryVec<u8>,
}

impl<R: Source + ?Sized> Source for Copied<'_, R> {
    type Unit = R::Unit;
    #[inline(always)]
    fn peek(&mut self) -> Option<u32> {
        self.r.peek()
    }
    #[inline(always)]
    fn bump(&mut self) {
        self.r.bump();
    }
    #[inline(always)]
    fn taken(&self) -> usize {
        self.r.taken()
    }
}

impl<R: Source + ?Sized> Src for Copied<'_, R> {
    fn keep(&mut self, b: u8) -> Result<()> {
        self.text.push(b)
    }
}

/// A floating field scanned in the units already lent, which are not taken here. `short`: the
/// scan looked past them, so the field is not known to end inside them.
struct InPlace<'s> {
    s: &'s [u8],
    i: usize,
    short: bool,
}

impl Source for InPlace<'_> {
    type Unit = u8;
    #[inline(always)]
    fn taken(&self) -> usize {
        self.i
    }
    #[inline(always)]
    fn peek(&mut self) -> Option<u32> {
        let u = self.s.get(self.i).map(|&b| u32::from(b));
        self.short |= u.is_none();
        u
    }
    #[inline(always)]
    fn bump(&mut self) {
        self.i = self.i.saturating_add(1);
    }
}

impl Src for InPlace<'_> {
    #[inline(always)]
    fn keep(&mut self, _: u8) -> Result<()> {
        Ok(())
    }
}

/// A cursor that stops after `left` units (an integer field's width).
struct Limited<'r, C: ?Sized> {
    c: &'r mut C,
    left: usize,
}

impl<C: Source + ?Sized> Source for Limited<'_, C> {
    type Unit = C::Unit;
    #[inline(always)]
    fn taken(&self) -> usize {
        self.c.taken()
    }
    #[inline(always)]
    fn peek(&mut self) -> Option<u32> {
        if self.left == 0 { None } else { self.c.peek() }
    }
    #[inline(always)]
    fn bump(&mut self) {
        self.left = self.left.saturating_sub(1);
        self.c.bump();
    }
}

/// The units a field may still take.
struct Field(usize);

impl Field {
    #[inline(always)]
    fn peek<C: Source + ?Sized>(&self, r: &mut C) -> Option<u32> {
        if self.0 == 0 { None } else { r.peek() }
    }

    #[inline(always)]
    fn bump<C: Source + ?Sized>(&mut self, r: &mut C) {
        self.0 = self.0.saturating_sub(1);
        r.bump();
    }
}

/// How reading a field ended.
enum Got<T> {
    /// A complete field.
    Done(T),
    /// The input does not match (what was read of the field is consumed).
    Mismatch,
    /// End of input (or an error) before the field's first unit.
    Eof,
}

/// Whether `c` is the first unit of the separator `sep`.
fn starts(c: Option<u32>, sep: &[u32]) -> bool {
    sep.first().is_some_and(|&s| c == Some(s))
}

/// Take the separator `sep`, whose first unit is next: whether the input completes it (the
/// units that match are taken, the first that does not is not).
fn take_sep<C: Source + ?Sized>(r: &mut C, f: &mut Field, sep: &[u32]) -> bool {
    for &s in sep {
        if f.peek(r) != Some(s) {
            return false;
        }
        f.bump(r);
    }
    true
}

// ------------------------------------------------------------------------------ the fields

/// The value an integer conversion stores in a `size`-byte object (its low bytes): signed out
/// of range is the nearest bound; unsigned clamps the magnitude, then a `-` negates modulo 2^N
/// (D-12.6).
fn int_value(neg: bool, mag: u64, over: bool, size: usize, signed: bool) -> u64 {
    let bits = u32::try_from(size.saturating_mul(8)).unwrap_or(64).clamp(8, 64);
    let umax = u64::MAX.wrapping_shr(64u32.saturating_sub(bits));
    if signed {
        let max = umax.wrapping_shr(1);
        let min_mag = max.saturating_add(1);
        if !neg {
            if over || mag > max { max } else { mag }
        } else if over || mag > min_mag {
            min_mag.wrapping_neg()
        } else {
            mag.wrapping_neg()
        }
    } else if over || mag > umax {
        umax
    } else if neg {
        mag.wrapping_neg() & umax
    } else {
        mag
    }
}

/// A floating field of at most `width` units: its extent is decided here (a field that is only
/// the start of a number is consumed and fails, spec §12.7), and `r` keeps its text normalised
/// to the ASCII `strtod` reads (`.` for the radix, no separators). `group` is accepted after a
/// digit of a decimal integer part.
fn float_field<S: Src + ?Sized>(r: &mut S, width: usize, group: &[u32], radix: &[u32]) -> Result<Got<()>> {
    let mut f = Field(width);
    let mut c = f.peek(r);
    if c.is_none() {
        return Ok(Got::Eof);
    }
    if is(c, b'-') || is(c, b'+') {
        r.keep(if is(c, b'-') { b'-' } else { b'+' })?;
        f.bump(r);
        c = f.peek(r);
    }
    match lower(c) {
        b'i' => return word(r, &mut f, b"infinity", &[3, 8]),
        b'n' => return word(r, &mut f, b"nan", &[3]),
        _ => {}
    }
    let mut base = 10;
    let mut digits = 0usize;
    if is(c, b'0') {
        r.keep(b'0')?;
        digits = 1;
        f.bump(r);
        c = f.peek(r);
        if lower(c) == b'x' {
            // `0x` starts a hexadecimal number; the `0` is not one of its digits.
            base = 16;
            digits = 0;
            r.keep(b'x')?;
            f.bump(r);
            c = f.peek(r);
        }
    }
    loop {
        if let Some(d) = digit(c, base) {
            r.keep(hex_char(d))?;
            digits = digits.saturating_add(1);
            f.bump(r);
            c = f.peek(r);
        } else if base == 10 && digits > 0 && starts(c, group) && !starts(c, radix) {
            if !take_sep(r, &mut f, group) {
                return Ok(Got::Mismatch);
            }
            c = f.peek(r);
        } else {
            break;
        }
    }
    if starts(c, radix) {
        if !take_sep(r, &mut f, radix) {
            return Ok(Got::Mismatch);
        }
        r.keep(b'.')?;
        c = f.peek(r);
        while let Some(d) = digit(c, base) {
            r.keep(hex_char(d))?;
            digits = digits.saturating_add(1);
            f.bump(r);
            c = f.peek(r);
        }
    }
    if digits == 0 {
        return Ok(Got::Mismatch);
    }
    let mark = if base == 16 { b'p' } else { b'e' };
    if lower(c) == mark {
        r.keep(mark)?;
        f.bump(r);
        c = f.peek(r);
        if is(c, b'-') || is(c, b'+') {
            r.keep(if is(c, b'-') { b'-' } else { b'+' })?;
            f.bump(r);
            c = f.peek(r);
        }
        let mut exp = 0usize;
        while let Some(d) = digit(c, 10) {
            r.keep(hex_char(d))?;
            exp = exp.saturating_add(1);
            f.bump(r);
            c = f.peek(r);
        }
        if exp == 0 {
            return Ok(Got::Mismatch);
        }
    }
    Ok(Got::Done(()))
}

/// The ASCII digit for `d` (below 16).
fn hex_char(d: u32) -> u8 {
    char::from_digit(d, 16).and_then(|ch| u8::try_from(u32::from(ch)).ok()).unwrap_or(b'0')
}

/// `inf`/`infinity` or `nan` (case-insensitive) from the next unit on: the longest prefix of
/// `word` the input gives, complete when its length is one of `complete`.
fn word<S: Src + ?Sized>(r: &mut S, f: &mut Field, word: &[u8], complete: &[usize]) -> Result<Got<()>> {
    let mut n = 0usize;
    while let Some(&w) = word.get(n) {
        if lower(f.peek(r)) != w {
            break;
        }
        f.bump(r);
        n = n.saturating_add(1);
    }
    if !complete.contains(&n) {
        return Ok(Got::Mismatch);
    }
    for &b in word.get(..3).unwrap_or(word) {
        r.keep(b)?;
    }
    Ok(Got::Done(()))
}

/// Which units a text field takes.
enum Accept {
    /// `%c`: any.
    Any,
    /// `%s`: up to white space.
    NotSpace,
    /// `%[`: the set's members.
    Set(ScanSet),
}

/// Where converted text goes.
#[derive(Clone, Copy)]
enum Dest {
    /// Suppressed: nowhere.
    Discard,
    /// The caller's object at this address.
    At(usize),
    /// `%m`: a new allocation, its address stored in the pointer at this address.
    Alloc(usize),
}

/// Units buffered before a store to the caller's object.
const CHUNK: usize = 1024;

/// A text field converted to its destination's units: bytes for `%s`/`%c`/`%[` (wide input is
/// encoded), wide characters for `%ls`/`%lc`/`%l[` (byte input is decoded).
struct Out {
    dest: Dest,
    from_wide: bool,
    to_wide: bool,
    enc: Encoding,
    /// Bytes of a character not yet complete (byte input to a wide destination).
    state: MbState,
    bytes: TryVec<u8>,
    wides: TryVec<u32>,
    /// Bytes already stored at an [`Dest::At`] object.
    stored: usize,
}

/// What one input unit was to a text field.
enum Fed {
    /// It completed a character (what the width counts).
    Char,
    /// It began or continued a multibyte character.
    Partial,
    /// An invalid sequence, or a character the encoding cannot represent.
    Bad,
}

impl Out {
    fn new(dest: Dest, from_wide: bool, to_wide: bool, enc: Encoding) -> Out {
        Out { dest, from_wide, to_wide, enc, state: MbState::INITIAL, bytes: TryVec::new(), wides: TryVec::new(), stored: 0 }
    }

    fn feed(&mut self, sink: &mut dyn Sink, u: u32) -> Result<Fed> {
        match (self.from_wide, self.to_wide) {
            (false, false) | (true, true) => self.put(sink, u)?,
            (false, true) => match text::decode(&mut self.state, &[byte(Some(u)).unwrap_or(0)], self.enc) {
                Decoded::Char(c, _) | Decoded::Continuation(c) => self.put(sink, c)?,
                Decoded::Null => self.put(sink, 0)?,
                Decoded::Incomplete => return Ok(Fed::Partial),
                Decoded::Invalid => return Ok(Fed::Bad),
            },
            (true, false) => {
                let mut buf = [0u8; text::MAX_ENCODED];
                let Some(n) = text::encode(u, self.enc, &mut buf) else { return Ok(Fed::Bad) };
                for &b in buf.get(..n).unwrap_or(&[]) {
                    self.put(sink, u32::from(b))?;
                }
            }
        }
        Ok(Fed::Char)
    }

    /// A character is incomplete.
    fn pending(&self) -> bool {
        !self.state.is_initial()
    }

    fn put(&mut self, sink: &mut dyn Sink, u: u32) -> Result<()> {
        match self.dest {
            Dest::Discard => return Ok(()),
            Dest::At(_) | Dest::Alloc(_) if self.to_wide => self.wides.push(u)?,
            Dest::At(_) | Dest::Alloc(_) => self.bytes.push(byte(Some(u)).unwrap_or(0))?,
        }
        if matches!(self.dest, Dest::At(_)) && self.bytes.len().saturating_add(self.wides.len()) >= CHUNK {
            self.flush(sink);
        }
        Ok(())
    }

    /// A run of bytes for a byte destination from byte input (each a character): stored at
    /// once, with no copy of its own for a caller's object (D-12.37).
    fn put_bytes(&mut self, sink: &mut dyn Sink, data: &[u8]) -> Result<()> {
        match self.dest {
            Dest::Discard => {}
            Dest::Alloc(_) => self.bytes.extend_from_slice(data)?,
            Dest::At(addr) => {
                self.flush(sink);
                sink.bytes(addr.wrapping_add(self.stored), data);
                self.stored = self.stored.saturating_add(data.len());
            }
        }
        Ok(())
    }

    /// Store what is buffered at the caller's object, after what was stored before.
    fn flush(&mut self, sink: &mut dyn Sink) {
        let Dest::At(addr) = self.dest else { return };
        let at = addr.wrapping_add(self.stored);
        if self.to_wide {
            if !self.wides.is_empty() {
                sink.wide(at, &self.wides);
                self.stored = self.stored.saturating_add(self.wides.len().saturating_mul(4));
                self.wides.clear();
            }
        } else if !self.bytes.is_empty() {
            sink.bytes(at, &self.bytes);
            self.stored = self.stored.saturating_add(self.bytes.len());
            self.bytes.clear();
        }
    }

    /// The field is complete: terminate it (`%s`, `%[`) and store it.
    fn finish(&mut self, sink: &mut dyn Sink, terminate: bool) -> Result<()> {
        if terminate {
            match self.dest {
                // Straight after what is stored: no buffer of its own (D-12.37).
                Dest::At(addr) if !self.to_wide && self.bytes.is_empty() => {
                    sink.bytes(addr.wrapping_add(self.stored), &[0]);
                    self.stored = self.stored.saturating_add(1);
                }
                _ => self.put(sink, 0)?,
            }
        }
        match self.dest {
            Dest::Discard => Ok(()),
            Dest::At(_) => {
                self.flush(sink);
                Ok(())
            }
            Dest::Alloc(addr) if self.to_wide => sink.alloc_wide(addr, &self.wides),
            Dest::Alloc(addr) => sink.alloc_bytes(addr, &self.bytes),
        }
    }

    /// The conversion failed: what was converted stays stored (no terminator); `%m` stores NULL.
    fn fail(&mut self, sink: &mut dyn Sink) {
        match self.dest {
            Dest::Discard => {}
            Dest::At(_) => self.flush(sink),
            Dest::Alloc(addr) => sink.null(addr),
        }
    }
}

/// How a text field ended.
enum TextEnd {
    Done,
    Mismatch,
    Eof,
    /// An encoding error (`EILSEQ`).
    Bad,
}

/// A text field of at most `width` characters into `out`.
fn read_text<'s, F: FmtUnit, I: Input<'s, Unit = F> + ?Sized>(r: &mut Reader<'_, 's, F, I>, fmt: &[F], accept: &Accept, width: usize, out: &mut Out, sink: &mut dyn Sink) -> Result<TextEnd> {
    let mut left = width;
    let mut any = false;
    let mut eof = false;
    // Byte input to a byte destination: each unit is a character, stored as it is, so the run
    // of members in what the input lent is found and stored at once (D-12.37).
    let runs = !F::WIDE && !out.to_wide;
    while left > 0 {
        let Some(u) = r.peek() else {
            eof = true;
            break;
        };
        if runs
            && let Some(lent) = F::narrow(r.rest()) {
                let lent = lent.get(..left).unwrap_or(lent);
                let n = match accept {
                    Accept::Any => lent.len(),
                    Accept::NotSpace => lent.iter().position(|&b| r.space(u32::from(b))).unwrap_or(lent.len()),
                    Accept::Set(set) => lent.iter().position(|&b| !set.contains(fmt, u32::from(b))).unwrap_or(lent.len()),
                };
                if n > 0 {
                    out.put_bytes(sink, lent.get(..n).unwrap_or(&[]))?;
                    r.advance(n);
                    left = left.saturating_sub(n);
                    any = true;
                    continue;
                }
            }
        let member = match accept {
            Accept::Any => true,
            Accept::NotSpace => !r.space(u),
            Accept::Set(set) => set.contains(fmt, u),
        };
        if !member {
            break;
        }
        r.bump();
        any = true;
        match out.feed(sink, u)? {
            Fed::Char => left = left.saturating_sub(1),
            Fed::Partial => {}
            Fed::Bad => return Ok(TextEnd::Bad),
        }
    }
    Ok(match (any, eof) {
        (false, true) => TextEnd::Eof,
        (false, false) => TextEnd::Mismatch,
        (true, _) if out.pending() => TextEnd::Bad,
        (true, _) => TextEnd::Done,
    })
}

// ------------------------------------------------------------------------------- the scan

/// `LC_NUMERIC` word items of a wide locale (`<langinfo.h>` order):
/// `_NL_NUMERIC_DECIMAL_POINT_WC` and `_NL_NUMERIC_THOUSANDS_SEP_WC`.
const WIDE_RADIX: usize = 3;
const WIDE_THOUSANDS: usize = 4;

/// A numeric item of the locale in the input's units: `narrow` as bytes, or the wide word item
/// `wide_item` as one wide character. Empty when there is none.
fn numeric(loc: &Locale, wide: bool, narrow: &[u8], wide_item: usize) -> InlineVec<u32, 16> {
    let mut v = InlineVec::default();
    if wide {
        // The record's wide items: the radix's word, else the separator's.
        let (radix, thousands) = loc.wide_numeric_words();
        let w = if wide_item == WIDE_RADIX { radix } else { thousands };
        if w != 0 && v.push(w).is_err() {
            return InlineVec::default();
        }
    } else {
        for &b in narrow {
            if v.push(u32::from(b)).is_err() {
                return InlineVec::default();
            }
        }
    }
    v
}

/// How the walk over the format stopped.
#[derive(PartialEq, Eq)]
enum Stop {
    /// The end of the format.
    Done,
    /// A matching failure (or an invalid specification, or an encoding error).
    Mismatch,
    /// Stream reached EOF or I/O error before any conversion completed.
    InputFailure,
}

/// The scan's counts.
struct Run {
    /// Assignments made.
    assigned: usize,
    /// A conversion completed (suppressed ones included; `%n` is none).
    converted: bool,
    /// Sequential arguments used.
    seq: usize,
    /// Exceptions the float conversions signalled.
    signals: Signals,
    /// A floating conversion's result was out of range.
    range: bool,
}

impl Run {
    /// The destination address of a conversion: its positional argument, or the next one.
    fn arg(&mut self, sink: &mut dyn Sink, pos: Option<usize>) -> usize {
        let n = match pos {
            Some(n) => n,
            None => {
                self.seq = self.seq.saturating_add(1);
                self.seq
            }
        };
        sink.pointer(n)
    }

    fn done(&mut self, assigned: bool) {
        self.converted = true;
        if assigned {
            self.assigned = self.assigned.saturating_add(1);
        }
    }
}

/// Run `fmt` over `input`, storing through `sink` (spec §12.7). `Err` only when memory for a
/// field cannot be had (`ENOMEM`). The input is told what the scan took, whatever the outcome.
pub fn scan<'s, F: FmtUnit, I: Input<'s, Unit = F> + ?Sized>(fmt: &[F], input: &mut I, sink: &mut dyn Sink, ctx: Ctx<'_>) -> Result<Scanned> {
    let mut r = Reader { input, loc: ctx.loc, wide: F::WIDE, win: &[], pos: 0, len: 0, held: None, last: false, done: 0, ended: false, error: None };
    let mut run = Run { assigned: 0, converted: false, seq: 0, signals: Signals::default(), range: false };
    let stop = directives(fmt, &mut r, sink, &ctx, &mut run);
    r.input.finish(r.pos);
    let stop = stop?;
    let outcome = if stop == Stop::InputFailure && !run.converted { Outcome::InputFailure } else { Outcome::Assigned(run.assigned) };
    Ok(Scanned { outcome, error: r.error, signals: run.signals, range: run.range })
}

/// Execute the format's directives in order.
fn directives<'s, F: FmtUnit, I: Input<'s, Unit = F> + ?Sized>(fmt: &[F], r: &mut Reader<'_, 's, F, I>, sink: &mut dyn Sink, ctx: &Ctx<'_>, run: &mut Run) -> Result<Stop> {
    let mut i = 0usize;
    while let Some(u) = at(fmt, i) {
        if is_space(u, F::WIDE, ctx.loc) {
            while at(fmt, i).is_some_and(|u| is_space(u, F::WIDE, ctx.loc)) {
                i = i.saturating_add(1);
            }
            r.skip_space();
            continue;
        }
        i = i.saturating_add(1);
        if u != u32::from(b'%') {
            match r.peek() {
                Some(c) if c == u => {
                    r.bump();
                    continue;
                }
                Some(_) => return Ok(Stop::Mismatch),
                None => return Ok(Stop::InputFailure),
            }
        }
        let Some((s, next)) = spec(fmt, i, ctx.set) else { return Ok(Stop::Mismatch) };
        i = next;
        if let Some(stop) = convert(fmt, &s, r, sink, ctx, run)? {
            return Ok(stop);
        }
    }
    Ok(Stop::Done)
}

/// Execute one conversion; `Some` when the scan stops.
fn convert<'s, F: FmtUnit, I: Input<'s, Unit = F> + ?Sized>(fmt: &[F], s: &Spec, r: &mut Reader<'_, 's, F, I>, sink: &mut dyn Sink, ctx: &Ctx<'_>, run: &mut Run) -> Result<Option<Stop>> {
    let width = s.width.unwrap_or(usize::MAX);
    match s.conv {
        Conv::Percent => {
            if !r.skip_space() {
                return Ok(Some(Stop::InputFailure));
            }
            if is(r.peek(), b'%') {
                r.bump();
                return Ok(None);
            }
            Ok(Some(Stop::Mismatch))
        }
        Conv::Count => {
            if !s.skip {
                let addr = run.arg(sink, s.arg);
                sink.int(addr, s.len.int_size(), u64::try_from(r.used()).unwrap_or(u64::MAX));
            }
            Ok(None)
        }
        Conv::Int { base, signed, bin } => {
            if !r.skip_space() {
                return Ok(Some(Stop::InputFailure));
            }
            if width == 0 {
                return Ok(Some(Stop::InputFailure));
            }
            let group = if s.group { numeric(ctx.loc, F::WIDE, ctx.loc.thousands_sep(), WIDE_THOUSANDS) } else { InlineVec::default() };
            // The integer machine `strtol` reads with (D-12.37).
            let t = if width == usize::MAX { read_integer(r, base, bin, group.as_slice()) } else { read_integer(&mut Limited { c: r, left: width }, base, bin, group.as_slice()) };
            let Some(t) = t else { return Ok(Some(Stop::Mismatch)) };
            if t.digits == 0 {
                return Ok(Some(Stop::Mismatch));
            }
            if !s.skip {
                let size = s.len.int_size();
                let addr = run.arg(sink, s.arg);
                sink.int(addr, size, int_value(t.neg, t.mag, t.over, size, signed));
            }
            run.done(!s.skip);
            Ok(None)
        }
        Conv::Float => {
            if !r.skip_space() {
                return Ok(Some(Stop::InputFailure));
            }
            float_conv(s, width, r, sink, ctx, run)
        }
        Conv::Chars | Conv::Str | Conv::Set { .. } => text_conv(fmt, s, r, sink, ctx, run),
    }
}

/// A floating conversion. Its field is scanned where the input lent it and parsed there by the
/// float core (D-8.13) when it ends inside what was lent; it is copied only when it does not
/// (it straddles a refill), when the input is wide, or for the `'` flag (D-12.37).
fn float_conv<'s, F: FmtUnit, I: Input<'s, Unit = F> + ?Sized>(s: &Spec, width: usize, r: &mut Reader<'_, 's, F, I>, sink: &mut dyn Sink, ctx: &Ctx<'_>, run: &mut Run) -> Result<Option<Stop>> {
    let mut radix = numeric(ctx.loc, F::WIDE, ctx.loc.decimal_point(), WIDE_RADIX);
    if radix.is_empty() && radix.push(u32::from(b'.')).is_err() {
        return Ok(Some(Stop::Mismatch));
    }
    let (format, size) = s.len.float();
    let copied: TryVec<u8>;
    let parsed = match F::narrow(r.rest()).filter(|_| !s.group) {
        Some(lent) => {
            let mut src = InPlace { s: lent, i: 0, short: false };
            let got = float_field(&mut src, width, &[], radix.as_slice())?;
            if src.short && !r.last {
                None
            } else {
                r.advance(src.i);
                match got {
                    Got::Eof => return Ok(Some(Stop::InputFailure)),
                    Got::Mismatch => return Ok(Some(Stop::Mismatch)),
                    Got::Done(()) => {
                        let text = lent.get(..src.i).unwrap_or(&[]);
                        let dot = ctx.loc.decimal_point();
                        let dot = if dot.is_empty() { b".".as_slice() } else { dot };
                        Some((parse_float_bits(text, dot, format, ctx.rounding, Dialect::C99), text.len()))
                    }
                }
            }
        }
        None => None,
    };
    let (parsed, len) = match parsed {
        Some(p) => p,
        None => {
            let group = if s.group { numeric(ctx.loc, F::WIDE, ctx.loc.thousands_sep(), WIDE_THOUSANDS) } else { InlineVec::default() };
            let mut src = Copied { r, text: TryVec::new() };
            match float_field(&mut src, width, group.as_slice(), radix.as_slice())? {
                Got::Eof => return Ok(Some(Stop::InputFailure)),
                Got::Mismatch => return Ok(Some(Stop::Mismatch)),
                Got::Done(()) => {}
            }
            copied = src.text;
            (parse_float_bits(copied.as_slice(), b".".as_slice(), format, ctx.rounding, Dialect::C99), copied.len())
        }
    };
    if parsed.used != len {
        return Ok(Some(Stop::Mismatch));
    }
    run.signals = run.signals.or(parsed.signals());
    // A result out of range (overflow, or a tiny inexact result) is reported as strtod
    // reports it, suppressed conversions included (D-12.26).
    run.range |= parsed.range != FloatRange::Ok;
    if !s.skip {
        let bits = parsed.bits.to_le_bytes();
        let addr = run.arg(sink, s.arg);
        sink.bytes(addr, bits.get(..size).unwrap_or(&[]));
    }
    run.done(!s.skip);
    Ok(None)
}

/// `%c`, `%s`, `%[` and their wide and allocating forms.
fn text_conv<'s, F: FmtUnit, I: Input<'s, Unit = F> + ?Sized>(fmt: &[F], s: &Spec, r: &mut Reader<'_, 's, F, I>, sink: &mut dyn Sink, ctx: &Ctx<'_>, run: &mut Run) -> Result<Option<Stop>> {
    let (accept, terminate, width) = match s.conv {
        Conv::Set { neg, start, end } => (Accept::Set(ScanSet::new(fmt, neg, start, end)), true, s.width.unwrap_or(usize::MAX)),
        Conv::Str => (Accept::NotSpace, true, s.width.unwrap_or(usize::MAX)),
        _ => (Accept::Any, false, s.width.unwrap_or(1)),
    };
    let dest = match (s.skip, s.alloc) {
        (true, _) => Dest::Discard,
        (false, true) => Dest::Alloc(run.arg(sink, s.arg)),
        (false, false) => Dest::At(run.arg(sink, s.arg)),
    };
    let mut out = Out::new(dest, F::WIDE, s.wide, ctx.enc);
    if matches!(s.conv, Conv::Str) && !r.skip_space() {
        out.fail(sink);
        return Ok(Some(Stop::InputFailure));
    }
    match read_text(r, fmt, &accept, width, &mut out, sink)? {
        TextEnd::Done => {
            out.finish(sink, terminate)?;
            run.done(!s.skip);
            Ok(None)
        }
        TextEnd::Mismatch => {
            out.fail(sink);
            Ok(Some(Stop::Mismatch))
        }
        TextEnd::Eof => {
            out.fail(sink);
            Ok(Some(Stop::InputFailure))
        }
        TextEnd::Bad => {
            out.fail(sink);
            r.error = r.error.or(Some(Errno::EILSEQ));
            Ok(Some(Stop::Mismatch))
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::as_conversions, clippy::arithmetic_side_effects)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    /// A string lent in chunks of `chunk` units, the last one marked as the end, or, with
    /// `one`, one unit at a time (a wide stream's way).
    struct Str<'a> {
        s: &'a [u8],
        pos: usize,
        chunk: usize,
        one: bool,
    }

    impl<'a> Input<'a> for Str<'a> {
        type Unit = u8;
        fn lend(&mut self, used: usize) -> Result<Lent<'a, u8>> {
            self.pos += used;
            let rest = &self.s[self.pos..];
            if rest.is_empty() {
                return Ok(Lent::End);
            }
            if self.one {
                return Ok(Lent::One(rest[0]));
            }
            let n = rest.len().min(self.chunk);
            Ok(Lent::Units(&rest[..n], n == rest.len()))
        }
        fn finish(&mut self, used: usize) {
            self.pos += used;
        }
    }

    /// Arguments are slots of 16 bytes; pointer `n` is `n * 16`.
    #[derive(Default)]
    struct Slots(Vec<(usize, Vec<u8>)>);

    impl Sink for Slots {
        fn pointer(&mut self, n: usize) -> usize {
            n * 16
        }
        fn int(&mut self, addr: usize, size: usize, value: u64) {
            self.0.push((addr, value.to_le_bytes()[..size].to_vec()));
        }
        fn bytes(&mut self, addr: usize, data: &[u8]) {
            // A text stored in pieces is one store of its bytes.
            if let Some((at, v)) = self.0.last_mut()
                && *at + v.len() == addr && !v.is_empty() {
                    v.extend_from_slice(data);
                    return;
                }
            self.0.push((addr, data.to_vec()));
        }
        fn wide(&mut self, addr: usize, data: &[u32]) {
            self.0.push((addr, data.iter().flat_map(|w| w.to_le_bytes()).collect()));
        }
        fn alloc_bytes(&mut self, addr: usize, data: &[u8]) -> Result<()> {
            self.bytes(addr + 1, data);
            Ok(())
        }
        fn alloc_wide(&mut self, addr: usize, data: &[u32]) -> Result<()> {
            self.wide(addr + 1, data);
            Ok(())
        }
        fn null(&mut self, addr: usize) {
            self.0.push((addr + 2, Vec::new()));
        }
    }

    /// The scan of `input` lent whole, in chunks of 1, 2 and 3 units (fields straddle refills)
    /// and one unit at a time: the same outcome, units taken and stores every way.
    fn run(set: Set, input: &str, fmt: &str) -> (Outcome, usize, Vec<(usize, Vec<u8>)>) {
        let ctx = Ctx { loc: &Locale::C, enc: Encoding::Ascii, rounding: Rounding::Nearest, set };
        let mut first = None;
        for (chunk, one) in [(usize::MAX, false), (1, false), (2, false), (3, false), (1, true)] {
            let mut inp = Str { s: input.as_bytes(), pos: 0, chunk, one };
            let mut sink = Slots::default();
            let r = scan(fmt.as_bytes(), &mut inp, &mut sink, ctx).unwrap();
            let got = (r.outcome, inp.pos, sink.0);
            match &first {
                None => first = Some(got),
                Some(f) => assert_eq!(*f, got, "{input:?} {fmt:?} lent in chunks of {chunk} (one {one})"),
            }
        }
        first.unwrap()
    }

    #[test]
    fn integers_follow_strtol_with_one_unit_of_pushback() {
        assert_eq!(run(Set::C99, "  12abc", "%d"), (Outcome::Assigned(1), 4, vec![(16, vec![12, 0, 0, 0])]));
        assert_eq!(run(Set::C99, "0xg", "%x"), (Outcome::Assigned(1), 2, vec![(16, vec![0, 0, 0, 0])]));
        assert_eq!(run(Set::C99, "0b101", "%i").1, 1);
        assert_eq!(run(Set::C23, "0b101", "%i").2, vec![(16, vec![5, 0, 0, 0])]);
        assert_eq!(run(Set::C99, "-", "%d"), (Outcome::Assigned(0), 1, vec![]));
        assert_eq!(run(Set::C99, "", "%d").0, Outcome::InputFailure);
        assert_eq!(run(Set::C99, "300", "%hhd").2, vec![(16, vec![0x7f])]);
        assert_eq!(run(Set::C99, "-1", "%u").2, vec![(16, vec![0xff; 4])]);
    }

    #[test]
    fn partial_numbers_are_consumed_and_fail() {
        assert_eq!(run(Set::C99, "1e+x", "%lf"), (Outcome::Assigned(0), 3, vec![]));
        assert_eq!(run(Set::C99, "infin", "%f"), (Outcome::Assigned(0), 5, vec![]));
        assert_eq!(run(Set::C99, "1.5", "%lf").2, vec![(16, 1.5f64.to_le_bytes().to_vec())]);
        assert_eq!(run(Set::C99, "0x1p3", "%f").2, vec![(16, 8.0f32.to_le_bytes().to_vec())]);
    }

    #[test]
    fn text_sets_allocation_and_counts() {
        assert_eq!(run(Set::C99, "abc-", "%[c-a]").2, vec![(16, b"a\0".to_vec())]);
        assert_eq!(run(Set::C99, "x", "%3c"), (Outcome::Assigned(1), 1, vec![(16, b"x".to_vec())]));
        // A run of members is cut at the field width; the rest is the next field's.
        assert_eq!(run(Set::C99, "abcd=e", "%2s%[^=]%n").2, vec![(16, b"ab\0".to_vec()), (32, b"cd\0".to_vec()), (48, vec![4, 0, 0, 0])]);
        assert_eq!(run(Set::C99, "12.513", "%4lf%d").2, vec![(16, 12.5f64.to_le_bytes().to_vec()), (32, vec![13, 0, 0, 0])]);
        assert_eq!(run(Set::Gnu, "abc", "%as %ms").2, vec![(17, b"abc\0".to_vec()), (34, vec![])]);
        assert_eq!(run(Set::C99, "1 2", "%d %n%d").2, vec![(16, vec![1, 0, 0, 0]), (32, vec![2, 0, 0, 0]), (48, vec![2, 0, 0, 0])]);
        assert_eq!(run(Set::C99, "4 9", "%2$d %1$d").2, vec![(32, vec![4, 0, 0, 0]), (16, vec![9, 0, 0, 0])]);
        assert_eq!(run(Set::C99, "", "%hhn %d").0, Outcome::InputFailure);
        assert_eq!(run(Set::C99, "5", "%*d %d").0, Outcome::Assigned(0));
    }
}
