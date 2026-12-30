//! Wide-oriented stream layer (§12.10; D-12.14, D-12.27..D-12.30).

use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use niji::error::{Errno, KResult};
use niji::locale::Locale;
use niji::stream::{Role, RESERVE};
use niji::text::{self, Decoded, Encoding, MbState};

use super::read::{getc_raw, ungetc_raw};
use super::{
    Codec, Env, Ext, FILE_WORDS, Kind, Wide, byte_oriented, get, load, low_int, set, store,
    with_low_int, word, write_raw,
};

/// A wide operation makes an undecided stream wide-oriented, converting with `enc` (the
/// calling thread's locale encoding) from then on. On a byte-oriented stream it fails
/// (D-12.14): `false`.
pub fn wide_oriented(file: &[AtomicUsize], ext: &mut Ext, enc: Encoding) -> bool {
    let Some(w) = file.get(word::MODE) else { return false };
    let v = w.load(Relaxed);
    match low_int(v) {
        0 => w.store(with_low_int(v, 1), Relaxed),
        m if m < 0 => return false,
        _ => {}
    }
    if ext.wide.codec == Codec::Unset {
        ext.wide.codec = Codec::Text(enc);
    }
    true
}

/// Make a fresh stream wide-oriented on `codec` (`open_wmemstream`, `fopen`'s `,ccs=`).
pub fn set_wide(file: &[AtomicUsize], ext: &mut Ext, codec: Codec) {
    set(file, word::MODE, with_low_int(get(file, word::MODE), 1));
    ext.wide.codec = codec;
}

/// The charset of a mode's `,ccs=` (as written; `None` without one).
pub fn mode_charset(mode: &[u8]) -> Option<&[u8]> {
    let at = mode.iter().position(|&c| c == b',')?;
    let rest = mode.get(at + 1..)?;
    let rest = rest.strip_prefix(b" ").unwrap_or(rest);
    rest.strip_prefix(b"ccs=")
}

impl Wide {
    /// Forget the characters given back and a partial character (a seek, a purge).
    pub(super) fn forget_input(&mut self) {
        self.back_len = 0;
        self.decode = MbState::INITIAL;
        self.last = None;
        self.pending_len = 0;
        self.partial = 0;
    }

    /// The bytes read but not yet delivered: the characters given back (by their encoded
    /// length) and a partial character.
    #[inline(always)]
    pub(super) fn back_bytes(&self) -> usize {
        // Nothing given back (every byte stream, most wide ones): inline early-out skips the
        // out-of-line walk (saving ~27 instructions in `fseek(SEEK_CUR)` and ~23 in `ftell`).
        if self.back_len == 0 {
            return self.partial + self.pending_len;
        }
        self.back_bytes_walk()
    }

    #[inline(never)]
    fn back_bytes_walk(&self) -> usize {
        let back: usize = self.back.iter().take(self.back_len).map(|&c| self.encoded_len(c)).sum();
        back + self.partial + self.pending_len
    }

    fn encoded_len(&self, c: u32) -> usize {
        match self.codec {
            Codec::Text(enc) => text::encode(c, enc, &mut [0u8; 16]).unwrap_or(1),
            Codec::Units => 4,
            Codec::Charset { mut enc, convert, .. } => (convert.0)(&mut enc, &c.to_le_bytes(), &mut [0u8; 16], &Locale::C).written,
            Codec::Unset => 0,
        }
    }
}

fn set_error(file: &[AtomicUsize], ext: &mut Ext) {
    load(file, ext);
    ext.state.err = true;
    store(file, ext);
}

/// `fgetwc`: the next wide character, `None` at end of input (an incomplete character there
/// included, unless it began the input read last: then `EILSEQ`, D-12.29). An invalid sequence is `EILSEQ` with the
/// error indicator set, its bytes (from the first) left unread. On a byte-oriented stream, `None`.
pub fn getwc<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, enc: Encoding) -> KResult<Option<u32>> {
    if let Some(c) = getwc_front(env, file, ext) {
        return Ok(Some(c));
    }
    getwc_slow(env, file, ext, enc)
}

