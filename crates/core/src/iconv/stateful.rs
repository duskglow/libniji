//! The stateful codecs of `iconv` (spec §6.4): ISO-2022-JP (RFC 1468), UTF-7 (RFC 2152) and
//! UTF-7-IMAP (RFC 3501 section 5.1.3), with the conversion loop that carries their shift state.
//! A descriptor with either side stateful converts here; every other pair takes the main loop.
//! The behaviour at every edge (invalid input, split sequences, flush, `//IGNORE`,
//! `//TRANSLIT`, no room) is the reference library's, as black-box probes observed it
//! (`tools/probe/iconv-steps/steps.c`, the proof table in `spec/encoding/iconv-stateful.md`).
//!
//! **ISO-2022-JP.** Four escapes select a set: `ESC ( B` ASCII, `ESC ( J` JIS X 0201 Roman (0x5C
//! is U+00A5, 0x7E U+203E), `ESC $ @` and `ESC $ B` JIS X 0208 (one table, EUC-JP's variant,
//! `jis`). An escape is read only whole (three bytes; fewer at the end of the input wait for
//! more) and is its own step; any other `ESC x y` is the character U+001B. In JIS X 0208 the
//! bytes below 0x21 and 0x7F stand alone; 0x21..=0x7E pair with a second such byte. The encoder
//! writes ASCII, then JIS X 0201 Roman for U+00A5 and U+203E (keeping it for the bytes both sets
//! share), then JIS X 0208 through `ESC $ B`, and returns to ASCII at the end (flush). When the
//! escape fits but the character does not, the escape alone is written (the set switched) before
//! `E2BIG`.
//!
//! **UTF-7.** Direct bytes stand for themselves; `+` starts base64 of UTF-16 (`+-` is `+`). The
//! decoder takes one base64 byte per step, keeping the bits and a high surrogate across calls;
//! a byte outside the alphabet ends base64 (`-` is absorbed). An error found inside base64 that
//! concerns a surrogate is reported at the mark: the start of the call, or the byte after the
//! last character (or high surrogate) completed. The encoder writes whole sextets per
//! character and keeps the leftover bits until the next direct character or the flush.
//! UTF-7-IMAP shifts with `&`, writes `,` for `/` and always closes base64 with `-`.

#![allow(clippy::arithmetic_side_effects)] // byte positions below the slice lengths, bit counts below 32

use super::{Codec, Conv, Dec, Outcome, Order, TRANSLIT_STAGE, cjk, jis, translit};
use crate::error::Errno;
use crate::locale::Locale;

/// Whether either codec carries a shift state (the conversion then runs here).
#[inline(always)]
pub(super) fn either(from: Codec, to: Codec) -> bool {
    is_stateful(from) || is_stateful(to)
}

fn is_stateful(c: Codec) -> bool {
    matches!(c, Codec::Iso2022Jp | Codec::Utf7 | Codec::Utf7Imap)
}

/// ISO-2022-JP sets, as the state value of either direction.
const ASCII: u32 = 0;
const ROMAN: u32 = 1;
const KANJI: u32 = 2;

/// The escape selecting each ISO-2022-JP set the encoder writes.
fn escape(set: u32) -> &'static [u8] {
    match set {
        ASCII => b"\x1b(B",
        ROMAN => b"\x1b(J",
        _ => b"\x1b$B",
    }
}

// UTF-7 decoder state: bit 0 in base64, bits 1..=4 the pending bit count (below 16), bits
// 5..=19 the pending bits, bit 20 a high surrogate pending, bits 21..=30 its low 10 bits.
const D_B64: u32 = 1;
const D_HIGH: u32 = 1 << 20;

fn d_pack(count: u32, bits: u32, high: Option<u32>) -> u32 {
    D_B64 | count << 1 | bits << 5 | high.map_or(0, |h| D_HIGH | (h & 0x3FF) << 21)
}

// UTF-7 encoder state: bit 0 in base64, bits 1..=2 half the leftover bit count (0, 2 or 4),
// bits 3..=6 the leftover bits.
const E_B64: u32 = 1;

