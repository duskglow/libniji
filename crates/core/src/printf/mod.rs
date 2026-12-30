//! Formatted output (spec §12.6; D-12.4, D-12.5, D-12.12): the `printf` format language and the
//! rendering of typed arguments, for byte output (`printf`) and wide output (`wprintf`).
//!
//! A format is [`parse`]d into literal runs and conversion [`Conv`]s, each conversion naming the
//! index of the argument it formats (and of its `*` width and precision), so that positional
//! (`%2$d`) and sequential formats are one model; [`Parsed::classes`] says how each argument is
//! read from a `va_list`. [`render`] formats the arguments into an [`Out`], whose unit is a byte
//! or a wide character: every conversion's body is produced in the output's units and then
//! padded, so width and precision count what the destination counts.
//!
//! Registered conversions (D-12.8) enter through two hooks: a [`Registry`] while parsing (the
//! modifiers, and the arguments a registered letter takes) and [`Env::custom`] while
//! rendering (the handler's output, which is the whole field).

#![allow(clippy::arithmetic_side_effects, clippy::too_many_lines)] // counts and offsets within the format and the body buffers

use crate::error::{Errno, Result};
use crate::mem::{InlineVec, TryVec};
use crate::num::float::Rounding;
use crate::num::format::Sink;

mod parse;
mod plan;
mod render;
mod simple;
mod walk;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod simple_tests;

pub use parse::{parse, parse_from, parse_into};
pub use plan::{PairS, PlanCache, Planned, SimpleFormat, SingleConv, simple, simple_into, simple_into_with};
pub use render::{FloatText, float_text, render, render_from};
pub use simple::{INT_FIELD, LoneInt, render_simple};
pub use walk::{ByIndex, InOrder, Skim, Source, VaArgs, skim, walk};

use plan::{NO_PREC, SimpleConv, simple_conv_spec};
use render::{conv_piece, int_bits, signed, unsigned};

/// Conversion flags.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Flags {
    /// `-`: left-justify.
    pub left: bool,
    /// `+`: always a sign.
    pub plus: bool,
    /// ` `: a space for a positive sign.
    pub space: bool,
    /// `#`: the alternate form.
    pub alt: bool,
    /// `0`: pad with zeros.
    pub zero: bool,
    /// `'`: group digits by the locale.
    pub group: bool,
    /// `I`: the locale's digits.
    pub i18n: bool,
}

/// `INT_MAX`, the largest width or precision a call may use.
const INT_MAX: usize = 0x7fff_ffff;

/// A field width or precision.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Count {
    /// Not given.
    #[default]
    None,
    /// Given in the format.
    Fixed(usize),
    /// From the argument with this index (`*`, `*m$`).
    Arg(usize),
}

/// A length modifier.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Len {
    /// None: `int`, `double`.
    #[default]
    None,
    /// `hh`.
    Char,
    /// `h`.
    Short,
    /// `l`.
    Long,
    /// `ll`.
    LongLong,
    /// `L`, `q`: `long double` (and `long long` for integer conversions).
    LongDouble,
    /// `j`.
    Max,
    /// `z`, `Z`.
    Size,
    /// `t`.
    Ptrdiff,
    /// `wN` (C23): an `N`-bit integer.
    Bits(u16),
    /// `wfN` (C23): the fastest type of at least `N` bits.
    Fast(u16),
}

/// One conversion specification.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Conv {
    /// The flags.
    pub flags: Flags,
    /// The field width.
    pub width: Count,
    /// The precision.
    pub prec: Count,
    /// The length modifier.
    pub len: Len,
    /// The bit of the registered modifier written before the length, 0 for none (D-12.8).
    pub user: u16,
    /// The conversion character.
    pub letter: u32,
    /// The index of the first argument it formats.
    pub arg: usize,
    /// How many arguments it formats, from `arg` on: 1, none for `%m`, or what a registered
    /// conversion's argument function asked for.
    pub nargs: usize,
    /// The letter has a registered handler (D-12.8).
    pub custom: bool,
    /// Where the specification starts in the format (its `%`) and ends (after the letter).
    pub span: (usize, usize),
}

