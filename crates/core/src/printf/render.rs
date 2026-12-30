//! General-path `printf` argument rendering and float text formatting.

use crate::error::{Errno, Result};
use crate::mem::InlineVec;
use crate::num::float::{Float, Format};
use crate::num::format::{self as nf, Case, Sink, Style};

use super::{
    Arg, Building, Bytes, Call, Conv, Count, Custom, Env, ErrorText, Field, Flags, INLINE_TEXT, Len, Out,
    Parsed, Piece, Stream, Text, Unit, Units, fill, is_conversion, zeros,
};

/// The value of a width or precision: from the format or an argument; a negative width means
/// left-justified, a negative precision none.
fn count(c: Count, args: &[Arg], is_width: bool, left: &mut bool) -> Option<usize> {
    match c {
        Count::None => None,
        Count::Fixed(n) => Some(n),
        Count::Arg(i) => {
            let v = match args.get(i) {
                Some(Arg::Int(v)) => i32::from_ne_bytes(u32::try_from(v & 0xFFFF_FFFF).unwrap_or(0).to_ne_bytes()),
                _ => 0,
            };
            if v < 0 {
                if is_width {
                    *left = true;
                    Some(usize::try_from(v.unsigned_abs()).unwrap_or(0))
                } else {
                    None
                }
            } else {
                Some(usize::try_from(v).unwrap_or(0))
            }
        }
    }
}

fn int_arg(args: &[Arg], i: usize) -> u64 {
    match args.get(i) {
        Some(Arg::Int(v)) => *v,
        _ => 0,
    }
}

/// The width in bits of an integer conversion's type (`int` without a modifier).
pub(super) fn int_bits(len: Len) -> u32 {
    match len {
        Len::Char => 8,
        Len::Short => 16,
        Len::None => 32,
        Len::Long | Len::LongLong | Len::LongDouble | Len::Max | Len::Size | Len::Ptrdiff => 64,
        Len::Bits(n) => u32::from(n).clamp(1, 64),
        Len::Fast(n) => {
            if n <= 8 {
                8
            } else {
                64
            }
        }
    }
}

/// The argument as a signed value of the conversion's width (`bits` in `1..=64`).
#[inline(always)]
pub(super) fn signed(v: u64, bits: u32) -> i64 {
    let shift = 64u32.saturating_sub(bits) & 63;
    i64::from_ne_bytes(v.wrapping_shl(shift).to_ne_bytes()).wrapping_shr(shift)
}

/// The argument as an unsigned value of the conversion's width (`bits` in `1..=64`).
#[inline(always)]
pub(super) fn unsigned(v: u64, bits: u32) -> u64 {
    let shift = 64u32.saturating_sub(bits) & 63;
    v.wrapping_shl(shift).wrapping_shr(shift)
}

/// Insert the locale's thousands separators into the run of ASCII digits `digits`.
fn group(env: &dyn Env, digits: &[u8], out: &mut Text) -> Result<()> {
    let sep = env.thousands();
    let g = env.grouping();
    if sep.is_empty() || g.first().is_none_or(|&x| x == 0 || x == 127) {
        return out.extend_from_slice(digits);
    }
    // Group boundaries from the right.
    let mut cuts: InlineVec<usize, 32> = InlineVec::new();
    let mut pos = digits.len();
    let mut gi = 0usize;
    let mut size = 0usize;
    loop {
        if let Some(&s) = g.get(gi) {
            if s == 127 || s == 0 && gi == 0 {
                break;
            }
            if s != 0 {
                size = usize::from(s);
            }
            gi += 1;
        }
        if size == 0 || pos <= size {
            break;
        }
        pos -= size;
        cuts.push(pos)?;
        if g.get(gi).is_some_and(|&s| s == 127) {
            break;
        }
    }
    let mut from = 0usize;
    for &cut in cuts.iter().rev() {
        out.extend_from_slice(digits.get(from..cut).unwrap_or(&[]))?;
        out.extend_from_slice(sep)?;
        from = cut;
    }
    out.extend_from_slice(digits.get(from..).unwrap_or(&[]))
}