/// The base64 alphabet; UTF-7-IMAP writes `,` for `/`.
const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_value(b: u8, imap: bool) -> Option<u32> {
    let v = match b {
        b'A'..=b'Z' => b - b'A',
        b'a'..=b'z' => b - b'a' + 26,
        b'0'..=b'9' => b - b'0' + 52,
        b'+' => 62,
        b'/' if !imap => 63,
        b',' if imap => 63,
        _ => return None,
    };
    Some(u32::from(v))
}

fn b64_char(v: u32, imap: bool) -> u8 {
    match v & 63 {
        63 if imap => b',',
        v => B64.get(usize::try_from(v).unwrap_or(0)).copied().unwrap_or(b'A'),
    }
}

/// Whether the decoder reads `b` as itself outside base64.
fn direct_in(b: u8, imap: bool) -> bool {
    if imap {
        return (0x20..=0x7E).contains(&b) && b != b'&';
    }
    matches!(b, b'\t' | b'\n' | b'\r' | 0x20..=0x2A | 0x2C..=0x5B | 0x5D..=0x7D)
}

/// Whether the encoder writes `c` as itself.
fn direct_out(c: u32, imap: bool) -> bool {
    if imap {
        return (0x20..=0x7E).contains(&c) && c != u32::from(b'&');
    }
    match u8::try_from(c) {
        Ok(b) => b.is_ascii_alphanumeric() || matches!(b, b'\'' | b'(' | b')' | b',' | b'-' | b'.' | b'/' | b':' | b'?' | b' ' | b'\t' | b'\r' | b'\n'),
        Err(_) => false,
    }
}

/// One step of a stateful decoder.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    /// A character, the bytes it took and the state after it.
    Char(u32, usize, u32),
    /// No character: the bytes taken (possibly none), the state after them and whether the mark
    /// moves past them (a completed high surrogate).
    Shift(usize, u32, bool),
    /// A byte-order mark the source consumes (a stateless source).
    Bom(usize, Order),
    /// The input ends inside a sequence.
    Incomplete,
    /// Invalid here: `//IGNORE` skips this many bytes and continues in this state.
    Here(usize, u32),
    /// Invalid, reported at the mark: `//IGNORE` skips the byte at the mark and continues outside
    /// base64.
    AtMark,
}

fn decode_iso2022jp(d: u32, rest: &[u8]) -> Step {
    let Some(&b) = rest.first() else { return Step::Incomplete };
    if b == 0x1B {
        let (Some(&b1), Some(&b2)) = (rest.get(1), rest.get(2)) else { return Step::Incomplete };
        return match (b1, b2) {
            (b'(', b'B') => Step::Shift(3, ASCII, false),
            (b'(', b'J') => Step::Shift(3, ROMAN, false),
            (b'$', b'@' | b'B') => Step::Shift(3, KANJI, false),
            _ => Step::Char(0x1B, 1, d),
        };
    }
    match (d, b) {
        (_, 0x80..) => Step::Here(1, d),
        (KANJI, 0x21..=0x7E) => match rest.get(1) {
            None => Step::Incomplete,
            // An unassigned pair skips its first byte only (the second is read again).
            Some(&k @ 0x21..=0x7E) => match jis::jis0208_at(b, k) {
                0 => Step::Here(1, d),
                c => Step::Char(c, 2, d),
            },
            Some(_) => Step::Here(1, d),
        },
        (ROMAN, 0x5C) => Step::Char(0xA5, 1, d),
        (ROMAN, 0x7E) => Step::Char(0x203E, 1, d),
        _ => Step::Char(u32::from(b), 1, d),
    }
}