/// A piece of a format.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Piece {
    /// Literal text: a range of the format.
    Text(usize, usize),
    /// A conversion.
    Conv(Conv),
    /// A specification that is not a conversion: copied as it is (a range of the format).
    Bad(usize, usize),
    /// The format ends inside a specification: rendering fails with `EINVAL` here, after the
    /// text before it.
    #[default]
    Truncated,
}

/// How an argument is read from a `va_list`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Class {
    /// An integer or a pointer (a general-purpose register slot). Arguments a format names but
    /// never uses are read as this.
    #[default]
    Int,
    /// A `double`.
    Double,
    /// Extended 80-bit x87 floating-point argument slot (`%L*`).
    LongDouble,
    /// A type added with `register_printf_type` (D-12.8): read by its own function into an
    /// object of `size` bytes.
    User {
        /// The type's number.
        ty: u32,
        /// The object's size, from the conversion's argument function.
        size: usize,
    },
}

/// The pieces and argument classes a format keeps inline (most formats have fewer; a bounded
/// parse stops at the room, see [`Parsed::more`]).
pub const INLINE_PIECES: usize = 16;

/// The bytes of a converted number or a short text kept inline while it is built.
const INLINE_TEXT: usize = 128;

/// The units of one formatted field kept inline (a longer field is produced again, straight to
/// the output).
const INLINE_FIELD: usize = 256;

/// A number's text while it is built.
type Text = InlineVec<u8, INLINE_TEXT>;

/// The text of `%m` (an error description; they fit inline).
pub type ErrorText = InlineVec<u8, INLINE_TEXT>;

/// Where a conversion's units go while its field is built: a [`Field`] (kept inline, counted
/// past its room), a [`Stream`] straight to the output, or a [`TryVec`].
pub trait Units<U> {
    /// Append `s`.
    fn extend_from_slice(&mut self, s: &[U]) -> Result<()>;
    /// Append one unit.
    fn push(&mut self, u: U) -> Result<()> {
        self.extend_from_slice(&[u])
    }
}

impl<U: Copy> Units<U> for TryVec<U> {
    fn extend_from_slice(&mut self, s: &[U]) -> Result<()> {
        TryVec::extend_from_slice(self, s)
    }
}

/// A formatted field before padding: its first [`INLINE_FIELD`] units, inline. It never
/// allocates: past its room it only counts; [`render`] writes such a field
/// straight to the output as it is made when its width is within the room ([`Building`]),
/// and otherwise a second time ([`Stream`]).
#[derive(Debug)]
pub struct Field<U> {
    inline: [U; INLINE_FIELD],
    /// Units kept (all of them while `kept == total`).
    kept: usize,
    /// Units appended.
    total: usize,
}

impl<U: Copy + Default> Field<U> {
    /// An empty field.
    #[inline(always)]
    pub fn new() -> Self {
        Field { inline: [U::default(); INLINE_FIELD], kept: 0, total: 0 }
    }

    /// Remove every unit.
    pub fn clear(&mut self) {
        self.kept = 0;
        self.total = 0;
    }

    /// The units appended (kept or not).
    pub fn len(&self) -> usize {
        self.total
    }

    /// Whether nothing was appended.
    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    /// Whether every unit appended is kept.
    pub fn complete(&self) -> bool {
        self.kept == self.total
    }

    /// The units kept.
    pub fn as_slice(&self) -> &[U] {
        self.inline.get(..self.kept).unwrap_or(&[])
    }
}

impl<U: Copy + Default> Default for Field<U> {
    fn default() -> Self {
        Self::new()
    }
}

impl<U: Copy + Default> core::ops::Deref for Field<U> {
    type Target = [U];
    fn deref(&self) -> &[U] {
        self.as_slice()
    }
}