/// The front path of [`getwc`] (D-12.30): a stream already wide-oriented on a
/// UTF-8, ASCII or ISO-8859-1 locale encoding (`Codec::Text`) gets the last character given back
/// (`ungetwc`), if any; else, reading, with no partial character, whose read window holds the
/// whole next character, that character decoded in place from the window, its bytes consumed. That is the character the
/// general path ([`getwc_slow`]) returns byte by byte: the window's bytes are the ones
/// [`niji::stream::State::getc`] hands out, a byte in the window never refills or flushes the line-buffered
/// streams and changes no indicator, the conversion state is the initial one whenever no
/// partial character is held, and the decoder gives the same answer for the bytes at once
/// ([`text::decode_utf8_initial`]). `None` (nothing touched) for anything else: a character
/// cut by the window's end, an invalid sequence, an empty window, a charmap or `,ccs=` codec;
/// the general path then decides. `_IO_read_ptr` and `_IO_read_end` move together (the
/// published window of a wide stream stays closed at the position, D-12.19).
/// `ext` is a record [`Env::record`] accepted for this `FILE`; the caller holds the lock or
/// needs none.
#[inline(always)]
pub fn getwc_front<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> Option<u32> {
    let words = file.get(..FILE_WORDS)?;
    if low_int(get(words, word::MODE)) <= 0 {
        return None;
    }
    let Codec::Text(enc) = ext.wide.codec else { return None };
    if let Some(i) = ext.wide.back_len.checked_sub(1) {
        // A character given back comes first, as on the general path.
        let c = ext.wide.back.get(i).copied()?;
        ext.wide.back_len = i;
        ext.wide.last = Some(c);
        return Some(c);
    }
    let b = ext.buf;
    if ext.wide.partial != 0 || b == 0 || ext.state.role() != Role::Reading || ext.kind == Kind::Closed {
        return None;
    }
    // As [`load`]: the position from `_IO_read_ptr`; the window ends at the engine's end of data
    // inside the buffer (an `_IO_read_ptr` past it leaves the window empty: the general path).
    let at = get(words, word::READ_PTR).wrapping_sub(b);
    let win = env.bytes(b, ext.buf_len).get(at..ext.state.rend.min(ext.buf_len))?;
    let (c, n) = decode_front(win, enc)?;
    let to = at + n;
    set(words, word::READ_PTR, b + to);
    set(words, word::READ_END, b + to);
    ext.state.rpos = to;
    ext.wide.last = Some(c);
    Some(c)
}

/// One whole character of `enc` from the start of `win`, and its length; `None` when `win`
/// does not begin with one (empty, cut short, invalid) or `enc` is a charmap.
#[inline(always)]
fn decode_front(win: &[u8], enc: Encoding) -> Option<(u32, usize)> {
    let &b0 = win.first()?;
    match enc {
        Encoding::Ascii if b0 < 0x80 => Some((u32::from(b0), 1)),
        Encoding::Latin1 => Some((u32::from(b0), 1)),
        Encoding::Utf8 if b0 < 0x80 => Some((u32::from(b0), 1)),
        Encoding::Utf8 => match text::decode_utf8_initial(|i| win.get(i).copied()) {
            (Decoded::Char(c, n), _) => Some((c, n)),
            _ => None,
        },
        _ => None,
    }
}

/// [`getwc`] past its front path ([`getwc_front`]): the general path, unchanged.
#[inline(never)]
// TIER(stdio_compat::getwc): out-of-line general wide-char read past getwc_front.
pub fn getwc_slow<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, enc: Encoding) -> KResult<Option<u32>> {
    if !wide_oriented(file, ext, enc) {
        return Ok(None);
    }
    let c = getwc_inner(env, file, ext)?;
    ext.wide.last = c;
    Ok(c)
}