fn decode_utf7(d: u32, rest: &[u8], imap: bool) -> Step {
    let Some(&b) = rest.first() else { return Step::Incomplete };
    let shift = if imap { b'&' } else { b'+' };
    if d & D_B64 == 0 {
        if b == shift {
            return match rest.get(1) {
                None => Step::Incomplete,
                Some(b'-') => Step::Char(u32::from(shift), 2, 0),
                Some(_) => Step::Shift(1, D_B64, false),
            };
        }
        return if direct_in(b, imap) { Step::Char(u32::from(b), 1, 0) } else { Step::Here(1, 0) };
    }
    let (count, bits) = ((d >> 1) & 0xF, (d >> 5) & 0x7FFF);
    let high = (d & D_HIGH != 0).then_some((d >> 21) & 0x3FF);
    let Some(v) = b64_value(b, imap) else {
        // The end of base64.
        if high.is_some() {
            return Step::AtMark;
        }
        if count >= 6 || bits != 0 {
            return Step::Here(1, 0);
        }
        return match b {
            b'-' => Step::Shift(1, 0, false),
            _ if imap => Step::Here(1, 0),
            // Read again outside base64.
            _ => Step::Shift(0, 0, false),
        };
    };
    let (count, bits) = (count + 6, bits << 6 | v);
    if count < 16 {
        // After a high surrogate, the next unit must show a low surrogate's top six bits.
        if high.is_some() && count >= 6 && bits >> (count - 6) != 0b11_0111 {
            return Step::AtMark;
        }
        return Step::Shift(1, d_pack(count, bits, high), false);
    }
    let count = count - 16;
    let unit = bits >> count;
    let base = d_pack(count, bits & ((1 << count) - 1), None);
    match (high, unit) {
        (None, 0xD800..=0xDBFF) => Step::Shift(1, d_pack(count, bits & ((1 << count) - 1), Some(unit)), true),
        // Probed: a low surrogate alone is a character; the target decides (UCS-4 and UTF-7
        // carry it, UTF-8 refuses it at the mark).
        (None, _) => Step::Char(unit, 1, base),
        (Some(h), 0xDC00..=0xDFFF) => Step::Char(0x1_0000 + (h << 10) + (unit - 0xDC00), 1, base),
        (Some(_), _) => Step::AtMark,
    }
}

/// One step of the source: its own decoder for a stateful one, else [`Codec::decode`].
fn source_step(from: Codec, d: u32, rest: &[u8], order: Option<Order>) -> Step {
    match from {
        Codec::Iso2022Jp => decode_iso2022jp(d, rest),
        Codec::Utf7 => decode_utf7(d, rest, false),
        Codec::Utf7Imap => decode_utf7(d, rest, true),
        _ => match from.decode(rest, order) {
            Dec::Char(c, n) => Step::Char(c, n, d),
            Dec::Bom(n, o) => Step::Bom(n, o),
            Dec::Incomplete => Step::Incomplete,
            Dec::Invalid(n) => Step::Here(n, d),
        },
    }
}

/// Bytes written into a buffer, failing (`None`) when it is full.
struct Put<'a> {
    buf: &'a mut [u8],
    at: usize,
}

impl Put<'_> {
    fn bytes(&mut self, b: &[u8]) -> Option<()> {
        self.buf.get_mut(self.at..self.at + b.len())?.copy_from_slice(b);
        self.at += b.len();
        Some(())
    }
}