impl<U: Copy> Units<U> for Field<U> {
    #[inline]
    fn extend_from_slice(&mut self, s: &[U]) -> Result<()> {
        if self.kept == self.total
            && let Some(dst) = self.kept.checked_add(s.len()).and_then(|end| self.inline.get_mut(self.kept..end)) {
                crate::mem::copy_inline(dst, s);
                self.kept = self.kept.wrapping_add(s.len());
                self.total = self.kept;
                return Ok(());
            }
        // Past the room: counted only (the kept units stop at the last whole piece).
        self.total = self.total.saturating_add(s.len());
        Ok(())
    }
}

/// A [`Field`] while [`render_from`] builds a conversion into it. Past the field's room, a
/// conversion whose width is within that room gets no padding (its text is longer than the
/// width), so the kept units and the rest go straight to `out` in this one pass (`spilled`,
/// the units counted in the field's total); a wider one is only counted, as [`Field`] does,
/// and produced again ([`long_field`]).
struct Building<'a, U: Unit, O: Out<U>> {
    body: &'a mut Field<U>,
    out: &'a mut O,
    width: usize,
    spilled: bool,
}

impl<U: Unit, O: Out<U>> Building<'_, U, O> {
    /// A piece past the field's room.
    #[cold]
    #[inline(never)]
    fn past(&mut self, s: &[U]) {
        let f = &mut *self.body;
        if !self.spilled && f.kept == f.total && self.width <= INLINE_FIELD {
            self.spilled = true;
            self.out.put(f.inline.get(..f.kept).unwrap_or(&[]));
        }
        if self.spilled {
            self.out.put(s);
        }
        f.total = f.total.saturating_add(s.len());
    }
}

impl<U: Unit, O: Out<U>> Units<U> for Building<'_, U, O> {
    #[inline]
    fn extend_from_slice(&mut self, s: &[U]) -> Result<()> {
        let f = &mut *self.body;
        if f.kept == f.total
            && let Some(dst) = f.kept.checked_add(s.len()).and_then(|end| f.inline.get_mut(f.kept..end)) {
                crate::mem::copy_inline(dst, s);
                f.kept = f.kept.wrapping_add(s.len());
                f.total = f.kept;
                return Ok(());
            }
        self.past(s);
        Ok(())
    }
}

/// A field too long for a [`Field`], produced straight to the output: `zeros` zero units go
/// after the first `prefix` units (the sign or `0x` that zero padding follows).
struct Stream<'o, U: Unit, O: Out<U>> {
    out: &'o mut O,
    prefix: usize,
    zeros: usize,
    /// Units written, the zeros included.
    n: usize,
    _unit: core::marker::PhantomData<U>,
}

impl<U: Unit, O: Out<U>> Stream<'_, U, O> {
    /// Write the pending zeros.
    fn zero_run(&mut self) {
        fill(self.out, U::ascii(b'0'), self.zeros);
        self.n = self.n.saturating_add(self.zeros);
        self.zeros = 0;
    }
}

impl<U: Unit, O: Out<U>> Units<U> for Stream<'_, U, O> {
    fn extend_from_slice(&mut self, s: &[U]) -> Result<()> {
        let mut s = s;
        if self.zeros > 0 {
            let k = self.prefix.saturating_sub(self.n);
            if k <= s.len() {
                let (a, b) = s.split_at(k);
                self.out.put(a);
                self.n = self.n.saturating_add(a.len());
                self.zero_run();
                s = b;
            }
        }
        self.out.put(s);
        self.n = self.n.saturating_add(s.len());
        Ok(())
    }
}

/// Write `n` copies of `u` in pieces.
fn fill<U: Unit, O: Out<U>>(out: &mut O, u: U, n: usize) {
    let piece = [u; 64];
    let mut left = n;
    while left > 0 {
        let k = left.min(piece.len());
        out.put(piece.get(..k).unwrap_or(&[]));
        left -= k;
    }
}

/// Append `n` zero units (an integer's precision zeros) in pieces.
fn zeros<U: Unit, S: Units<U>>(out: &mut S, n: usize) -> Result<()> {
    let piece = [U::ascii(b'0'); 64];
    let mut left = n;
    while left > 0 {
        let k = left.min(piece.len());
        out.extend_from_slice(piece.get(..k).unwrap_or(&[]))?;
        left -= k;
    }
    Ok(())
}