/// Replace ASCII digits by the locale's (`I`).
fn localize_digits(env: &dyn Env, text: &[u8], out: &mut Text) -> Result<()> {
    for &b in text {
        if b.is_ascii_digit() {
            out.extend_from_slice(env.digit(b - b'0'))?;
        } else {
            out.push(b)?;
        }
    }
    Ok(())
}

/// A floating conversion's text before padding.
#[derive(Debug)]
pub struct FloatText {
    /// The sign, the digits with the locale's radix, grouping and digits, the exponent.
    pub text: InlineVec<u8, INLINE_TEXT>,
    /// The length of the prefix that zero padding goes after (the sign, `0x`).
    pub prefix: usize,
    /// The value is neither infinite nor a NaN.
    pub finite: bool,
}

/// Format `x` (a value of `kind`) as `spec` says, with the sign, grouping and locale-digit
/// `flags` (`+`, space, `'`, `I`), in the locale of `env`.
pub fn float_text(env: &dyn Env, x: Float, kind: Format, spec: nf::Spec, flags: Flags) -> Result<FloatText> {
    if flags.group || flags.i18n || spec.style == Style::Hex {
        return float_text_general(env, x, kind, spec, flags);
    }
    let mut text = Text::new();
    let (prefix, finite) = float_text_into(env, x, kind, spec, flags, &mut text)?;
    Ok(FloatText { text, prefix, finite })
}

/// [`float_text`] of the common case (no grouping, no locale digits, not hex) appended to
/// `text`: the sign and the formatter's output go straight in, without the intermediate
/// copies of the general path (`%e` p 6 spent a third of its instructions on them) and
/// without moving a result around (a move of the 150-byte text is a `memcpy` call). Returns
/// the prefix length and whether the value is finite. The formatter writes `-` itself.
pub(crate) fn float_text_into(env: &dyn Env, x: Float, kind: Format, spec: nf::Spec, flags: Flags, text: &mut InlineVec<u8, INLINE_TEXT>) -> Result<(usize, bool)> {
    debug_assert!(!flags.group && !flags.i18n && spec.style != Style::Hex);
    if !x.neg {
        if flags.plus {
            text.push(b'+')?;
        } else if flags.space {
            text.push(b' ')?;
        }
    }
    let prefix = text.len().saturating_add(usize::from(x.neg));
    let mut b = Bytes(text, None);
    nf::format_float(&mut b, x, kind, spec, env.radix(), env.rounding());
    if let Some(e) = b.1 {
        return Err(e);
    }
    let finite = !matches!(x.value, crate::num::float::Value::Inf | crate::num::float::Value::Nan { .. });
    Ok((prefix, finite))
}

/// [`float_text`] for every case: it formats into a scratch buffer, then rebuilds the text
/// with the sign, the grouping and the locale's digits.
pub(crate) fn float_text_general(env: &dyn Env, x: Float, kind: Format, spec: nf::Spec, flags: Flags) -> Result<FloatText> {
    let mut raw = Text::new();
    let mut radix = Text::new();
    radix.extend_from_slice(env.radix())?;
    let mut b = Bytes(&mut raw, None);
    nf::format_float(&mut b, x, kind, spec, &radix, env.rounding());
    if let Some(e) = b.1 {
        return Err(e);
    }
    let hex = spec.style == Style::Hex;
    let finite = !matches!(x.value, crate::num::float::Value::Inf | crate::num::float::Value::Nan { .. });
    let (neg, mag) = match raw.split_first() {
        Some((b'-', rest)) => (true, rest),
        _ => (false, &raw[..]),
    };
    let mut text = Text::new();
    if neg {
        text.push(b'-')?;
    } else if flags.plus {
        text.push(b'+')?;
    } else if flags.space {
        text.push(b' ')?;
    }
    if hex && finite {
        text.extend_from_slice(mag.get(..2).unwrap_or(&[]))?;
    }
    let prefix = text.len();
    let mag = if hex && finite { mag.get(2..).unwrap_or(&[]) } else { mag };
    let mut grouped = Text::new();
    if flags.group && !hex && finite {
        // The integer digits come first, up to the radix or the exponent.
        let int_end = mag.iter().position(|b| !b.is_ascii_digit()).unwrap_or(mag.len());
        group(env, mag.get(..int_end).unwrap_or(&[]), &mut grouped)?;
        grouped.extend_from_slice(mag.get(int_end..).unwrap_or(&[]))?;
    } else {
        grouped.extend_from_slice(mag)?;
    }
    if flags.i18n && !hex {
        localize_digits(env, &grouped, &mut text)?;
    } else {
        text.extend_from_slice(&grouped)?;
    }
    Ok(FloatText { text, prefix, finite })
}