/// `c` in a stateful target in state `e`, appended to `put`: the escape's length (written alone
/// when the whole does not fit) and the state after; `None` when the target has no `c`.
fn encode_step(to: Codec, e: u32, c: u32, put: &mut Put<'_>) -> Option<(usize, u32)> {
    match to {
        Codec::Iso2022Jp => {
            let byte = |c: u32| u8::try_from(c).unwrap_or(0);
            let (set, pair) = match c {
                0x21..=0x7D if e == ROMAN && c != 0x5C => (ROMAN, [byte(c), 0]),
                0..=0x7F => (ASCII, [byte(c), 0]),
                0xA5 => (ROMAN, [0x5C, 0]),
                0x203E => (ROMAN, [0x7E, 0]),
                _ => (KANJI, jis::jis0208_of(c)?),
            };
            let esc = if set == e { &[][..] } else { escape(set) };
            put.bytes(esc)?;
            put.bytes(if set == KANJI { &pair[..] } else { &pair[..1] })?;
            Some((esc.len(), set))
        }
        _ => {
            let imap = to == Codec::Utf7Imap;
            let shift = if imap { b'&' } else { b'+' };
            // Probed: a surrogate code point is written as its UTF-16 unit.
            if c > 0x10_FFFF {
                return None;
            }
            let (count, bits) = ((e >> 1 & 3) * 2, e >> 3 & 0xF);
            let in_b64 = e & E_B64 != 0;
            let close = |put: &mut Put<'_>, dash: bool| -> Option<()> {
                if count > 0 {
                    put.bytes(&[b64_char(bits << (6 - count), imap)])?;
                }
                if dash { put.bytes(b"-") } else { Some(()) }
            };
            if direct_out(c, imap) {
                if in_b64 {
                    let dash = imap || b64_value(byte_of(c), false).is_some() || c == u32::from(b'-');
                    close(put, dash)?;
                }
                put.bytes(&[byte_of(c)])?;
                return Some((0, 0));
            }
            if c == u32::from(shift) && (imap || !in_b64) {
                if in_b64 {
                    close(put, true)?;
                }
                put.bytes(&[shift, b'-'])?;
                return Some((0, 0));
            }
            if !in_b64 {
                put.bytes(&[shift])?;
            }
            let (mut count, mut bits) = (count, bits);
            let mut unit = |u: u32, put: &mut Put<'_>| -> Option<()> {
                bits = bits << 16 | u;
                count += 16;
                while count >= 6 {
                    count -= 6;
                    put.bytes(&[b64_char(bits >> count, imap)])?;
                }
                bits &= (1 << count) - 1;
                Some(())
            };
            if c >= 0x1_0000 {
                let v = c - 0x1_0000;
                unit(0xD800 + (v >> 10), put)?;
                unit(0xDC00 + (v & 0x3FF), put)?;
            } else {
                unit(c, put)?;
            }
            Some((0, E_B64 | (count / 2) << 1 | bits << 3))
        }
    }
}

fn byte_of(c: u32) -> u8 {
    u8::try_from(c).unwrap_or(0)
}

/// What returns a stateful target in state `e` to its initial state (at most 4 bytes): its
/// length in `buf`.
fn closing(to: Codec, e: u32, buf: &mut [u8; 8]) -> usize {
    let mut put = Put { buf, at: 0 };
    match to {
        Codec::Iso2022Jp if e != ASCII => {
            let _ = put.bytes(escape(ASCII));
        }
        Codec::Utf7 | Codec::Utf7Imap if e & E_B64 != 0 => {
            let (count, bits) = ((e >> 1 & 3) * 2, e >> 3 & 0xF);
            if count > 0 {
                let _ = put.bytes(&[b64_char(bits << (6 - count), to == Codec::Utf7Imap)]);
            }
            let _ = put.bytes(b"-");
        }
        _ => {}
    }
    put.at
}

/// `c` staged for the target.
struct Staged {
    /// Its bytes at the front of the buffer.
    len: usize,
    /// The escape they start with (0: none), written alone when the whole does not fit.
    esc: usize,
    /// The state after the escape alone.
    esc_state: u32,
    /// The state after the whole.
    after: u32,
    /// Whether it is a transliteration.
    lossy: bool,
}

/// `c` staged for the target in state `e` into `buf`; `None` when neither `c` nor a
/// transliteration converts. A transliteration is staged whole, its characters in a tentative
/// state; the escape its first character needs can still be written alone.
fn stage(conv: &Conv, e: u32, c: u32, buf: &mut [u8; TRANSLIT_STAGE], loc: &Locale) -> Option<Staged> {
    if !is_stateful(conv.to) {
        return conv.encode_char(c, buf, loc).map(|(len, lossy)| Staged { len, esc: 0, esc_state: e, after: e, lossy });
    }
    let mut put = Put { buf: &mut buf[..], at: 0 };
    if let Some((esc, after)) = encode_step(conv.to, e, c, &mut put) {
        return Some(Staged { len: put.at, esc, esc_state: after, after, lossy: false });
    }
    if !conv.translit {
        return None;
    }
    let (mut first, mut after) = ((0, e), e);
    let len = translit(c, loc, |chars| {
        let mut put = Put { buf: &mut buf[..], at: 0 };
        let mut t = e;
        first = (0, e);
        for (k, ch) in chars.enumerate() {
            let (esc, t2) = encode_step(conv.to, t, ch, &mut put)?;
            if k == 0 {
                first = (esc, t2);
            }
            t = t2;
        }
        after = t;
        Some(put.at)
    })?;
    Some(Staged { len, esc: first.0, esc_state: first.1, after, lossy: true })
}