/// A parsed format, `N` pieces and argument classes inline.
#[derive(Debug)]
pub struct Parsed<const N: usize = INLINE_PIECES> {
    /// The pieces in order.
    pub pieces: InlineVec<Piece, N>,
    /// The class of each argument, by index.
    pub classes: InlineVec<Class, N>,
    /// A width or precision written in the format exceeds `INT_MAX`: rendering fails with
    /// `EOVERFLOW` before anything is output.
    pub overflow: bool,
    /// A bounded parse ([`Parsed::bounded`]) stopped where its pieces or classes would no
    /// longer fit inline: the index in the format where the rest begins (the pieces before it
    /// are complete). `None`: the whole format was parsed.
    pub more: Option<usize>,
    /// An argument is named by position (`%n$`, `*m$`) in what was parsed.
    pub positional: bool,
    /// Stop (setting `more`) rather than grow past the inline room: such a parse never
    /// allocates. Only without registered conversions (they may take any
    /// number of arguments).
    pub bounded: bool,
}

/// An argument's value as read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Arg {
    /// An integer or a pointer: the register's 64 bits (narrower types are converted by the
    /// conversion that uses them).
    Int(u64),
    /// A `double`'s bits.
    Double(u64),
    /// A `long double`'s 80 bits, in the low bits.
    LongDouble(u128),
    /// A registered type's value: the address of the object its function filled.
    User(usize),
}

impl Default for Arg {
    fn default() -> Arg {
        Arg::Int(0)
    }
}

/// What registered conversions (`register_printf_specifier`, `register_printf_modifier`,
/// D-12.8) add to the format language while a format is parsed.
pub trait Registry {
    /// The longest registered modifier at the start of the units `at(0)`, `at(1)`, ... (0 past
    /// the end): its length in units and its bit.
    fn modifier(&self, at: &dyn Fn(usize) -> u32) -> Option<(usize, u16)>;
    /// Whether `conv`'s letter has a registered handler, and the arguments it takes; `first`
    /// is the index its first argument will have.
    fn conversion(&mut self, conv: &Conv, first: usize) -> Result<Registered>;
}

/// A letter's registration, as [`Registry::conversion`] reports it.
#[derive(Debug)]
pub enum Registered {
    /// No handler: the built-in conversion, if any.
    No,
    /// A handler, with the built-in rules for the arguments (no argument function, or it
    /// declined).
    Builtin,
    /// A handler, and the classes of the arguments its argument function asked for.
    Args(TryVec<Class>),
}

/// The format language without registrations.
pub struct Plain;

impl Registry for Plain {
    fn modifier(&self, _: &dyn Fn(usize) -> u32) -> Option<(usize, u16)> {
        None
    }

    fn conversion(&mut self, _: &Conv, _: usize) -> Result<Registered> {
        Ok(Registered::No)
    }
}

fn digit_value(c: u32) -> Option<usize> {
    (u32::from(b'0')..=u32::from(b'9')).contains(&c).then(|| usize::try_from(c - u32::from(b'0')).unwrap_or(0))
}

/// The conversion characters: integers, floating, characters and text, pointer, count, error
/// text.
#[inline]
fn is_conversion(c: u32) -> bool {
    matches!(u8::try_from(c), Ok(b'd' | b'i' | b'o' | b'u' | b'x' | b'X' | b'b' | b'B' | b'f' | b'F' | b'e' | b'E' | b'g' | b'G' | b'a' | b'A' | b'c' | b'C' | b's' | b'S' | b'p' | b'n' | b'm'))
}

/// The class of a built-in conversion's argument.
fn builtin_class(letter: u32, len: Len) -> Class {
    match u8::try_from(letter).unwrap_or(0) {
        b'f' | b'F' | b'e' | b'E' | b'g' | b'G' | b'a' | b'A' => {
            if len == Len::LongDouble { Class::LongDouble } else { Class::Double }
        }
        _ => Class::Int,
    }
}

