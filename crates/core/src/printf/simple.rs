//! Simple-format direct renderer ([`render_simple`]) and [`LoneInt`] integer formatting.

use crate::error::{Errno, Result};
use crate::num::float::{Float, Format};
use crate::num::format::{self as nf, Case, Sink, Style};

use super::plan::{
    F_ALT, F_FLOAT, F_LEFT, F_MORE, F_PLUS, F_SPACE, F_STAR, F_ZERO, LIT_SCAN, NO_PREC, PREC_STAR, SimpleConv,
    SimpleFormat,
};
use super::render::{Long, field, long_field, signed, unsigned};
use super::{Arg, Conv, Env, Field, Flags, INLINE_TEXT, Out, Text, Unit, VaArgs, simple_conv};

/// The bytes of an [`int_field`] buffer: the widest field it renders (a sign and 20 digits fit).
pub const INT_FIELD: usize = 32;

/// The whole field of a right-justified integer conversion (`d i u x X`, no [`F_LEFT`]) of the
/// argument word `raw`, `width` (at most [`INT_FIELD`]) wide, built backwards at the end of
/// `buf`: digits, then zero padding and the sign, or the sign and space padding. Returns where
/// the field starts. One buffer and one write per conversion; the same bytes as
/// the general path.
#[inline(always)]
fn int_field(c: SimpleConv, width: usize, raw: u64, buf: &mut [u8; INT_FIELD]) -> usize {
    let end = buf.len();
    let mut i = end;
    let neg = match c.letter {
        b'x' | b'X' => {
            let digits: &[u8; 16] = if c.letter == b'x' { b"0123456789abcdef" } else { b"0123456789ABCDEF" };
            let mut v = unsigned(raw, u32::from(c.bits));
            loop {
                i = i.wrapping_sub(1);
                if let Some(d) = buf.get_mut(i) {
                    *d = digits.get(usize::try_from(v & 0xF).unwrap_or(0)).copied().unwrap_or(b'0');
                }
                v >>= 4;
                if v == 0 {
                    break false;
                }
            }
        }
        _ => {
            let (mut v, neg) = if c.letter == b'u' {
                (unsigned(raw, u32::from(c.bits)), false)
            } else {
                let s = signed(raw, u32::from(c.bits));
                (s.unsigned_abs(), s < 0)
            };
            // Two digits per division by 100, stored as a 2-byte pair to halve divisions and stores.
            let pairs = DIGIT_PAIRS.as_chunks::<2>().0;
            while v >= 100 {
                let r = usize::try_from(v % 100).unwrap_or(0);
                v /= 100;
                let next = i.wrapping_sub(2);
                if let (Some(&pair), Some(dst)) = (pairs.get(r), buf.get_mut(next..i))
                    && let Ok(dst) = <&mut [u8; 2]>::try_from(dst) {
                        *dst = pair;
                    }
                i = next;
            }
            if v >= 10 {
                let r = usize::try_from(v).unwrap_or(0);
                let next = i.wrapping_sub(2);
                if let (Some(&pair), Some(dst)) = (pairs.get(r), buf.get_mut(next..i))
                    && let Ok(dst) = <&mut [u8; 2]>::try_from(dst) {
                        *dst = pair;
                    }
                i = next;
            } else {
                i = i.wrapping_sub(1);
                if let Some(d) = buf.get_mut(i) {
                    *d = b'0' + u8::try_from(v).unwrap_or(0);
                }
            }
            neg
        }
    };
    if width == 0 {
        if neg {
            i = i.wrapping_sub(1);
            if let Some(d) = buf.get_mut(i) {
                *d = b'-';
            }
        }
        return i;
    }
    let start = end.saturating_sub(width.min(end));
    let zero = c.has(F_ZERO);
    if !zero && neg {
        i = i.wrapping_sub(1);
        if let Some(d) = buf.get_mut(i) {
            *d = b'-';
        }
    }
    let stop = if zero { start.saturating_add(usize::from(neg)) } else { start };
    if i > stop {
        if let Some(r) = buf.get_mut(stop..i) {
            let _ = crate::mem::fill_small(r, if zero { b'0' } else { b' ' });
        }
        i = stop;
    }
    if zero && neg {
        i = i.wrapping_sub(1);
        if let Some(d) = buf.get_mut(i) {
            *d = b'-';
        }
    }
    i
}

/// The decimal digit pairs `00` .. `99` of [`int_field`].
const DIGIT_PAIRS: &[u8; 200] = b"00010203040506070809101112131415161718192021222324252627282930313233343536373839404142434445464748495051525354555657585960616263646566676869707172737475767778798081828384858687888990919293949596979899";