/// Render `parsed` (of the format `fmt`) with `args` into `out`: the units output.
pub fn render<U: Unit, O: Out<U>, const N: usize>(fmt: &[U], parsed: &Parsed<N>, args: &[Arg], env: &mut dyn Env, out: &mut O) -> Result<usize> {
    render_from(fmt, parsed, args, env, out, 0)
}

/// [`render`] of a part of a format after `before` units were output for the parts before it
/// (what `%n` counts from): the units output, those before included.
#[inline]
pub fn render_from<U: Unit, O: Out<U>, const N: usize>(fmt: &[U], parsed: &Parsed<N>, args: &[Arg], env: &mut dyn Env, out: &mut O, before: usize) -> Result<usize> {
    // A width or precision beyond INT_MAX in the format fails with EOVERFLOW (matching the
    // reference, consistent with a result beyond INT_MAX) before any output; `*` counts are
    // `int`s and cannot exceed it.
    if parsed.overflow {
        return Err(Errno::EOVERFLOW);
    }
    let mut total = before;
    let mut body: Field<U> = Field::new();
    for piece in parsed.pieces.iter() {
        match *piece {
            Piece::Text(a, b) | Piece::Bad(a, b) => {
                let s = fmt.get(a..b).unwrap_or(&[]);
                out.put(s);
                total += s.len();
            }
            Piece::Truncated => return Err(Errno::EINVAL),
            Piece::Conv(c) => conv_piece(fmt, c, args, env, out, &mut total, &mut body)?,
        }
    }
    Ok(total)
}

/// One conversion of [`render_from`] (or of the one-pass walk's general arm), its arguments
/// in `args`: the field built in `body` (cleared first), padded and written to `out`, `total`
/// counting the units output (what `%n` stores).
#[inline(always)]
pub(super) fn conv_piece<U: Unit, O: Out<U>>(fmt: &[U], c: Conv, args: &[Arg], env: &mut dyn Env, out: &mut O, total: &mut usize, body: &mut Field<U>) -> Result<()> {
    body.clear();
    let emit = |s: &[U], out: &mut O, total: &mut usize| {
        out.put(s);
        *total += s.len();
    };
    let mut left = c.flags.left;
    let width = count(c.width, args, true, &mut left).unwrap_or(0);
    let prec = count(c.prec, args, false, &mut left);
    // Whether zero padding applies.
    let mut zero_ok = c.flags.zero && !left;
    if c.custom {
        // A registered handler's output is the whole field; what it wrote stays
        // even when it declines or fails.
        let call = Call { conv: &c, width, prec, left, wide: U::WIDE, args: args.get(c.arg..c.arg + c.nargs).unwrap_or(&[]) };
        let outcome = env.custom(&call)?;
        let (Custom::Done(written) | Custom::Declined(written) | Custom::Failed(written, _)) = &outcome;
        for &u in written.iter() {
            emit(&[U::from_raw(u)], out, total);
        }
        match outcome {
            Custom::Done(_) => return Ok(()),
            Custom::Failed(_, e) => return Err(e),
            Custom::Declined(_) if !is_conversion(c.letter) => {
                emit(fmt.get(c.span.0..c.span.1).unwrap_or(&[]), out, total);
                return Ok(());
            }
            Custom::Declined(_) => {}
        }
    }
    let letter = u8::try_from(c.letter).unwrap_or(0);
    match letter {
        b'n' => {
            let addr = usize::try_from(int_arg(args, c.arg)).unwrap_or(0);
            env.store_count(addr, c.len, *total);
            return Ok(());
        }
        b'd' | b'i' | b'u' | b'o' | b'x' | b'X' | b'b' | b'B' | b'f' | b'F' | b'e' | b'E' | b'g' | b'G' | b'a' | b'A' | b'c' | b'C' | b's' | b'S' | b'p' | b'm' => {}
        _ => {
            // Not reached: only conversions and registered letters are parsed as
            // conversions, and a declined registered letter is output above.
            emit(fmt.get(c.span.0..c.span.1).unwrap_or(&[]), out, total);
            return Ok(());
        }
    }
    let mut b = Building { body: &mut *body, out, width, spilled: false };
    let prefix_len = field(&c, letter, prec, args, env, &mut b, &mut zero_ok)?;
    let spilled = b.spilled;
    if !body.complete() {
        if spilled {
            // Longer than the inline field and its width: already output.
            *total = total.saturating_add(body.len());
            return Ok(());
        }
        // Longer than the inline field and wider: produced again, straight to the
        // output.
        let n = long_field(&c, letter, prec, args, env, out, Long { width, left, zero_ok, prefix: prefix_len, len: body.len() })?;
        *total = total.saturating_add(n);
        return Ok(());
    }
    // Padding.
    let pad = width.saturating_sub(body.len());
    if pad == 0 {
        emit(body, out, total);
    } else if left {
        emit(body, out, total);
        fill(out, U::ascii(b' '), pad);
        *total += pad;
    } else if zero_ok {
        let split = prefix_len.min(body.len());
        emit(body.get(..split).unwrap_or(&[]), out, total);
        fill(out, U::ascii(b'0'), pad);
        *total += pad;
        emit(body.get(split..).unwrap_or(&[]), out, total);
    } else {
        fill(out, U::ascii(b' '), pad);
        *total += pad;
        emit(body, out, total);
    }
    Ok(())
}