/// `NL_ARGMAX`: the highest argument position a format may name (`%n$`, `*m$`); POSIX allows
/// `[1, NL_ARGMAX]`. A higher one is `EINVAL` (D-12.18: found by fuzzing, a position such as
/// `%100000000$s` made the parse record that many argument classes, gigabytes, before failing).
pub const NL_ARGMAX: usize = 4096;

// ------------------------------------------------------------------------------ rendering

/// What rendering needs from the caller: argument memory, the locale, `errno`'s text.
pub trait Env {
    /// The text a non-NULL `%s` argument points at: up to its NUL, at most `max` bytes.
    fn text(&self, addr: usize, max: Option<usize>) -> &[u8];
    /// The wide string a non-NULL `%ls` argument points at: up to its NUL, at most `max`
    /// units.
    fn wide(&self, addr: usize, max: Option<usize>) -> &[i32];
    /// Store the count of units output so far for `%n` (`len` gives the pointee's size).
    fn store_count(&mut self, addr: usize, len: Len, count: usize);
    /// Append the text of `errno` as it was when the call began (`%m`), inline (it fits).
    fn error_text(&mut self, out: &mut ErrorText) -> Result<()>;
    /// The decimal point (`LC_NUMERIC`).
    fn radix(&self) -> &[u8];
    /// The thousands separator (`LC_NUMERIC`).
    fn thousands(&self) -> &[u8];
    /// The grouping (`LC_NUMERIC`): group sizes, the last repeating; 127 or 0 ends grouping.
    fn grouping(&self) -> &[u8];
    /// The locale's digit `d` (`I`), as multibyte text.
    fn digit(&self, d: u8) -> &[u8];
    /// Encode a wide character in the locale's multibyte encoding; `None` if it cannot be.
    fn encode(&self, wc: u32, out: &mut [u8; 16]) -> Option<usize>;
    /// Decode one multibyte character: the character and the bytes it took; `None` if the
    /// bytes are invalid or incomplete.
    fn decode(&self, text: &[u8]) -> Option<(u32, usize)>;
    /// The rounding mode of the floating conversions.
    fn rounding(&self) -> Rounding;
    /// Run a registered conversion's handler (D-12.8). The default declines, so the built-in
    /// conversion applies.
    fn custom(&mut self, call: &Call<'_>) -> Result<Custom> {
        let _ = call;
        Ok(Custom::Declined(TryVec::new()))
    }
}

/// A registered conversion as its handler sees it (D-12.8).
#[derive(Debug)]
pub struct Call<'a> {
    /// The specification.
    pub conv: &'a Conv,
    /// The field width (from the format or an argument).
    pub width: usize,
    /// The precision.
    pub prec: Option<usize>,
    /// Left-justified (`-`, or a negative `*` width).
    pub left: bool,
    /// The destination counts wide characters.
    pub wide: bool,
    /// Its arguments.
    pub args: &'a [Arg],
}

/// What a registered conversion's handler did: the units it output (bytes, or wide characters
/// for wide output), which are part of the result whatever happened next.
#[derive(Debug)]
pub enum Custom {
    /// It formatted the conversion.
    Done(TryVec<u32>),
    /// It declined: the built-in conversion follows, or the specification as written.
    Declined(TryVec<u32>),
    /// It failed: the call fails with this error.
    Failed(TryVec<u32>, Errno),
}