/// A plan of one right-justified integer conversion of at most [`INT_FIELD`] bytes and no other
/// conversion ([`SimpleFormat::lone_int`]): its field is rendered whole by [`LoneInt::field`].
#[derive(Clone, Copy, Debug)]
pub struct LoneInt {
    /// Where the conversion starts in the format.
    pub at: usize,
    /// Where the text after it starts.
    pub after: usize,
    pub(super) conv: SimpleConv,
}

impl LoneInt {
    /// The field for the argument word `raw` (read as [`render_simple`] reads it), at the end of `buf`.
    #[inline(always)]
    pub fn field(self, raw: u64, buf: &mut [u8; INT_FIELD]) -> &[u8] {
        let start = int_field(self.conv, usize::from(self.conv.width), raw, buf);
        buf.get(start..).unwrap_or(&[])
    }
}

/// Locate the next `%` when a plan entry's literal run exceeded `u8::MAX - 1`.
#[cold]
#[inline(never)]
// TIER(printf::render_simple): cold `%` search when a literal segment exceeds 254 bytes.
fn find_pct_cold(fmt: &[u8], i: usize) -> Result<usize> {
    fmt.get(i..).and_then(u8::find_pct).map(|k| i + k).ok_or(Errno::EINVAL)
}

/// Find and parse the next conversion past `SIMPLE_MAX` kept entries.
#[cold]
#[inline(never)]
fn next_more_conv(fmt: &[u8], i: usize) -> Result<Option<(usize, SimpleConv, usize)>> {
    let Some(at) = fmt.get(i..).and_then(u8::find_pct).map(|k| i + k) else {
        return Ok(None);
    };
    let (c, after) = simple_conv(fmt, at).map_err(|()| Errno::EINVAL)?;
    Ok(Some((at, c, after)))
}

/// Out-of-line integer renderer for left-justified or wide (`width > INT_FIELD`) simple integers.
#[cold]
#[inline(never)]
// TIER(printf::render_simple): cold out-of-line integer formatter for left-aligned or wide fields.
fn simple_int_fallback<O: Out<u8>>(c: SimpleConv, width: usize, raw: u64, out: &mut O) -> Result<usize> {
    const SPACES: [u8; 16] = [b' '; 16];
    const ZEROS: [u8; 16] = [b'0'; 16];
    let mut total = 0usize;
    let put = |s: &[u8], out: &mut O, total: &mut usize| {
        if !s.is_empty() {
            out.put(s);
            *total += s.len();
        }
    };
    let pad = |n: usize, fill: &[u8; 16], out: &mut O, total: &mut usize| {
        let mut left = n;
        while left > 0 {
            let k = left.min(16);
            out.put(fill.get(..k).unwrap_or(&[]));
            *total += k;
            left -= k;
        }
    };
    let mut dbuf = [b'0'; 64];
    let mut num = 0usize;
    let (sign, zero_ok): (&[u8], bool) = match c.letter {
        b'd' | b'i' => {
            let v = signed(raw, u32::from(c.bits));
            let mag = v.unsigned_abs();
            num = nf::u64_digits(&mut dbuf, mag, 10, Case::Lower).len();
            (if v < 0 { b"-" } else { b"" }, c.has(F_ZERO))
        }
        b'x' | b'X' => {
            let digits: &[u8; 16] = if c.letter == b'x' { b"0123456789abcdef" } else { b"0123456789ABCDEF" };
            let mut v = unsigned(raw, u32::from(c.bits));
            let end = dbuf.len();
            loop {
                num += 1;
                if let Some(d) = dbuf.get_mut(end.wrapping_sub(num)) {
                    *d = digits.get(usize::try_from(v & 0xF).unwrap_or(0)).copied().unwrap_or(b'0');
                }
                v >>= 4;
                if v == 0 {
                    break;
                }
            }
            (b"", c.has(F_ZERO))
        }
        b'u' => {
            num = nf::u64_digits(&mut dbuf, unsigned(raw, u32::from(c.bits)), 10, Case::Lower).len();
            (b"", c.has(F_ZERO))
        }
        // A floating conversion in a plan rendered with `FLOAT` false: the caller broke the contract.
        _ => return Err(Errno::EINVAL),
    };
    if num != 0 && zero_ok && !c.has(F_LEFT) {
        let start = dbuf.len().wrapping_sub(width.max(sign.len() + num));
        if start < dbuf.len() {
            if let (Some(&s), Some(b)) = (sign.first(), dbuf.get_mut(start)) {
                *b = s;
            }
            put(dbuf.get(start..).unwrap_or(&[]), out, &mut total);
            return Ok(total);
        }
    }
    let body: &[u8] = dbuf.get(dbuf.len() - num..).unwrap_or(&[]);
    let len = sign.len() + body.len();
    let fill = width.saturating_sub(len);
    if fill == 0 {
        put(sign, out, &mut total);
        put(body, out, &mut total);
    } else if c.has(F_LEFT) {
        put(sign, out, &mut total);
        put(body, out, &mut total);
        pad(fill, &SPACES, out, &mut total);
    } else if zero_ok {
        put(sign, out, &mut total);
        pad(fill, &ZEROS, out, &mut total);
        put(body, out, &mut total);
    } else {
        pad(fill, &SPACES, out, &mut total);
        put(sign, out, &mut total);
        put(body, out, &mut total);
    }
    Ok(total)
}