/// Conversion `c` (of `letter`, one [`render`] produces) with precision `prec`, before padding,
/// appended to `body`: the length of the prefix that zero padding goes after (the sign, `0x`).
/// Clears `zero_ok` where zero padding does not apply. Produces the same units every time it
/// runs on the same arguments ([`long_field`] relies on it).
#[inline(always)]
pub(super) fn field<U: Unit, S: Units<U>>(c: &Conv, letter: u8, prec: Option<usize>, args: &[Arg], env: &mut dyn Env, body: &mut S, zero_ok: &mut bool) -> Result<usize> {
    let mut prefix = 0usize;
    match letter {
        b'd' | b'i' | b'u' | b'o' | b'x' | b'X' | b'b' | b'B' => {
            let bits = int_bits(c.len);
            let raw = int_arg(args, c.arg);
            let (neg, mag) = if matches!(letter, b'd' | b'i') {
                let v = signed(raw, bits);
                (v < 0, v.unsigned_abs())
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
            let mut dbuf = [0u8; 64];
            let digits: &[u8] = if mag == 0 && prec == Some(0) { &[] } else { nf::u64_digits(&mut dbuf, mag, radix, case) };
            // Precision: the minimum number of digits.
            let mut min = prec.unwrap_or(0);
            if letter == b'o' && c.flags.alt && digits.first() != Some(&b'0') {
                min = min.max(digits.len() + 1);
            }
            let mut text: InlineVec<u8, 8> = InlineVec::new();
            if neg {
                text.push(b'-')?;
            } else if matches!(letter, b'd' | b'i') && c.flags.plus {
                text.push(b'+')?;
            } else if matches!(letter, b'd' | b'i') && c.flags.space {
                text.push(b' ')?;
            }
            if c.flags.alt && mag != 0 {
                match letter {
                    b'x' => text.extend_from_slice(b"0x")?,
                    b'X' => text.extend_from_slice(b"0X")?,
                    b'b' => text.extend_from_slice(b"0b")?,
                    b'B' => text.extend_from_slice(b"0B")?,
                    _ => {}
                }
            }
            prefix = text.len();
            U::from_text(env, &text, None, body)?;
            zeros(body, min.saturating_sub(digits.len()))?;
            if (c.flags.group || c.flags.i18n) && radix == 10 {
                let mut grouped = Text::new();
                if c.flags.group {
                    group(env, digits, &mut grouped)?;
                } else {
                    grouped.extend_from_slice(digits)?;
                }
                let mut local = Text::new();
                if c.flags.i18n {
                    localize_digits(env, &grouped, &mut local)?;
                } else {
                    local.extend_from_slice(&grouped)?;
                }
                U::from_text(env, &local, None, body)?;
            } else {
                U::from_text(env, digits, None, body)?;
            }
            if prec.is_some() {
                *zero_ok = false;
            }
        }
        b'f' | b'F' | b'e' | b'E' | b'g' | b'G' | b'a' | b'A' => {
            let (x, kind) = match args.get(c.arg) {
                Some(Arg::Double(b)) => (Float::unpack(u128::from(*b), Format::F64), Format::F64),
                Some(Arg::LongDouble(b)) => (Float::unpack(*b, Format::F80), Format::F80),
                _ => (Float::unpack(0, Format::F64), Format::F64),
            };
            let style = match letter {
                b'f' | b'F' => Style::Fixed,
                b'e' | b'E' => Style::Exp,
                b'g' | b'G' => Style::General,
                _ => Style::Hex,
            };
            let case = if letter.is_ascii_uppercase() { Case::Upper } else { Case::Lower };
            let spec = nf::Spec { style, case, precision: prec, alternate: c.flags.alt };
            if matches!(x.value, crate::num::float::Value::Inf | crate::num::float::Value::Nan { .. }) {
                *zero_ok = false;
            }
            let general = c.flags.i18n || c.flags.group && style != Style::Hex && grouping_active(env);
            if general {
                let t = float_text_general(env, x, kind, spec, c.flags)?;
                prefix = t.prefix;
                U::from_text(env, &t.text, None, body)?;
            } else {
                prefix = float_units(env, x, kind, spec, c.flags, body)?;
            }
        }
        b'c' | b'C' => {
            *zero_ok = false;
            let v = int_arg(args, c.arg);
            if letter == b'C' || c.len == Len::Long {
                let w = [i32::from_ne_bytes(u32::try_from(v & 0xFFFF_FFFF).unwrap_or(0).to_ne_bytes())];
                U::from_wide(env, &w, None, body)?;
            } else {
                U::from_byte(env, u8::try_from(v & 0xFF).unwrap_or(0), body)?;
            }
        }
        b's' | b'S' => {
            *zero_ok = false;
            let addr = usize::try_from(int_arg(args, c.arg)).unwrap_or(0);
            if addr == 0 {
                // `(null)` (GNU), unless the precision is too short to hold it.
                if prec.is_none_or(|p| p >= 6) {
                    U::from_text(env, b"(null)", None, body)?;
                }
            } else if letter == b'S' || c.len == Len::Long {
                // A precision bounds the read in both cases: N bytes hold at most N
                // characters, and the array need not be terminated (C17 7.21.6.1).
                let wide = env.wide(addr, prec);
                U::from_wide(env, wide, prec, body)?;
            } else {
                let text = if core::mem::size_of::<U>() == 1 { env.text(addr, prec) } else { env.text(addr, None) };
                U::from_text(env, text, prec, body)?;
            }
        }
        b'p' => {
            *zero_ok = false;
            let v = int_arg(args, c.arg);
            let mut text = Text::new();
            if v == 0 {
                text.extend_from_slice(b"(nil)")?;
            } else {
                if c.flags.plus {
                    text.push(b'+')?;
                } else if c.flags.space {
                    text.push(b' ')?;
                }
                text.extend_from_slice(b"0x")?;
                let mut b = Bytes(&mut text, None);
                nf::format_u64(&mut b, v, 16, Case::Lower);
                if let Some(e) = b.1 {
                    return Err(e);
                }
            }
            U::from_text(env, &text, None, body)?;
        }
        b'm' => {
            *zero_ok = false;
            let mut t = ErrorText::new();
            env.error_text(&mut t)?;
            U::from_text(env, &t, prec, body)?;
        }
        _ => {}
    }
    Ok(prefix)
}

/// A long field's layout: its width, justification, zero padding, prefix and length.
#[derive(Clone, Copy)]
pub(super) struct Long {
    pub(super) width: usize,
    pub(super) left: bool,
    pub(super) zero_ok: bool,
    pub(super) prefix: usize,
    pub(super) len: usize,
}

/// A field longer than a [`Field`] holds (`l.len` units): [`field`] again, written straight to
/// `out` with its padding, so no field length needs heap memory. The units
/// output.
#[cold]
#[inline(never)]
pub(super) fn long_field<U: Unit, O: Out<U>>(c: &Conv, letter: u8, prec: Option<usize>, args: &[Arg], env: &mut dyn Env, out: &mut O, l: Long) -> Result<usize> {
    let pad = l.width.saturating_sub(l.len);
    let zeros = if l.zero_ok { pad } else { 0 };
    if !l.left && !l.zero_ok {
        fill(out, U::ascii(b' '), pad);
    }
    let mut s = Stream { out, prefix: l.prefix, zeros, n: 0, _unit: core::marker::PhantomData };
    let mut zero_ok = l.zero_ok;
    field(c, letter, prec, args, env, &mut s, &mut zero_ok)?;
    if s.zeros > 0 {
        s.zero_run();
    }
    if l.left {
        fill(out, U::ascii(b' '), pad);
    }
    Ok(l.len.saturating_add(pad))
}

/// Whether the locale's grouping inserts separators (`'`): a separator and a first group size.
fn grouping_active(env: &dyn Env) -> bool {
    !env.thousands().is_empty() && env.grouping().first().is_some_and(|&g| g != 0 && g != 127)
}

/// A byte sink that hands a formatter's text to `body` in the destination's units, a buffer at
/// a time: no length of number needs memory. A put is never split (a multibyte radix arrives
/// as one).
struct ToUnits<'a, U: Unit, S: Units<U>> {
    env: &'a dyn Env,
    body: &'a mut S,
    buf: [u8; INLINE_TEXT],
    len: usize,
    err: Option<Errno>,
    _unit: core::marker::PhantomData<U>,
}