/// An output unit: a byte or a wide character.
pub trait Unit: Copy + Default + PartialEq + core::fmt::Debug + Into<u32> {
    /// The unit is a wide character.
    const WIDE: bool;
    /// An ASCII byte as a unit.
    fn ascii(b: u8) -> Self;
    /// A unit from its value (a byte keeps the low 8 bits).
    fn from_raw(u: u32) -> Self;
    /// Append multibyte `text` in this unit (decoded for wide output); `max` limits the units
    /// appended (whole characters only).
    fn from_text(env: &dyn Env, text: &[u8], max: Option<usize>, out: &mut impl Units<Self>) -> Result<()>;
    /// Append wide characters in this unit (encoded for byte output); `max` limits the units
    /// appended (whole characters only).
    fn from_wide(env: &dyn Env, wide: &[i32], max: Option<usize>, out: &mut impl Units<Self>) -> Result<()>;
    /// A character argument of `%c` (a byte) in this unit.
    fn from_byte(env: &dyn Env, b: u8, out: &mut impl Units<Self>) -> Result<()>;
    /// Write `s` to `out`: text the library produces (digits, signs, `0x`, `(null)`, padding),
    /// all ASCII, so wide output widens each byte to its code point without a decode (wide
    /// characters are ISO 10646 values, C17 7.29.1); byte output writes `s` as it is, which is
    /// also how a narrow `%s` argument's bytes reach byte output.
    fn put_ascii<O: Out<Self>>(out: &mut O, s: &[u8]);
    /// The index of the first `%` of `s`, `None` when it holds none: how every reader of a
    /// format skips a literal run in one step.
    fn find_pct(s: &[Self]) -> Option<usize>;
}

/// The index of the first `%` of `fmt` at or after `from`; `fmt.len()` when there is none.
#[inline(always)]
fn next_pct<U: Unit>(fmt: &[U], from: usize) -> usize {
    fmt.get(from..).and_then(U::find_pct).map_or(fmt.len(), |k| from + k)
}

impl Unit for u8 {
    const WIDE: bool = false;

    /// The text cursor's unit search (D-4.74, D-4.75), which a held format's window is: one
    /// vector search per literal run (a short run inline).
    #[inline(always)]
    fn find_pct(s: &[u8]) -> Option<usize> {
        crate::bytes::find(s, b'%')
    }

    fn ascii(b: u8) -> u8 {
        b
    }

    fn from_raw(u: u32) -> u8 {
        u.to_le_bytes()[0]
    }

    fn from_text(_: &dyn Env, text: &[u8], max: Option<usize>, out: &mut impl Units<u8>) -> Result<()> {
        out.extend_from_slice(text.get(..max.unwrap_or(text.len()).min(text.len())).unwrap_or(&[]))
    }

    /// `%ls` into bytes: at most `max` bytes and no partial character (C17 7.21.6.1); nothing is
    /// converted once `max` bytes are written, so a character past the precision cannot fail
    /// the call (as observed: one that does not convert while room is left gives `EILSEQ`).
    fn from_wide(env: &dyn Env, wide: &[i32], max: Option<usize>, out: &mut impl Units<u8>) -> Result<()> {
        let mut n = 0usize;
        for &w in wide {
            if max.is_some_and(|m| n >= m) {
                break;
            }
            let mut b = [0u8; 16];
            let k = env.encode(u32::from_ne_bytes(w.to_ne_bytes()), &mut b).ok_or(Errno::EILSEQ)?;
            if max.is_some_and(|m| n + k > m) {
                break;
            }
            out.extend_from_slice(b.get(..k).unwrap_or(&[]))?;
            n += k;
        }
        Ok(())
    }

    fn from_byte(_: &dyn Env, b: u8, out: &mut impl Units<u8>) -> Result<()> {
        out.push(b)
    }

    #[inline(always)]
    fn put_ascii<O: Out<u8>>(out: &mut O, s: &[u8]) {
        out.put(s);
    }
}

impl Unit for u32 {
    const WIDE: bool = true;

    /// LOCAL(no wide cursor unit): a wide format's units are `u32`, not a text cursor unit; the
    /// unit loop is the one the cursor runs for wide units ([`crate::bytes::Unit::find_unit`]).
    #[inline(always)]
    fn find_pct(s: &[u32]) -> Option<usize> {
        s.iter().position(|&u| u == u32::from(b'%'))
    }

    fn ascii(b: u8) -> u32 {
        u32::from(b)
    }

    fn from_raw(u: u32) -> u32 {
        u
    }