/// Render a [`simple`] format, `plan` being what [`simple_into`] made of `fmt`: each
/// conversion's argument is read from `va`. The same output as [`render`] gives for it. Of
/// `env`, only [`Env::text`] is used when `FLOAT` is false.
// TIER(printf::render): direct single-pass renderer for planned simple format strings.
pub fn render_simple<const FLOAT: bool, const STAR: bool, V: VaArgs, E: Env, O: Out<u8>>(
    fmt: &[u8],
    plan: &SimpleFormat,
    va: &mut V,
    env: &mut E,
    out: &mut O,
) -> Result<usize> {
    const SPACES: [u8; 16] = [b' '; 16];
    let mut total = 0usize;
    let put = |s: &[u8], out: &mut O, total: &mut usize| {
        if !s.is_empty() {
            out.put(s);
            *total += s.len();
        }
    };
    let pad = |n: usize, fill: &[u8; 16], out: &mut O, total: &mut usize| {
        let mut left = n;
        while left > 0 {
            let k = left.min(16);
            out.put(fill.get(..k).unwrap_or(&[]));
            *total += k;
            left -= k;
        }
    };
    let mut i = 0usize;
    let mut lit_pos = 0usize;
    let mut fbuf = [0u8; INT_FIELD + 2];
    let mut kept = plan.convs.get(..usize::from(plan.n)).unwrap_or(&[]).iter();
    loop {
        // The next conversion: one the plan kept (with its literal run, so no search for its
        // `%`), or past a full plan, found and parsed here.
        let (at, c, after) = if let Some(&(c, len, lit)) = kept.next() {
            let at = if lit != LIT_SCAN { i + usize::from(lit) } else { find_pct_cold(fmt, i)? };
            (at, c, at + usize::from(len))
        } else {
            if plan.kinds & F_MORE == 0 {
                break;
            }
            let Some(next) = next_more_conv(fmt, i)? else { break };
            next
        };
        if lit_pos < at {
            let s = fmt.get(lit_pos..at).ok_or(Errno::EINVAL)?;
            if s.len() == 1 {
                out.put_one(s);
            } else {
                out.put(s);
            }
            total += s.len();
        }
        i = after;
        lit_pos = after;
        if c.letter == b'%' {
            out.put_one(b"%");
            total += 1;
            continue;
        }
        if FLOAT && c.has(F_FLOAT) {
            if c.has(F_STAR) || c.prec == PREC_STAR {
                // `*` width or precision (gawk's `"%*.*f"`): only the `STAR` instance reads
                // their `int`s; a plan without them never has such a conversion.
                if !STAR {
                    return Err(Errno::EINVAL);
                }
                total += simple_float_star(c, va, env, out)?;
                continue;
            }
            let precision = if c.prec == NO_PREC { None } else { Some(usize::from(c.prec)) };
            total += simple_float(c, usize::from(c.width), precision, va.double(), env, out)?;
            continue;
        }
        // A `*` width is the `int` before the value; only the `STAR` instance has this code, so
        // formats without one run exactly the written-width path.
        let mut c = c;
        let mut width = usize::from(c.width);
        if STAR && c.has(F_STAR) {
            let w = star_width_va(va);
            if w < 0 {
                c.flags |= F_LEFT;
            }
            width = usize::try_from(w.unsigned_abs()).unwrap_or(0);
        }
        let raw = va.int();
        // Handle `%s` before numeric checks and digit-buffer setup so string columns skip them.
        if c.letter == b's' {
            let addr = usize::try_from(raw).unwrap_or(0);
            let text: &[u8] = if addr == 0 { b"(null)" } else { env.text(addr, None) };
            let fill = width.saturating_sub(text.len());
            if fill > 0 && !c.has(F_LEFT) {
                pad(fill, &SPACES, out, &mut total);
            }
            put(text, out, &mut total);
            if fill > 0 && c.has(F_LEFT) {
                pad(fill, &SPACES, out, &mut total);
            }
            continue;
        }
        if matches!(c.letter, b'd' | b'i' | b'u' | b'x' | b'X') && !c.has(F_LEFT) && width <= INT_FIELD {
            // A right-justified integer: its whole field, coalescing 1 or 2 following literal
            // bytes into the same write.
            let start = fbuf
                .first_chunk_mut::<INT_FIELD>()
                .map_or(INT_FIELD, |b| int_field(c, width, raw, b));
            let next_lit = match kept.as_slice().first() {
                Some(&(_, _, lit)) => usize::from(lit),
                None if plan.kinds & F_MORE == 0 => fmt.len().saturating_sub(i),
                None => 0,
            };
            let end = if next_lit == 1
                && let (Some(&b), Some(slot)) = (fmt.get(i), fbuf.get_mut(INT_FIELD))
            {
                *slot = b;
                lit_pos = i + 1;
                INT_FIELD + 1
            } else if next_lit == 2
                && let (Some(src), Some(dst)) = (fmt.get(i..i + 2), fbuf.get_mut(INT_FIELD..INT_FIELD + 2))
                && let (Ok(src), Ok(dst)) = (<&[u8; 2]>::try_from(src), <&mut [u8; 2]>::try_from(dst))
            {
                *dst = *src;
                lit_pos = i + 2;
                INT_FIELD + 2
            } else {
                INT_FIELD
            };
            put(fbuf.get(start..end).unwrap_or(&[]), out, &mut total);
            continue;
        }
        if c.letter == b'c' {
            // One byte and its padding: handled before the fallback integer path.
            let one = [u8::try_from(raw & 0xFF).unwrap_or(0)];
            let fill = width.saturating_sub(1);
            if fill > 0 && !c.has(F_LEFT) {
                pad(fill, &SPACES, out, &mut total);
            }
            out.put_one(&one);
            total += 1;
            if fill > 0 && c.has(F_LEFT) {
                pad(fill, &SPACES, out, &mut total);
            }
            continue;
        }
        total += simple_int_fallback(c, width, raw, out)?;
    }
    if lit_pos < fmt.len() {
        let tail = fmt.get(lit_pos..).unwrap_or(&[]);
        if tail.len() == 1 {
            out.put_one(tail);
        } else {
            out.put(tail);
        }
        total += tail.len();
    }
    Ok(total)
}