impl<U: Unit, S: Units<U>> ToUnits<'_, U, S> {
    fn flush(&mut self) {
        if self.len > 0 {
            if let Err(e) = U::from_text(self.env, self.buf.get(..self.len).unwrap_or(&[]), None, self.body) {
                self.err = Some(e);
            }
            self.len = 0;
        }
    }
}

impl<U: Unit, S: Units<U>> Sink for ToUnits<'_, U, S> {
    #[inline]
    fn put(&mut self, b: &[u8]) {
        let end = self.len.saturating_add(b.len());
        if let Some(dst) = self.buf.get_mut(self.len..end) {
            crate::mem::copy_inline(dst, b);
            self.len = end;
            return;
        }
        self.flush();
        if let Some(dst) = self.buf.get_mut(..b.len()) {
            crate::mem::copy_inline(dst, b);
            self.len = b.len();
        } else if let Err(e) = U::from_text(self.env, b, None, self.body) {
            self.err = Some(e);
        }
    }
}

/// A floating conversion without grouping or locale digits (`'` with no separators in the
/// locale counts as none), straight into `body`: the prefix length (the sign, and `0x` of a
/// finite hexadecimal value).
fn float_units<U: Unit, S: Units<U>>(env: &dyn Env, x: Float, kind: Format, spec: nf::Spec, flags: Flags, body: &mut S) -> Result<usize> {
    let mut sink: ToUnits<'_, U, S> = ToUnits { env, body, buf: [0; INLINE_TEXT], len: 0, err: None, _unit: core::marker::PhantomData };
    let mut prefix = usize::from(x.neg);
    if !x.neg && (flags.plus || flags.space) {
        sink.put(if flags.plus { b"+" } else { b" " });
        prefix = 1;
    }
    if spec.style == Style::Hex && !matches!(x.value, crate::num::float::Value::Inf | crate::num::float::Value::Nan { .. }) {
        prefix += 2;
    }
    nf::format_float(&mut sink, x, kind, spec, env.radix(), env.rounding());
    sink.flush();
    sink.err.map_or(Ok(prefix), Err)
}