    fn from_text(env: &dyn Env, text: &[u8], max: Option<usize>, out: &mut impl Units<u32>) -> Result<()> {
        let mut i = 0usize;
        let mut n = 0usize;
        while i < text.len() && !max.is_some_and(|m| n >= m) {
            let (c, k) = env.decode(text.get(i..).unwrap_or(&[])).ok_or(Errno::EILSEQ)?;
            out.push(c)?;
            i += k.max(1);
            n += 1;
        }
        Ok(())
    }

    fn from_wide(_: &dyn Env, wide: &[i32], max: Option<usize>, out: &mut impl Units<u32>) -> Result<()> {
        for &w in wide.iter().take(max.unwrap_or(usize::MAX)) {
            out.push(u32::from_ne_bytes(w.to_ne_bytes()))?;
        }
        Ok(())
    }

    fn from_byte(env: &dyn Env, b: u8, out: &mut impl Units<u32>) -> Result<()> {
        let c = env.decode(&[b]).map_or(u32::from(b), |(c, _)| c);
        out.push(c)
    }

    #[inline]
    fn put_ascii<O: Out<u32>>(out: &mut O, s: &[u8]) {
        let mut wide = [0u32; 32];
        for chunk in s.chunks(wide.len()) {
            for (w, &b) in wide.iter_mut().zip(chunk) {
                *w = u32::from(b);
            }
            out.put(wide.get(..chunk.len()).unwrap_or(&[]));
        }
    }
}

/// Where rendered units go.
pub trait Out<U: Unit> {
    /// Append units.
    fn put(&mut self, s: &[U]);

    /// Append a single-unit slice (`s.len() == 1`). Sinks with a direct byte write override this;
    /// others forward straight to [`Out::put`] with the caller's slice.
    #[inline(always)]
    fn put_one(&mut self, s: &[U]) {
        self.put(s);
    }

    /// The next `n` units of the output, to be written in place of `n` units' worth of
    /// [`Out::put`] calls, when the sink can lend them and all `n` fit; `None` (nothing taken)
    /// otherwise, the caller then [`Out::put`]s its pieces. A renderer that knows its whole
    /// length writes its pieces into the slice without a call per piece.
    fn room(&mut self, n: usize) -> Option<&mut [U]> {
        let _ = n;
        None
    }
}

/// A byte sink over a number's text for the formatters.
struct Bytes<'a>(&'a mut Text, Option<Errno>);

impl Sink for Bytes<'_> {
    fn put(&mut self, b: &[u8]) {
        if self.0.extend_from_slice(b).is_err() {
            self.1 = Some(Errno::ENOMEM);
        }
    }
}

/// The conversion whose `%` is at `i` in a simple format and the offset after it; `Err(())`
/// when it is outside the subset. Common plain conversions (`%%`, `%d`/`%u`/`%x`/`%s`/`%c`, and
/// `%l{d,i,u,x,X}`) decode inline; specifications with flags, width, precision, or other lengths
/// go to [`simple_conv_spec`].
#[inline(always)]
#[allow(clippy::result_unit_err)]
// TIER(printf::parse): inline parser for bare %d/%i/%u/%x/%X/%s/%c/%l* conversions.
fn simple_conv(fmt: &[u8], i: usize) -> core::result::Result<(SimpleConv, usize), ()> {
    let j = i + 1;
    let Some(&first) = fmt.get(j) else { return Err(()) };
    match first {
        b'%' => Ok((SimpleConv { width: 0, bits: 0, letter: b'%', prec: NO_PREC, flags: 0 }, j + 1)),
        b'd' | b'i' | b'u' | b'x' | b'X' | b's' | b'c' => {
            Ok((SimpleConv { width: 0, bits: 32, letter: first, prec: NO_PREC, flags: 0 }, j + 1))
        }
        b'l' => {
            if let Some(&letter @ (b'd' | b'i' | b'u' | b'x' | b'X')) = fmt.get(j + 1) {
                Ok((SimpleConv { width: 0, bits: 64, letter, prec: NO_PREC, flags: 0 }, j + 2))
            } else {
                simple_conv_spec(fmt, j)
            }
        }
        _ => simple_conv_spec(fmt, j),
    }
}