/// [`Conv::convert`] when either codec is stateful; `written` bytes (a BOM) are already out.
pub(super) fn convert(conv: &mut Conv, input: &[u8], out: &mut [u8], loc: &Locale, mut written: usize) -> Outcome {
    let (mut read, mut irreversible, mut ignored) = (0usize, 0usize, false);
    let end = |read, written, r: Result<usize, Errno>| Outcome { read, written, result: r };
    // Where an error is reported that concerns a UTF-7 surrogate, and the source state there:
    // after the last character or UTF-7 high surrogate, not after a shift. An error that is not
    // the source's own (no room, a character the target lacks) is reported at `start`, the
    // start of the character: after the last character (probed: a pair the target lacks is
    // reported before its high surrogate).
    let mut mark = (0usize, conv.state.dec);
    let mut start = mark;
    while read < input.len() {
        let rest = input.get(read..).unwrap_or(&[]);
        let (c, used, next) = match source_step(conv.from, conv.state.dec, rest, conv.state.order) {
            Step::Char(c, n, d) => (c, n, d),
            Step::Shift(n, d, moves) => {
                read += n;
                conv.state.dec = d;
                if moves {
                    mark = (read, d);
                }
                continue;
            }
            Step::Bom(n, o) => {
                conv.state.order = Some(o);
                read += n;
                continue;
            }
            // Probed: after input `//IGNORE` skipped, a stateful source still ends EINVAL.
            Step::Incomplete => return end(read, written, Err(if ignored && !is_stateful(conv.from) { Errno::EILSEQ } else { Errno::EINVAL })),
            Step::Here(n, d) => {
                if !conv.ignore {
                    return end(read, written, Err(Errno::EILSEQ));
                }
                // Probed: CP932 reports the input `//IGNORE` skipped as success.
                ignored |= !matches!(conv.from, Codec::Cjk(w) if !cjk::Which::ignore_error(w));
                // The mark stays: skipped input is no character.
                read += n.clamp(1, rest.len());
                conv.state.dec = d;
                continue;
            }
            Step::AtMark => {
                if !conv.ignore {
                    conv.state.dec = mark.1;
                    return end(mark.0, written, Err(Errno::EILSEQ));
                }
                ignored = true;
                read = mark.0 + 1;
                conv.state.dec = 0;
                continue;
            }
        };
        if conv.state.order.is_none() && matches!(conv.from, Codec::Utf16(None) | Codec::Utf32(None)) {
            conv.state.order = Some(Order::Le);
        }
        // A stateful source reports the target's errors at the mark, in the state there.
        let at = if is_stateful(conv.from) { start } else { (read, conv.state.dec) };
        let mut buf = [0u8; TRANSLIT_STAGE];
        match stage(conv, conv.state.enc, c, &mut buf, loc) {
            Some(st) => {
                let Some(dst) = out.get_mut(written..written + st.len) else {
                    // The escape alone when it fits: the set is switched for the next call.
                    if let Some(dst) = out.get_mut(written..written + st.esc).filter(|_| st.esc > 0) {
                        dst.copy_from_slice(buf.get(..st.esc).unwrap_or(&[]));
                        written += st.esc;
                        conv.state.enc = st.esc_state;
                    }
                    conv.state.dec = at.1;
                    return end(at.0, written, Err(Errno::E2BIG));
                };
                dst.copy_from_slice(buf.get(..st.len).unwrap_or(&[]));
                written += st.len;
                conv.state.enc = st.after;
                irreversible += usize::from(st.lossy);
            }
            None if conv.ignore => ignored = true,
            None => {
                conv.state.dec = at.1;
                return end(at.0, written, Err(Errno::EILSEQ));
            }
        }
        read += used;
        conv.state.dec = next;
        mark = (read, next);
        start = mark;
    }
    end(read, written, if ignored { Err(Errno::EILSEQ) } else { Ok(irreversible) })
}