/// [`star_width`] reading from a generic [`VaArgs`].
#[inline(always)]
fn star_width_va<V: VaArgs>(va: &mut V) -> i32 {
    i32::from_ne_bytes(u32::try_from(va.int() & 0xFFFF_FFFF).unwrap_or(0).to_ne_bytes())
}

/// One floating conversion of a simple format: the same text and padding as [`render`] gives
/// (`float_text`, then spaces or zeros after the sign up to the width). Apart from
/// [`render_simple`] so that the integer conversions' code stays small.
#[inline(never)]
// TIER(printf::render_simple): out-of-line double formatter keeping integer path small.
fn simple_float<O: Out<u8>>(c: SimpleConv, width: usize, precision: Option<usize>, raw: u64, env: &mut dyn Env, out: &mut O) -> Result<usize> {
    let style = match c.letter {
        b'f' | b'F' => Style::Fixed,
        b'e' | b'E' => Style::Exp,
        _ => Style::General,
    };
    let case = if c.letter.is_ascii_uppercase() { Case::Upper } else { Case::Lower };
    let flags = Flags { plus: c.has(F_PLUS), space: c.has(F_SPACE), alt: c.has(F_ALT), ..Flags::default() };
    let x = Float::unpack(u128::from(raw), Format::F64);
    let mut ft = Text::new();
    // A simple format has neither grouping nor locale digits, and no `%a`: the direct form
    // (as `float_text_into`), kept inline; a longer text takes the long path.
    if !x.neg {
        if flags.plus {
            ft.push(b'+')?;
        } else if flags.space {
            ft.push(b' ')?;
        }
    }
    let prefix = ft.len().saturating_add(usize::from(x.neg));
    // A text that outgrows the inline room is longer than a width within it: no padding, so
    // such a field goes straight to the output in this one pass.
    let mut b = Capped { text: &mut ft, out, spill: width <= INLINE_TEXT, over: false, n: 0 };
    nf::format_float(&mut b, x, Format::F64, nf::Spec { style, case, precision, alternate: c.has(F_ALT) }, env.radix(), env.rounding());
    if b.over {
        if b.spill {
            return Ok(b.n);
        }
        return simple_float_long(c, flags, width, precision, raw, env, out);
    }
    let finite = !matches!(x.value, crate::num::float::Value::Inf | crate::num::float::Value::Nan { .. });
    let text: &[u8] = &ft;
    let fill = width.saturating_sub(text.len());
    let mut total = text.len();
    if fill == 0 {
        out.put(text);
    } else if c.has(F_LEFT) {
        out.put(text);
        total += pad_with(b' ', fill, out);
    } else if c.has(F_ZERO) && finite {
        let (sign, body) = text.split_at(prefix.min(text.len()));
        out.put(sign);
        total += pad_with(b'0', fill, out);
        out.put(body);
    } else {
        total += pad_with(b' ', fill, out);
        out.put(text);
    }
    Ok(total)
}