fn getwc_inner<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<Option<u32>> {
    if ext.wide.back_len > 0 {
        ext.wide.back_len -= 1;
        return Ok(ext.wide.back.get(ext.wide.back_len).copied());
    }
    match ext.wide.codec {
        Codec::Units => {
            let mut u = [0u8; 4];
            for slot in &mut u {
                match getc_raw(env, file, ext)? {
                    Some(b) => *slot = b,
                    None => return Ok(None),
                }
            }
            Ok(Some(u32::from_ne_bytes(u)))
        }
        Codec::Text(enc) => loop {
            // At end of file a partial character's bytes go back unread (D-12.28).
            let Some(b) = getc_raw(env, file, ext)? else { return end_of_input(env, file, ext) };
            let mut st = ext.wide.decode;
            match text::decode(&mut st, &[b], enc) {
                Decoded::Char(c, _) => {
                    ext.wide.decode = MbState::INITIAL;
                    ext.wide.partial = 0;
                    return Ok(Some(c));
                }
                Decoded::Null => {
                    ext.wide.decode = MbState::INITIAL;
                    ext.wide.partial = 0;
                    return Ok(Some(0));
                }
                Decoded::Incomplete => {
                    ext.wide.decode = st;
                    if ext.wide.partial == 0 {
                        ext.wide.fresh = ext.state.rpos == RESERVE + 1;
                    }
                    if let Some(slot) = ext.wide.pending.get_mut(ext.wide.partial) {
                        *slot = b;
                    }
                    ext.wide.partial += 1;
                }
                Decoded::Invalid | Decoded::Continuation(_) => {
                    let n = ext.wide.partial;
                    if let Some(slot) = ext.wide.pending.get_mut(n) {
                        *slot = b;
                    }
                    ext.wide.decode = MbState::INITIAL;
                    ext.wide.partial = 0;
                    return invalid_sequence(env, file, ext, n + 1);
                }
            }
        },
        Codec::Charset { mut dec, enc, convert } => loop {
            let Some(b) = getc_raw(env, file, ext)? else { return end_of_input(env, file, ext) };
            let lead = ext.state.rpos == RESERVE + 1;
            let w = &mut ext.wide;
            if w.pending_len == 0 {
                w.fresh = lead;
            }
            let Some(slot) = w.pending.get_mut(w.pending_len) else {
                w.pending_len = 0;
                set_error(file, ext);
                return Err(Errno::EILSEQ);
            };
            *slot = b;
            w.pending_len += 1;
            let mut out = [0u8; 4];
            let o = (convert.0)(&mut dec, w.pending.get(..w.pending_len).unwrap_or(&[]), &mut out, &Locale::C);
            // The descriptor keeps the byte order a BOM chose.
            w.codec = Codec::Charset { dec, enc, convert };
            if o.written == 4 {
                w.pending_len = 0;
                return Ok(Some(u32::from_le_bytes(out)));
            }
            match o.result {
                // A BOM: consumed, nothing to deliver.
                Ok(_) if o.read == w.pending_len => w.pending_len = 0,
                Err(Errno::EINVAL) | Ok(_) => {}
                Err(_) => {
                    let n = w.pending_len;
                    w.pending_len = 0;
                    return invalid_sequence(env, file, ext, n);
                }
            }
        },
        Codec::Unset => Err(Errno::EINVAL),
    }
}

/// An invalid sequence, its `n` bytes read so far in `ext.wide.pending`: they go back to the
/// stream, so a byte read returns its first byte and the bytes after it in order, and a wide
/// read meets it again (D-12.27); `EILSEQ` with the error indicator. A sequence cut short by a
/// byte that cannot continue it keeps its leading bytes this way, as a single invalid byte does.
#[cold]
#[inline(never)]
fn invalid_sequence<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, n: usize) -> KResult<Option<u32>> {
    let seq = ext.wide.pending;
    for &b in seq.get(..n).unwrap_or(&seq).iter().rev() {
        ungetc_raw(env, file, ext, b)?;
    }
    set_error(file, ext);
    Err(Errno::EILSEQ)
}

/// End of input, `WEOF`. Inside a character (its bytes read so far: `partial` of
/// `Codec::Text`, `pending_len` of `Codec::Charset`, in `ext.wide.pending`), the conversion
/// state is reset, and then (D-12.29):
/// * the character's first byte began the buffer's latest fill (`ext.wide.fresh`: no buffered
///   input was left when the read reached it): its bytes are consumed, `EILSEQ` with the error
///   indicator, the end-of-file indicator clear; the position includes them;
/// * otherwise they go back to the stream: a byte read returns them, the position excludes
///   them, and a wide read after more input arrives decodes them again; the end-of-file
///   indicator stays set (D-12.28).
#[cold]
#[inline(never)]
fn end_of_input<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<Option<u32>> {
    let n = ext.wide.partial + ext.wide.pending_len;
    if n == 0 {
        return Ok(None);
    }
    ext.wide.decode = MbState::INITIAL;
    ext.wide.partial = 0;
    ext.wide.pending_len = 0;
    if ext.wide.fresh {
        ext.wide.fresh = false;
        load(file, ext);
        ext.state.eof = false;
        ext.state.err = true;
        store(file, ext);
        return Err(Errno::EILSEQ);
    }
    let seq = ext.wide.pending;
    for &b in seq.get(..n).unwrap_or(&seq).iter().rev() {
        ungetc_raw(env, file, ext, b)?;
    }
    load(file, ext);
    ext.state.eof = true;
    store(file, ext);
    Ok(None)
}