impl Conv {
    /// `iconv(cd, NULL, NULL, &out, &left)`: what returns the target to its initial state into
    /// `out`, then the initial state; `E2BIG`, writing nothing and keeping the state, when it
    /// does not fit.
    pub fn flush(&mut self, out: &mut [u8]) -> Outcome {
        let mut buf = [0u8; 8];
        let n = closing(self.to, self.state.enc, &mut buf);
        let Some(dst) = out.get_mut(..n) else { return Outcome { read: 0, written: 0, result: Err(Errno::E2BIG) } };
        dst.copy_from_slice(buf.get(..n).unwrap_or(&[]));
        self.reset();
        Outcome { read: 0, written: n, result: Ok(0) }
    }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing, clippy::unwrap_used)]
mod tests {
    use super::super::State;
    use super::*;

    fn conv(from: Codec, to: Codec, ignore: bool, translit: bool) -> Conv {
        Conv { from, to, translit, ignore, state: State::default() }
    }

    /// The whole input in one call with ample room, then the flush: (consumed, result, output).
    fn run(c: &mut Conv, input: &[u8]) -> (usize, Result<usize, Errno>, Vec<u8>) {
        let mut out = vec![0u8; 256];
        let o = c.convert(input, &mut out, &Locale::C);
        let mut v = out[..o.written].to_vec();
        if o.result.is_ok() {
            let f = c.flush(&mut out);
            v.extend_from_slice(&out[..f.written]);
        }
        (o.read, o.result, v)
    }

    /// RFC 1468 section 3 escapes (`ESC $ B`, `ESC ( J`, `ESC $ @`) decode; any other escape is
    /// U+001B and its bytes (probed: `ESC ( I`, `ESC $ A`).
    #[test]
    fn iso2022jp_decodes_the_four_escapes() {
        let mut c = conv(Codec::Iso2022Jp, Codec::Utf8, false, false);
        assert_eq!(run(&mut c, b"\x1b$B0!\x1b(Ba"), (9, Ok(0), "亜a".as_bytes().to_vec()));
        assert_eq!(run(&mut c, b"\x1b$@0!"), (5, Ok(0), "亜".as_bytes().to_vec()));
        assert_eq!(run(&mut c, b"\x1b(J\\~"), (5, Ok(0), "¥‾".as_bytes().to_vec()));
        assert_eq!(run(&mut c, b"\x1b(I1"), (4, Ok(0), b"\x1b(I1".to_vec()));
    }

    /// No spec clause (probed): an escape split across calls waits whole; a pair is EILSEQ when
    /// its second byte is out of range; `//IGNORE` skips one byte of an unassigned pair.
    #[test]
    fn iso2022jp_split_escape_and_invalid_pairs() {
        let mut c = conv(Codec::Iso2022Jp, Codec::Utf8, false, false);
        let mut out = [0u8; 16];
        for cut in 1..3 {
            let o = c.convert(&b"a\x1b$B"[..1 + cut], &mut out, &Locale::C);
            assert_eq!((o.read, o.result), (1, Err(Errno::EINVAL)));
            c.reset();
        }
        let o = c.convert(b"\x1b$B", &mut out, &Locale::C);
        assert_eq!((o.read, o.written, o.result), (3, 0, Ok(0)));
        let o = c.convert(b"0!", &mut out, &Locale::C);
        assert_eq!(&out[..o.written], "亜".as_bytes());
        assert_eq!(c.convert(b"0\x80", &mut out, &Locale::C).result, Err(Errno::EILSEQ));
        let mut ig = conv(Codec::Iso2022Jp, Codec::Utf8, true, false);
        // Row 0x29 is unassigned: its first byte is skipped, `!0` read as a pair (U+FF3E), and
        // the last `!` waits for more (EINVAL even after a skip).
        let mut out = [0u8; 16];
        let o = ig.convert(b"\x1b$B)!0!", &mut out, &Locale::C);
        assert_eq!((o.read, o.result, &out[..o.written]), (6, Err(Errno::EINVAL), "＾".as_bytes()));
        // No room after an escape: E2BIG at the last character, before the escape (probed).
        let mut c = conv(Codec::Iso2022Jp, Codec::Utf8, false, false);
        let o = c.convert(b"a\x1b$B0!", &mut out[..1], &Locale::C);
        assert_eq!((o.read, o.written, o.result), (1, 1, Err(Errno::E2BIG)));
    }