/// A byte sink over a simple float's text that keeps it inline while it fits. Once a piece
/// does not fit, `over` is set and then, with `spill`, the kept text and every later piece go
/// straight to `out` (`n` bytes in all); without it the rest is dropped (the caller produces
/// the field again: [`simple_float_long`]).
struct Capped<'a, O: Out<u8>> {
    text: &'a mut Text,
    out: &'a mut O,
    spill: bool,
    over: bool,
    n: usize,
}

impl<O: Out<u8>> Capped<'_, O> {
    /// The first piece that does not fit.
    #[cold]
    #[inline(never)]
    fn overflow(&mut self, b: &[u8]) {
        self.over = true;
        if self.spill {
            let kept: &[u8] = self.text;
            self.out.put(kept);
            self.out.put(b);
            self.n = kept.len().saturating_add(b.len());
        }
    }
}

impl<O: Out<u8>> Sink for Capped<'_, O> {
    #[inline]
    fn put(&mut self, b: &[u8]) {
        if !self.over {
            if !self.text.extend_inline(b) {
                self.overflow(b);
            }
        } else if self.spill {
            self.out.put(b);
            self.n = self.n.saturating_add(b.len());
        }
    }
}

/// [`simple_float`] of a text longer than its inline room and a width beyond it: the general
/// path's field, produced straight to the output ([`long_field`]), so that no length needs
/// heap memory.
#[cold]
#[inline(never)]
// TIER(printf::simple_float): cold heap-free streaming fallback for wide float fields.
fn simple_float_long<O: Out<u8>>(c: SimpleConv, flags: Flags, width: usize, precision: Option<usize>, raw: u64, env: &mut dyn Env, out: &mut O) -> Result<usize> {
    let conv = Conv { letter: u32::from(c.letter), flags: Flags { left: c.has(F_LEFT), zero: c.has(F_ZERO), ..flags }, ..Conv::default() };
    let args = [Arg::Double(raw)];
    let mut zero_ok = conv.flags.zero && !conv.flags.left;
    let mut body: Field<u8> = Field::new();
    let prefix = field(&conv, c.letter, precision, &args, env, &mut body, &mut zero_ok)?;
    long_field(&conv, c.letter, precision, &args, env, out, Long { width, left: conv.flags.left, zero_ok, prefix, len: body.len() })
}

/// A floating conversion of a simple format with a `*` width or precision: their `int`s
/// (width first), then the value, as the general path reads them. A negative width
/// left-justifies its magnitude; a negative precision counts as none. Any size is rendered
/// as [`render`] does (the same text and padding code); the caller checks the `int` total.
#[inline(never)]
// TIER(printf::render_simple): out-of-line `*` width/precision double formatter.
fn simple_float_star<V: VaArgs, O: Out<u8>>(mut c: SimpleConv, va: &mut V, env: &mut dyn Env, out: &mut O) -> Result<usize> {
    let mut width = usize::from(c.width);
    if c.has(F_STAR) {
        let w = star_width_va(va);
        if w < 0 {
            c.flags |= F_LEFT;
        }
        width = usize::try_from(w.unsigned_abs()).unwrap_or(usize::MAX);
    }
    let precision = match c.prec {
        NO_PREC => None,
        PREC_STAR => usize::try_from(star_width_va(va)).ok(),
        p => Some(usize::from(p)),
    };
    simple_float(c, width, precision, va.double(), env, out)
}

/// `n` copies of `b` into `out`, sixteen at a time; returns `n`.
fn pad_with<O: Out<u8>>(b: u8, n: usize, out: &mut O) -> usize {
    let fill = [b; 16];
    let mut left = n;
    while left > 0 {
        let k = left.min(16);
        out.put(fill.get(..k).unwrap_or(&[]));
        left -= k;
    }
    n
}