/// `ungetwc`: give `c` back (up to [`super::WIDE_BACK`] characters); clears the end-of-file indicator.
pub fn ungetwc(file: &[AtomicUsize], ext: &mut Ext, c: u32, enc: Encoding) -> KResult<()> {
    if !wide_oriented(file, ext, enc) {
        return Err(Errno::EINVAL);
    }
    let slot = ext.wide.back.get_mut(ext.wide.back_len).ok_or(Errno::EAGAIN)?;
    *slot = c;
    ext.wide.back_len += 1;
    load(file, ext);
    ext.state.eof = false;
    store(file, ext);
    Ok(())
}

/// `_IO_sungetwc`: give back the last character read.
pub fn unget_last_wide(file: &[AtomicUsize], ext: &mut Ext, enc: Encoding) -> KResult<u32> {
    let c = ext.wide.last.take().ok_or(Errno::EINVAL)?;
    ungetwc(file, ext, c, enc).map(|()| c)
}

/// `fputwc`: write `c` converted by the stream's codec; a character the encoding cannot
/// represent is `EILSEQ` with the error indicator set. On a byte-oriented stream, `EINVAL`.
pub fn putwc<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, c: u32, enc: Encoding) -> KResult<()> {
    if !wide_oriented(file, ext, enc) {
        return Err(Errno::EINVAL);
    }
    let mut b = [0u8; 16];
    let n = match ext.wide.codec {
        Codec::Text(enc) => match text::encode(c, enc, &mut b) {
            Some(n) => n,
            None => {
                set_error(file, ext);
                return Err(Errno::EILSEQ);
            }
        },
        Codec::Units => {
            if let Some(d) = b.get_mut(..4) {
                d.copy_from_slice(&c.to_ne_bytes());
            }
            4
        }
        Codec::Charset { dec, mut enc, convert } => {
            let o = (convert.0)(&mut enc, &c.to_le_bytes(), &mut b, &Locale::C);
            // The descriptor remembers that it wrote a BOM.
            ext.wide.codec = Codec::Charset { dec, enc, convert };
            if o.result.is_err() {
                set_error(file, ext);
                return Err(Errno::EILSEQ);
            }
            o.written
        }
        Codec::Unset => return Err(Errno::EINVAL),
    };
    let t = write_raw(env, file, ext, b.get(..n).unwrap_or(&[]));
    t.error.map_or(Ok(()), Err)
}

/// Diagnostic text (`perror`, `err`, `error`): through the codec of a wide-oriented stream (the
/// bytes decoded in `enc`, invalid ones skipped); otherwise as bytes, making an undecided
/// stream byte-oriented only if `orient`.
pub fn write_text<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, data: &[u8], orient: bool, enc: Encoding) -> KResult<()> {
    let mode = low_int(get(file, word::MODE));
    if mode > 0 {
        let mut i = 0;
        while i < data.len() {
            match text::decode(&mut { MbState::INITIAL }, data.get(i..).unwrap_or(&[]), enc) {
                Decoded::Char(c, n) => {
                    putwc(env, file, ext, c, enc)?;
                    i += n.max(1);
                }
                _ => i += 1,
            }
        }
        return Ok(());
    }
    if orient {
        byte_oriented(file);
    }
    write_raw(env, file, ext, data).error.map_or(Ok(()), Err)
}

/// `fgetws`: at most `out.len() - 1` wide characters, stopping after a newline, then a null
/// one. The count stored before the null; `None` if end of input came before any; an error
/// is reported as such.
pub fn getws_into<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, out: &mut [i32], enc: Encoding) -> KResult<Option<usize>> {
    let room = out.len().saturating_sub(1);
    if room == 0 {
        return Ok(None);
    }
    let mut n = 0;
    while n < room {
        match getwc(env, file, ext, enc)? {
            Some(c) => {
                if let Some(slot) = out.get_mut(n) {
                    *slot = i32::from_ne_bytes(c.to_ne_bytes());
                }
                n += 1;
                if c == u32::from(b'\n') {
                    break;
                }
            }
            None => break,
        }
    }
    if let Some(t) = out.get_mut(n) {
        *t = 0;
    }
    Ok((n > 0 || room == 0).then_some(n))
}