    /// RFC 1468: text ends in ASCII; the flush writes `ESC ( B` (and E2BIG keeps the state).
    #[test]
    fn iso2022jp_encoder_switches_sets_and_flushes() {
        let mut c = conv(Codec::Utf8, Codec::Iso2022Jp, false, false);
        assert_eq!(run(&mut c, "a亜¥b".as_bytes()), (7, Ok(0), b"a\x1b$B0!\x1b(J\\b\x1b(B".to_vec()));
        let mut out = [0u8; 8];
        let o = c.convert("亜".as_bytes(), &mut out, &Locale::C);
        assert_eq!(o.written, 5);
        assert_eq!(c.flush(&mut out[..2]).result, Err(Errno::E2BIG));
        let f = c.flush(&mut out);
        assert_eq!(&out[..f.written], b"\x1b(B");
        // The escape fits, the character does not: the escape alone, then E2BIG.
        let o = c.convert("亜".as_bytes(), &mut out[..4], &Locale::C);
        assert_eq!((o.read, o.written, o.result), (0, 3, Err(Errno::E2BIG)));
        let o = c.convert("亜".as_bytes(), &mut out, &Locale::C);
        assert_eq!(&out[..o.written], b"0!");
        // No half-width katakana, no JIS X 0212, no tag characters.
        for ch in ["ｱ", "丂", "\u{E0041}"] {
            let mut c = conv(Codec::Utf8, Codec::Iso2022Jp, false, false);
            assert_eq!(run(&mut c, ch.as_bytes()).1, Err(Errno::EILSEQ), "{ch}");
        }
    }

    /// `//TRANSLIT` into ISO-2022-JP stages the candidate with its escapes.
    #[test]
    fn iso2022jp_translit_is_staged() {
        let mut c = conv(Codec::Utf8, Codec::Iso2022Jp, false, true);
        assert_eq!(run(&mut c, "あ€".as_bytes()), (6, Ok(1), b"\x1b$B$\"\x1b(BEUR".to_vec()));
    }

    /// RFC 2152: `+-` is `+`, base64 of UTF-16 with surrogate pairs, `-` absorbed.
    #[test]
    fn utf7_decodes_base64_and_surrogate_pairs() {
        let mut c = conv(Codec::Utf7, Codec::Utf8, false, false);
        assert_eq!(run(&mut c, b"a+-b"), (4, Ok(0), b"a+b".to_vec()));
        assert_eq!(run(&mut c, b"Hi Mom -+Jjo--!"), (15, Ok(0), "Hi Mom -☺-!".as_bytes().to_vec()));
        assert_eq!(run(&mut c, b"+2D3eAQ-"), (8, Ok(0), "\u{1F601}".as_bytes().to_vec()));
        // A direct byte ends base64 and is read again; leftover one bits are EILSEQ there (probed).
        assert_eq!(run(&mut c, b"+Jjo.x"), (6, Ok(0), "☺.x".as_bytes().to_vec()));
        assert_eq!(run(&mut c, b"+Jjr-"), (4, Err(Errno::EILSEQ), "☺".as_bytes().to_vec()));
        c.reset();
        // A lone '+' at the end waits for more.
        let mut out = [0u8; 8];
        let o = c.convert(b"a+", &mut out, &Locale::C);
        assert_eq!((o.read, o.result), (1, Err(Errno::EINVAL)));
    }

    /// No spec clause (probed): surrogate errors are reported at the mark; `//IGNORE` resumes
    /// after the byte there, outside base64, or drops a lone low surrogate.
    #[test]
    fn utf7_surrogate_errors_report_at_the_mark() {
        let mut c = conv(Codec::Utf7, Codec::Utf8, false, false);
        assert_eq!(run(&mut c, b"+3gE-").0, 0);
        c.reset();
        assert_eq!(run(&mut c, b"a+3gE-"), (1, Err(Errno::EILSEQ), b"a".to_vec()));
        c.reset();
        assert_eq!(run(&mut c, b"+2D0AYQ").0, 4);
        let mut ig = conv(Codec::Utf7, Codec::Utf8, true, false);
        assert_eq!(run(&mut ig, b"+2D3YPd4B-"), (10, Err(Errno::EILSEQ), b"Pd4B-".to_vec()));
        ig.reset();
        assert_eq!(run(&mut ig, b"+2D0AYQ"), (7, Err(Errno::EILSEQ), b"YQ".to_vec()));
        // A low surrogate alone is a character: UTF-8 refuses it (above), UTF-7 carries it (probed).
        let mut u = conv(Codec::Utf7, Codec::Utf7, false, false);
        assert_eq!(run(&mut u, b"a+3gE-"), (6, Ok(0), b"a+3gE-".to_vec()));
        // A pair the target lacks is reported before its high surrogate (probed).
        let mut l = conv(Codec::Utf7, Codec::Iso2022Jp, false, false);
        assert_eq!(run(&mut l, b"a+2D3eAQ-"), (1, Err(Errno::EILSEQ), b"a".to_vec()));
    }

    /// RFC 2152: the encoder's direct set, `+-`, and `-` only where the next byte needs it.
    #[test]
    fn utf7_encoder_closes_base64_as_needed() {
        let mut c = conv(Codec::Utf8, Codec::Utf7, false, false);
        assert_eq!(run(&mut c, "a+b".as_bytes()).2, b"a+-b");
        assert_eq!(run(&mut c, "☺ x".as_bytes()).2, b"+Jjo x");
        assert_eq!(run(&mut c, "☺x".as_bytes()).2, b"+Jjo-x");
        assert_eq!(run(&mut c, "☺".as_bytes()).2, b"+Jjo-");
        assert_eq!(run(&mut c, "\u{1F601}".as_bytes()).2, b"+2D3eAQ-");
        assert_eq!(run(&mut c, "!~".as_bytes()).2, b"+ACEAfg-");
        // `+` inside base64 is base64 (probed).
        assert_eq!(run(&mut c, "☺+".as_bytes()).2, b"+JjoAKw-");
        // Room for less than a character (`+Jj`, the last bits kept): nothing written.
        let mut out = [0u8; 2];
        let o = c.convert("☺".as_bytes(), &mut out, &Locale::C);
        assert_eq!((o.written, o.result), (0, Err(Errno::E2BIG)));
    }

    /// RFC 3501 section 5.1.3: `&` shifts, `,` replaces `/`, `-` always closes.
    #[test]
    fn utf7_imap_round_trip() {
        let mut c = conv(Codec::Utf8, Codec::Utf7Imap, false, false);
        assert_eq!(run(&mut c, "~peter/mail/台北/日本語&x".as_bytes()).2, b"~peter/mail/&U,BTFw-/&ZeVnLIqe-&-x");
        let mut d = conv(Codec::Utf7Imap, Codec::Utf8, false, false);
        assert_eq!(run(&mut d, b"~peter/mail/&U,BTFw-/&ZeVnLIqe-&-x").2, "~peter/mail/台北/日本語&x".as_bytes());
        assert_eq!(run(&mut d, b"&U/A-").1, Err(Errno::EILSEQ));
    }

    /// The shift states survive the descriptor's words.
    #[test]
    fn shift_state_round_trips_through_the_words() {
        let mut c = conv(Codec::Utf7, Codec::Iso2022Jp, false, false);
        c.state.dec = d_pack(10, 0x3FF, Some(0x155));
        c.state.enc = KANJI;
        let back = Conv::from_words(c.to_words(), &|_| unreachable!()).unwrap();
        assert_eq!(back, c);
    }
}
