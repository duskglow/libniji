//! Byte input, read/write front-path helpers, line and record reading, positioning, and stream
//! control (`<stdio.h>`, `<stdio_ext.h>`, §12).

use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use niji::error::{Errno, KResult};
use niji::stream::{Policy, Role, Transfer, Whence, RESERVE};
use niji::text::Encoding;
use niji_kernel::sys::Sys;

use super::cookie::{
    cookie_flush, cookie_getc, cookie_read, cookie_read_line_into, cookie_read_until, cookie_seek,
    cookie_tell, cookie_ungetc, cookie_window, maybe_flush_lbf,
};
use super::mem::grow_tell;
use super::wide::wide_oriented;
use super::{
    EOF_SEEN, ERR_SEEN, Env, Ext, FILE_WORDS, Kind, Live, USER_LOCK, byte_access, byte_oriented,
    fd_of, get, load, low_int, pos_after_read, run, set, store, store_read, store_read_words, word,
};

/// Whether reading from this stream first flushes the line-buffered streams (ISO C).
pub(super) fn input_flushes(ext: &Ext) -> bool {
    ext.state.policy != Policy::Full && (ext.state.role() != Role::Reading || ext.state.rpos >= ext.state.rend)
}

/// `fgetc` and `__uflow`: the next byte, `None` at end of input (a wide-oriented stream's next
/// byte too, D-12.27).
/// Runs the engine only; the refill path ([`refill`]) is the caller's to try first, before
/// its locking plumbing, so a first read (no buffer) pays nothing for it here.
pub fn getc<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<Option<u8>> {
    byte_access(file);
    getc_raw(env, file, ext)
}

/// The refill path of [`getc`]: a byte-oriented, fully buffered, readable descriptor
/// stream with its buffer in place, not writing, and an empty read window gets one `read(2)`
/// straight into the buffer, the read window and indicators published as [`run`] would (its
/// [`store_read`] case: the buffer kept, no write role before or after), and the first byte.
/// Exactly what the engine does for that stream ([`niji::stream::State::getc`]: enter reading, fill, take one
/// byte), minus the engine's plumbing (buffer check, load, dyn backing, closure). `None`: not
/// such a stream; nothing was touched and the caller takes the engine's way ([`getc`]).
/// `ext` is a record [`Env::record`] accepted for this `FILE`; the caller holds the lock or
/// needs none (as for [`get_front`]).
#[inline(always)]
pub fn refill<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> Option<KResult<Option<u8>>> {
    let words = file.get(..FILE_WORDS)?;
    let Kind::Fd(fd) = ext.kind else { return None };
    let (b, len) = (ext.buf, ext.buf_len);
    let s = &mut ext.state;
    if b == 0 || s.policy != Policy::Full || !s.readable || s.role() == Role::Writing || low_int(get(words, word::MODE)) >= 0 {
        return None;
    }
    // As [`load`]: bytes left in the window (C code may have moved `_IO_read_ptr`) are the
    // engine's to hand out.
    if s.role() == Role::Reading && get(words, word::READ_PTR).wrapping_sub(b) < s.rend {
        return None;
    }
    let flags = get(words, word::FLAGS);
    if flags & EOF_SEEN != 0 {
        // Sticky end of input: the general path answers without reading.
        return None;
    }
    s.eof = false;
    s.err = flags & ERR_SEEN != 0;
    s.begin_reading();
    let (r, first) = env.with_bytes_mut(b, len, |buf| {
        let r = env.sys().read(fd_of(fd), buf.get_mut(RESERVE..).unwrap_or(&mut []));
        let first = buf.get(RESERVE).copied();
        (r, first)
    });
    // As [`Live`] and [`niji::stream::State::fill`] would: track the offset, note where the window ends.
    pos_after_read(&mut ext.pos, &mut ext.pos_known, &r);
    s.mark_window(if ext.pos_known { Some(ext.pos) } else { None }, &r, len);
    let r = match r {
        Ok(0) => {
            s.eof = true;
            Ok(None)
        }
        Ok(n) => {
            s.rend = RESERVE + n.min(len.saturating_sub(RESERVE));
            match first {
                Some(c) => {
                    s.rpos = RESERVE + 1;
                    // The indicators did not change: only the two window words go out.
                    set(words, word::READ_PTR, b + s.rpos);
                    set(words, word::READ_END, b + s.rend);
                    return Some(Ok(Some(c)));
                }
                None => Err(Errno::EINVAL),
            }
        }
        Err(e) => {
            s.err = true;
            Err(e)
        }
    };
    store_read_words(words, ext);
    Some(r)
}

/// The next byte, whatever the orientation (the wide layer's input).
pub(super) fn getc_raw<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<Option<u8>> {
    // A fully buffered stream never flushes the others first ([`input_flushes`]), so
    // only the other policies need the window before [`run`] loads it.
    if ext.state.policy != Policy::Full {
        load(file, ext);
        maybe_flush_lbf(env, file, ext);
    }
    if matches!(ext.kind, Kind::Cookie(_)) {
        return cookie_getc(env, file, ext);
    }
    run(env, file, ext, |s, b, back| s.getc(b, back))?
}

/// The read window lent to scanf (D-12.37): the bytes read ahead and not
/// consumed, pushed-back ones first, in the stream's buffer; when there are none, the window is
/// refilled first, exactly as [`getc`] would before taking a byte (the line-buffered streams
/// flushed first, end of input sticky, a read error set on the stream and returned). Empty at
/// end of input. Valid while the caller holds the stream's lock and makes no other call on the
/// stream; [`consume_window`] then takes the bytes used. Byte access orients the stream.
pub fn lend_window<'a, E: Env>(env: &'a E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<&'a [u8]> {
    byte_access(file);
    if ext.buf != 0 {
        load(file, ext);
        let s = &ext.state;
        if s.role() == Role::Reading && s.rpos < s.rend {
            return Ok(env.bytes(ext.buf, ext.buf_len).get(s.rpos..s.rend).unwrap_or(&[]));
        }
    }
    if ext.state.policy != Policy::Full {
        load(file, ext);
        maybe_flush_lbf(env, file, ext);
    }
    let n = if matches!(ext.kind, Kind::Cookie(_)) {
        cookie_window(env, file, ext)?
    } else {
        run(env, file, ext, |s, b, back| s.window(b, back))??
    };
    let at = ext.state.rpos;
    Ok(env.bytes(ext.buf, ext.buf_len).get(at..at.saturating_add(n)).unwrap_or(&[]))
}

/// Take the first `n` bytes of the window [`lend_window`] lent (no more than it holds), and
/// publish the read position.
pub fn consume_window(file: &[AtomicUsize], ext: &mut Ext, n: usize) {
    if n == 0 || ext.buf == 0 {
        return;
    }
    let s = &mut ext.state;
    s.rpos = s.rpos.saturating_add(n).min(s.rend);
    store_read(file, ext);
}

/// `fread`: bytes into `out`.
pub fn read<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, out: &mut [u8]) -> Transfer {
    byte_access(file);
    load(file, ext);
    let was_reading = ext.state.role() == Role::Reading;
    match read_direct(env, ext, out) {
        Direct::Done(t) => {
            // A whole direct transfer on a stream already in the read role changes
            // nothing `store_read` publishes (the window stays empty, no indicator was set: an
            // end of input or an error stops short of `out.len()`), so the store is skipped.
            if !(was_reading && t.done == out.len()) {
                store_read(file, ext);
            }
            t
        }
        d => read_general(env, file, ext, out, d),
    }
}

/// [`read`] past its direct path (out of line, so that the direct path's caller needs no frame
/// for the engine's set-up): the engine reads the rest.
#[inline(never)]
fn read_general<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, out: &mut [u8], d: Direct) -> Transfer {
    let done = match d {
        Direct::Done(t) => return t,
        Direct::Part(n) => {
            store_read(file, ext);
            n
        }
        Direct::No => 0,
    };
    let Some(rest) = out.get_mut(done..) else { return Transfer { done, error: None } };
    maybe_flush_lbf(env, file, ext);
    let t = if matches!(ext.kind, Kind::Cookie(_)) {
        cookie_read(env, file, ext, rest)
    } else {
        run(env, file, ext, |s, b, back| s.read(b, back, rest)).unwrap_or_else(|e| Transfer { done: 0, error: Some(e) })
    };
    Transfer { done: done + t.done, error: t.error }
}

/// What [`read_direct`] did.
enum Direct {
    /// It does not apply: nothing was read and nothing changed.
    No,
    /// These first bytes were read; what is left is shorter than the buffer, and the engine
    /// ([`niji::stream::State::read`]) takes over, exactly where its own loop would.
    Part(usize),
    /// The whole transfer.
    Done(Transfer),
}

/// The `fread` direct path: a request at least as large as the buffer on a fully
/// buffered stream that is already set up, with nothing read ahead, goes from the backing
/// straight into `out` without the engine's set-up (`ensure_buffer`, a second [`load`], the
/// window store). It makes the backing calls, and leaves the state, that [`niji::stream::State::read`] would:
/// the same direct reads while the rest is at least as large as the buffer, end of input and
/// errors as its loop sets them (the indicators; a read error is returned with the bytes moved
/// before it), a stream that was idle left in the read role with an empty window. Only for a
/// fully buffered stream, so that no line-buffered flush ([`input_flushes`]) is due. `ext` was
/// just [`load`]ed; the caller publishes the state ([`store_read`]: no write role on either side).
#[inline(always)]
fn read_direct<E: Env>(env: &E, ext: &mut Ext, out: &mut [u8]) -> Direct {
    let cap = ext.buf_len.saturating_sub(RESERVE);
    let s = &mut ext.state;
    if ext.buf == 0 || cap == 0 || out.len() < cap || s.eof || s.policy != Policy::Full || !s.readable || matches!(ext.kind, Kind::Closed | Kind::Cookie(_)) {
        return Direct::No;
    }
    match s.role() {
        Role::Reading if s.rpos >= s.rend => {}
        Role::Idle => s.begin_reading(),
        _ => return Direct::No,
    }
    // The backing moves past the (empty) window without it: a later seek must not count from the
    // window's end (D-12.22, [`niji::stream::State::win_known`]).
    s.win_known = false;
    // A descriptor backing is read here without the `Backing` dispatch; the first
    // read takes the whole request, the loop runs only after a short read. The same reads,
    // indicators, results and position tracking (D-12.22) as the general loop below.
    if let Kind::Fd(fd) = ext.kind {
        let mut done = 0usize;
        while let Some(rest) = out.get_mut(done..) {
            let r = env.sys().read(fd_of(fd), rest);
            pos_after_read(&mut ext.pos, &mut ext.pos_known, &r);
            match r {
                Ok(0) => {
                    s.eof = true;
                    return Direct::Done(Transfer { done, error: None });
                }
                Ok(n) => done += n,
                Err(e) => {
                    s.err = true;
                    return Direct::Done(Transfer { done, error: Some(e) });
                }
            }
            if out.len().saturating_sub(done) < cap {
                break;
            }
        }
        return if done == out.len() { Direct::Done(Transfer { done, error: None }) } else { Direct::Part(done) };
    }
    // D-12.22 (merged with stdio-seekwin): direct reads keep the descriptor position current like the engine's.
    let mut live = Live { env, kind: &mut ext.kind, pos: &mut ext.pos, pos_known: &mut ext.pos_known };
    let mut done = 0usize;
    while let Some(rest) = out.get_mut(done..).filter(|r| r.len() >= cap) {
        match s.read_backing(&mut live, rest) {
            Ok(0) => return Direct::Done(Transfer { done, error: None }),
            Ok(n) => done += n,
            Err(e) => return Direct::Done(Transfer { done, error: Some(e) }),
        }
    }
    if done == out.len() { Direct::Done(Transfer { done, error: None }) } else { Direct::Part(done) }
}

/// The front path of byte output (P5, P5b; D-12.19): when `data` fits in the published write
/// window, copy it there and advance `_IO_write_ptr`; whether it applied. By the window-closed
/// invariant ([`store`]) an open window means a set-up, byte-oriented, fully buffered stream
/// that is writing, so no other state is consulted; the one bound is that the bytes land inside
/// the stream's own buffer (`ptr - buf < len`), whatever the window words say. Anything else (a
/// closed or full window) is left to [`super::putc`] and [`super::write`], so the answers and side effects
/// stay theirs. `ext` is a record [`Env::record`] accepted for this `FILE`; the caller holds the
/// stream's lock or needs none, and `p` is `_IO_write_ptr` as [`window_room`] read it then.
#[inline(always)]
pub fn put_front<E: Env>(env: &E, file: &[AtomicUsize], ext: &Ext, data: &[u8], p: usize) -> bool {
    if ext.buf == 0 {
        return false;
    }
    let at = p.wrapping_sub(ext.buf);
    if env.write_front_bytes(ext.buf, ext.buf_len, at, data, false) {
        set(file, word::WRITE_PTR, p + data.len());
        true
    } else {
        false
    }
}

/// [`put_front`] for 1 to [`FRONT_INLINE`] bytes only, with no call in it: false, with nothing
/// done, for any other length. The locked leaves bound their data before taking the lock, but
/// the compiler does not carry that bound into [`front_copy`], whose `memcpy` call for longer
/// data would otherwise give the `fputs` locked leaf a stack frame.
#[inline(always)]
// TIER(stdio_compat::put_front): <=FRONT_INLINE write path avoiding memcpy call in locked leaves.
pub fn put_front_short<E: Env>(env: &E, file: &[AtomicUsize], ext: &Ext, data: &[u8], p: usize) -> bool {
    let n = data.len();
    if ext.buf == 0 || n.wrapping_sub(1) >= FRONT_INLINE {
        return false;
    }
    let at = p.wrapping_sub(ext.buf);
    if env.write_front_bytes(ext.buf, ext.buf_len, at, data, true) {
        set(file, word::WRITE_PTR, p + n);
        true
    } else {
        false
    }
}

/// [`put_front_short`]'s copy (`dst` and `data` of one length, 1 to [`FRONT_INLINE`] bytes):
/// as [`front_copy`], the bound taken as given, so neither branch has a call.
#[inline(always)]
// TIER(stdio_compat::front_copy): call-free overlapping copy for 1..=FRONT_INLINE bytes.
pub fn short_copy(dst: &mut [u8], data: &[u8]) {
    const HALF: usize = FRONT_INLINE / 2;
    let n = data.len();
    if n > HALF {
        for at in [0, n.wrapping_sub(HALF)] {
            let end = at.wrapping_add(HALF);
            if let (Some(a), Some(b)) = (dst.get_mut(at..end), data.get(at..end))
                && let (Ok(a), Ok(b)) = (<&mut [u8; HALF]>::try_from(a), <&[u8; HALF]>::try_from(b)) {
                    *a = *b;
                }
        }
    } else {
        niji::mem::copy(dst, data);
    }
}

/// The bytes a front path can copy without a call: [`front_copy`]'s two overlapping 32-byte
/// pieces.
pub const FRONT_INLINE: usize = 64;

/// [`put_front`]'s copy (`dst` and `data` of one length): 33 to [`FRONT_INLINE`] bytes as two
/// overlapping 32-byte pieces, plain loads and stores; anything else as [`niji::mem::copy`]
/// (inline up to 32 bytes, a call beyond). Keeping 33-64 byte lines (e.g. `sort`, `uniq`) inline
/// avoids a `memcpy` call that would force a stack frame on the `fwrite` export.
#[inline(always)]
pub fn front_copy(dst: &mut [u8], data: &[u8]) {
    const HALF: usize = FRONT_INLINE / 2;
    #[inline(always)]
    fn piece(d: &mut [u8], s: &[u8], at: usize) {
        let end = at.wrapping_add(HALF);
        if let (Some(a), Some(b)) = (d.get_mut(at..end), s.get(at..end))
            && let (Ok(a), Ok(b)) = (<&mut [u8; HALF]>::try_from(a), <&[u8; HALF]>::try_from(b)) {
                *a = *b;
            }
    }
    let n = data.len();
    if n > HALF && n <= FRONT_INLINE && dst.len() == n {
        piece(dst, data, 0);
        piece(dst, data, n - HALF);
    } else {
        niji::mem::copy(dst, data);
    }
}

/// `_IO_write_ptr` when the published write window has room for `n` bytes (the front path's
/// first test, before the record is looked at; D-12.19).
#[inline(always)]
pub fn window_room(file: &[AtomicUsize], n: usize) -> Option<usize> {
    let (p, e) = (get(file, word::WRITE_PTR), get(file, word::WRITE_END));
    (p < e && e - p >= n).then_some(p)
}

/// `_IO_read_ptr` when the published read window holds a byte (the read front path's first
/// test, before the record is looked at; D-12.19).
#[inline(always)]
pub fn read_room(file: &[AtomicUsize]) -> Option<usize> {
    let (p, e) = (get(file, word::READ_PTR), get(file, word::READ_END));
    (p < e).then_some(p)
}

/// Advance the published read window to `p` (the trusted getc fast path).
#[inline(always)]
pub fn set_read_ptr(file: &[AtomicUsize], p: usize) {
    set(file, word::READ_PTR, p);
}

/// Advance the published write window to `p` (the trusted putc fast path).
#[inline(always)]
pub fn set_write_ptr(file: &[AtomicUsize], p: usize) {
    set(file, word::WRITE_PTR, p);
}

/// Whether the published `_IO_buf_base` names a buffer: a hint only, so that a stream
/// without one (a first read) skips the refill path's checks; [`refill`] re-checks the record.
#[inline(always)]
pub fn buf_hint(file: &[AtomicUsize]) -> bool {
    get(file, word::BUF_BASE) != 0
}

/// The read front path (D-12.19): on a byte-oriented stream whose published read
/// window holds a byte, take it and advance `_IO_read_ptr`; `None` when it does not apply and
/// [`getc`] must decide. The byte is the one [`getc`] would return: the window is the engine's
/// (`store` publishes `rpos..rend`; pushed-back bytes lie inside it, `ungetc` moves `rpos`
/// back), a byte in the window never flushes the line-buffered streams (`input_flushes`) and
/// changes no indicator. Bounds: the byte lies before the engine's own end of data and inside
/// the stream's buffer, whatever the window words say. No read window is open on a wide stream
/// by this test alone, so the orientation is checked (`_mode < 0`). `ext` is a record
/// [`Env::record`] accepted for this `FILE`; the caller holds the lock or needs none; `p` is
/// `_IO_read_ptr` as [`read_room`] read it then.
#[inline(always)]
pub fn get_front<E: Env>(env: &E, file: &[AtomicUsize], ext: &Ext, p: usize) -> Option<u8> {
    if low_int(get(file, word::MODE)) >= 0 || ext.buf == 0 {
        return None;
    }
    let at = p.wrapping_sub(ext.buf);
    if at >= ext.state.rend {
        return None;
    }
    let b = *env.bytes(ext.buf, ext.buf_len).get(at)?;
    set(file, word::READ_PTR, p + 1);
    Some(b)
}

/// `ungetc`.
pub fn ungetc<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, c: u8) -> KResult<()> {
    byte_access(file);
    ungetc_raw(env, file, ext, c)
}

pub(super) fn ungetc_raw<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, c: u8) -> KResult<()> {
    if matches!(ext.kind, Kind::Cookie(_)) {
        return cookie_ungetc(env, file, ext, c);
    }
    run(env, file, ext, |s, b, back| s.ungetc(b, back, c))?
}

/// `_IO_sungetc` (§12.13): give back the last byte read, which the next read
/// returns again, as `ungetc` of that byte. Only a byte still in the current read window (from
/// `RESERVE` up to the read position) counts as read; anything else (nothing read yet, a
/// writing or idle stream, a wide stream, no buffer) is `EINVAL` and changes nothing. libniji
/// never steps the read position below the window.
pub fn unget_last<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<u8> {
    if !byte_oriented(file) || ext.buf == 0 {
        return Err(Errno::EINVAL);
    }
    load(file, ext);
    if !matches!(ext.state.role(), Role::Reading) || ext.state.rpos <= RESERVE {
        return Err(Errno::EINVAL);
    }
    let at = ext.state.rpos.checked_sub(1).ok_or(Errno::EINVAL)?;
    let b = *env.bytes(ext.buf, ext.buf_len).get(at).ok_or(Errno::EINVAL)?;
    ungetc_raw(env, file, ext, b).map(|()| b)
}

/// `fgets`: at most `out.len() - 1` bytes, stopping after a newline, then a NUL. The bytes
/// stored before the NUL; `None` if end of input or an error came before any byte.
pub fn gets_into<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, out: &mut [u8]) -> KResult<Option<usize>> {
    let room = out.len().saturating_sub(1);
    let mut n = 0;
    // The line is scanned and copied from the window in pieces, one engine run per
    // piece, not per byte. A stream that is not fully buffered reads one window per run, so the
    // line-buffered streams are flushed before every read of the backing, as `getc` does.
    byte_access(file);
    if room > 0 {
        let once = ext.state.policy != Policy::Full;
        while n < room {
            load(file, ext);
            maybe_flush_lbf(env, file, ext);
            let dst = out.get_mut(n..room).unwrap_or(&mut []);
            let step = if matches!(ext.kind, Kind::Cookie(_)) {
                cookie_read_line_into(env, file, ext, b'\n', dst, once)
            } else {
                run(env, file, ext, |s, b, back| s.read_line_into(b, back, b'\n', &|w, c| env.find(w, c), dst, once)).and_then(|r| r)
            };
            match step {
                Ok((k, done)) => {
                    n += k;
                    if done {
                        break;
                    }
                }
                // A read error is NULL even after some bytes (the reference; the bytes stay in
                // `out`, not terminated).
                Err(e) => return Err(e),
            }
        }
    }
    // Nothing stored (end of input first): the buffer is left as it was (the reference).
    if let Some(t) = out.get_mut(n).filter(|_| n > 0 || room == 0) {
        *t = 0;
    }
    Ok((n > 0 || room == 0).then_some(n))
}

/// A record up to and including `delim`, appended to `out` (the library's own line readers:
/// the mount tables, §13.13): the bytes read, 0 at end of input. A read error sets the error
/// indicator, as `getdelim` does.
pub fn read_record<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, delim: u8, out: &mut niji::mem::TryVec<u8>) -> KResult<usize> {
    if !byte_oriented(file) {
        return Ok(0);
    }
    load(file, ext);
    maybe_flush_lbf(env, file, ext);
    let r = if matches!(ext.kind, Kind::Cookie(_)) {
        cookie_read_until(env, file, ext, delim, &mut |piece| out.extend_from_slice(piece))
    } else {
        run(env, file, ext, |s, b, back| s.read_until_with(b, back, delim, &|w, c| env.find(w, c), &mut |piece| out.extend_from_slice(piece)))?
    };
    match r {
        Ok(n) => Ok(n),
        Err(e) => {
            if ext.kind != Kind::Closed {
                ext.state.err = true;
                store(file, ext);
            }
            Err(e)
        }
    }
}

/// The `getdelim` front path (GETDELIM, D-12.19): the record lies whole inside the published
/// read window and fits the caller's buffer as it is. The same window and seal invariants as
/// [`get_front`] (byte-oriented, a byte of the engine's data before `_IO_read_end`, inside the
/// stream's buffer, whatever the window words say); [`Env::find`] scans for `delim` in the
/// window, in one pass with the copy ([`Env::find_copy`]). The record's bytes and a NUL go to
/// `*lineptr` and `_IO_read_ptr` moves past the delimiter: nothing else changes, as with
/// [`getc`] (an in-window byte never flushes a line-buffered stream and sets no indicator).
/// `None`, with nothing consumed (a prefix of the record may be in `*lineptr`, which the general
/// path then writes again), when it does not apply (no delimiter in the window, `*lineptr` null or too small,
/// a wide or unset stream): the general [`getdelim`] decides. `p` is `_IO_read_ptr` as
/// [`read_room`] read it, the lock is held or needed by none.
#[inline(always)]
pub fn getdelim_front<E: Env>(env: &E, file: &[AtomicUsize], ext: &Ext, p: usize, (lineptr, cap_var): (usize, usize), delim: u8, partial: bool) -> Result<usize, Partial> {
    let window: &[u8] = read_window(env, file, ext, p).ok_or(Partial(0))?;
    let buf = env.load_word(lineptr);
    if buf == 0 {
        return Err(Partial(0));
    }
    // The record and its NUL must fit `*n` bytes; more than the window and a NUL is never needed.
    let room = env.load_word(cap_var).min(window.len().saturating_add(1));
    env.with_bytes_mut(buf, room, |dst| {
        if let Some(n) = env.find_copy(window, dst, delim) {
            set(file, word::READ_PTR, p + n);
            return Ok(n);
        }
        // No delimiter in the whole window and all of it fits: the window is the
        // record's first piece. Its bytes are put in place (the scan stored the first `done` of them)
        // and consumed; the general path goes on from there. Not with the error indicator set (the
        // general path fails first) and only when the caller holds the stream (`partial`).
        let n = window.len();
        if partial && n > 0 && room == n.saturating_add(1) && get(file, word::FLAGS) & ERR_SEEN == 0 {
            let done = env.find_copy_done(n).min(n);
            if let (Some(d), Some(s)) = (dst.get_mut(done..n), window.get(done..n)) {
                niji::mem::copy(d, s);
            }
            set(file, word::READ_PTR, p + n);
            return Err(Partial(n));
        }
        Err(Partial(0))
    })
}

/// [`getdelim_front`] did not finish the record. `.0` bytes of it are in `*lineptr` and consumed
/// (the unread window, which held no delimiter); the general path continues after them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Partial(pub usize);

/// [`Env::find_copy`] in two passes: [`Env::find`] over the bytes that fit, then the copy.
#[inline(always)]
pub fn find_copy<E: Env + ?Sized>(env: &E, s: &[u8], d: &mut [u8], c: u8) -> Option<usize> {
    let lim = d.len().checked_sub(1)?;
    let n = env.find(s.get(..lim).unwrap_or(s), c)?.checked_add(1)?;
    niji::mem::copy(d.get_mut(..n)?, s.get(..n)?);
    *d.get_mut(n)? = 0;
    Some(n)
}

/// The engine's unread bytes from `_IO_read_ptr` = `p` on, for the read front paths: `None`
/// on a wide or unset stream or when `p` is not before the engine's own end of data (the
/// window and seal invariants of [`get_front`]; never past the stream's buffer).
#[inline(always)]
fn read_window<'a, E: Env>(env: &'a E, file: &[AtomicUsize], ext: &Ext, p: usize) -> Option<&'a [u8]> {
    if low_int(get(file, word::MODE)) >= 0 || ext.buf == 0 {
        return None;
    }
    let at = p.wrapping_sub(ext.buf);
    if at >= ext.state.rend {
        return None;
    }
    env.bytes(ext.buf, ext.buf_len).get(at..ext.state.rend)
}

/// The `fgets` front path (D-12.19), the mirror of [`getdelim_front`]: the line (up
/// to and including a newline, or `out.len() - 1` bytes, whichever comes first) lies inside
/// the published read window. Its bytes and a NUL go to `out` and `_IO_read_ptr` moves past
/// them; nothing else changes, as with [`getc`] (in-window bytes never flush a line-buffered
/// stream and set no indicator). `None`, with nothing consumed and nothing written, when it
/// does not apply (the window ends first, `out` holds fewer than 2 bytes, a wide or unset
/// stream): [`gets_into`] decides. `p` is `_IO_read_ptr` as [`read_room`] read it, the lock is
/// held or needed by none.
#[inline(always)]
pub fn gets_front<E: Env>(env: &E, file: &[AtomicUsize], ext: &Ext, p: usize, out: &mut [u8]) -> Option<usize> {
    let room = out.len().checked_sub(1)?;
    let window: &[u8] = read_window(env, file, ext, p)?;
    let n = match env.find(window.get(..room).unwrap_or(window), b'\n') {
        Some(i) => i + 1,
        None if window.len() >= room && room > 0 => room,
        None => return None,
    };
    niji::mem::copy(out.get_mut(..n)?, window.get(..n)?);
    *out.get_mut(n)? = 0;
    set(file, word::READ_PTR, p + n);
    Some(n)
}

/// The `fread` front path (D-12.19): all of `out` lies inside the published read
/// window. The bytes go to `out` and `_IO_read_ptr` moves past them; nothing else changes, as
/// with [`get_front`]. `None`, with nothing consumed, when the window holds fewer bytes (or
/// the stream is wide or unset): [`read`] decides. `p` as for [`gets_front`].
#[inline(always)]
pub fn read_front<E: Env>(env: &E, file: &[AtomicUsize], ext: &Ext, p: usize, out: &mut [u8]) -> Option<usize> {
    let window: &[u8] = read_window(env, file, ext, p)?;
    let n = out.len();
    niji::mem::copy(out, window.get(..n)?);
    set(file, word::READ_PTR, p + n);
    Some(n)
}

/// `getdelim`: a record up to and including `delim` into the caller's `malloc` buffer
/// (`*lineptr`, `*n`), grown as needed and terminated. The length, or `None` at end of input.
/// With `prefix` > 0 the front path has already moved the first `prefix` bytes of the record
/// into `*lineptr` ([`Partial`]); the record continues at the stream's position. `None` also
/// when the stream's error indicator is already set: nothing is read and `errno` is not changed.
pub fn getdelim<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, lineptr: usize, cap_var: usize, delim: u8, prefix: usize) -> KResult<Option<usize>> {
    let mut buf = env.load_word(lineptr);
    let mut cap = if buf == 0 { 0 } else { env.load_word(cap_var) };
    let mut len = prefix;
    // Set when the growth of the caller's buffer failed: that error is the result, not a read error.
    let mut grow_failed = false;
    byte_access(file);
    // The error indicator stops a record read before it reads, and the result is -1 with
    // `errno` left as the caller had it: the indicator is the report, no error happens in this
    // call (matching the reference; D-12.1). The bit is read from `_flags`,
    // the word [`load`] takes `ext.state.err` from, so no load is needed here.
    if get(file, word::FLAGS) & ERR_SEEN != 0 {
        return Ok(None);
    }
    // `run` loads the window itself; only the flush test needs it
    // earlier, and a fully buffered stream never flushes before input.
    if ext.state.policy != Policy::Full {
        load(file, ext);
        maybe_flush_lbf(env, file, ext);
    }
    let mut sink = |piece: &[u8]| {
        let Some(need) = len.checked_add(piece.len()).and_then(|x| x.checked_add(1)) else {
            grow_failed = true;
            return Err(Errno::EOVERFLOW);
        };
        if need > cap {
            let ncap = need.max(cap.saturating_mul(2)).max(120);
            let nb = env.realloc(buf, ncap);
            if nb == 0 {
                grow_failed = true;
                return Err(Errno::ENOMEM);
            }
            buf = nb;
            cap = ncap;
            env.store_word(lineptr, buf);
            env.store_word(cap_var, cap);
        }
        env.with_bytes_mut(buf, cap, |dst| {
            if let Some(d) = dst.get_mut(len..len + piece.len()) {
                niji::mem::copy(d, piece);
            }
        });
        len += piece.len();
        Ok(())
    };
    let r = if matches!(ext.kind, Kind::Cookie(_)) {
        cookie_read_until(env, file, ext, delim, &mut sink)
    } else {
        run(env, file, ext, |s, b, back| s.read_until_with(b, back, delim, &|w, c| env.find(w, c), &mut sink))?
    };
    match r {
        Ok(0) if len == 0 => Ok(None),
        Ok(_) => {
            env.with_bytes_mut(buf, cap, |dst| {
                if let Some(t) = dst.get_mut(len) {
                    *t = 0;
                }
            });
            Ok(Some(len))
        }
        Err(e) => {
            if ext.kind != Kind::Closed {
                ext.state.err = true;
                store(file, ext);
            }
            // The bytes read before the error are the record (the reference), the error
            // indicator is set.
            if len == 0 || grow_failed {
                return Err(e);
            }
            env.set_errno(e);
            env.with_bytes_mut(buf, cap, |dst| {
                if let Some(t) = dst.get_mut(len) {
                    *t = 0;
                }
            });
            Ok(Some(len))
        }
    }
}

/// `__fpurge`.
pub fn purge(file: &[AtomicUsize], ext: &mut Ext) {
    load(file, ext);
    ext.state.purge();
    ext.wide.forget_input();
    store(file, ext);
}

/// `fseeko`: the new position.
pub fn seek<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, offset: i64, whence: Whence) -> KResult<u64> {
    // A growing buffer counts a relative seek from what `ftell` says (D-12.14).
    let (offset, whence) = if whence == Whence::Cur && matches!(ext.kind, Kind::Grow(_)) {
        let here = i64::try_from(tell(env, file, ext)?).map_err(|_| Errno::EOVERFLOW)?;
        (here.checked_add(offset).ok_or(Errno::EINVAL)?, Whence::Set)
    } else {
        (offset, whence)
    };
    // A relative seek counts from the logical position, before the characters given back.
    let offset = if whence == Whence::Cur { offset.saturating_sub(i64::try_from(ext.wide.back_bytes()).unwrap_or(i64::MAX)) } else { offset };
    if let Some(at) = seek_window_fd(env, file, ext, offset, whence, false) {
        return Ok(at);
    }
    if matches!(ext.kind, Kind::Cookie(_)) {
        return cookie_seek(env, file, ext, offset, whence, false);
    }
    let r = run(env, file, ext, |s, b, back| s.seek(b, back, offset, whence))??;
    ext.wide.forget_input();
    Ok(r)
}

/// In-window seek of a descriptor stream (D-12.22) without the engine run: the
/// same steps as [`run`] with `State::seek` taking its window path (the buffer is in place and
/// the role is reading, so [`run`] would load, seek the descriptor back to the window end through
/// the backing, and [`store_read`]), minus the backing's dispatch and the closure. `None` when the
/// target is not in a known window: the caller takes the general path, nothing changed.
/// `rewind` also clears the error indicator (end of input is cleared by every seek).
#[inline(always)]
fn seek_window_fd<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, offset: i64, whence: Whence, rewind: bool) -> Option<u64> {
    let Kind::Fd(fd) = ext.kind else { return None };
    if ext.buf == 0 {
        return None;
    }
    load(file, ext);
    let (target, to) = ext.state.window_target(offset, whence)?;
    // `window_target` checked that `win_end` fits a signed offset.
    let end = i64::try_from(ext.state.win_end).unwrap_or(i64::MAX);
    let r = env.sys().lseek(fd_of(fd), end, niji_kernel::uapi::SEEK_SET);
    ext.pos_known = r.is_ok();
    if let Ok(p) = r {
        ext.pos = p;
    }
    ext.state.land_in_window(to);
    if rewind {
        ext.state.err = false;
    }
    store_read(file, ext);
    ext.wide.forget_input();
    Some(target)
}

/// `rewind`: [`seek`] to the start with both indicators cleared, in one engine run (the
/// indicators go out with the window instead of a second update of `_flags`). Errors are not
/// reported; the indicators are cleared whatever happened.
pub fn rewind<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) {
    // In the window, both indicators go out with the read window.
    if seek_window_fd(env, file, ext, 0, Whence::Set, true).is_some() {
        return;
    }
    if matches!(ext.kind, Kind::Cookie(_)) {
        let _ = cookie_seek(env, file, ext, 0, Whence::Set, true);
        return;
    }
    let ran = run(env, file, ext, |s, b, back| {
        let r = s.seek(b, back, 0, Whence::Set);
        s.eof = false;
        s.err = false;
        r
    });
    match ran {
        Ok(Ok(_)) => {
            ext.wide.forget_input();
        }
        Ok(Err(_)) => {}
        Err(_) => clear_indicators(file),
    }
}

/// `ftell` of a reading descriptor stream whose offset is known (D-12.22) without the engine
/// run: the same answer as [`niji::stream::State::tell`] through [`run`] (the
/// known offset less the bytes read ahead, then less the characters given back), with no
/// system call and nothing to store (the window and the indicators do not change). Only the
/// read pointer is read back from the `FILE` words: C code moves it, nothing else here.
/// `None`: another role, an unknown offset or no buffer; the caller takes the general path.
#[inline(always)]
fn tell_window_fd(file: &[AtomicUsize], ext: &mut Ext) -> Option<KResult<u64>> {
    if !matches!(ext.kind, Kind::Fd(_)) || !ext.pos_known || ext.buf == 0 || ext.state.role() != Role::Reading {
        return None;
    }
    ext.state.rpos = get(file, word::READ_PTR).wrapping_sub(ext.buf).min(ext.state.rend);
    let unread = u64::try_from(ext.state.unread()).ok()?;
    let back = u64::try_from(ext.wide.back_bytes()).ok()?;
    Some(ext.pos.checked_sub(unread).ok_or(Errno::EINVAL).and_then(|p| p.checked_sub(back).ok_or(Errno::EIO)))
}

/// `ftello`: on a wide stream, before the characters given back (as their encoded length).
pub fn tell<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<u64> {
    if let Some(r) = tell_window_fd(file, ext) {
        return r;
    }
    if matches!(ext.kind, Kind::Grow(_)) {
        return grow_tell(env, file, ext);
    }
    if matches!(ext.kind, Kind::Cookie(_)) {
        return cookie_tell(env, file, ext);
    }
    let p = run(env, file, ext, |s, _, back| s.tell(back))??;
    p.checked_sub(u64::try_from(ext.wide.back_bytes()).unwrap_or(u64::MAX)).ok_or(Errno::EIO)
}

/// [`tell`]'s answer when it comes from the window ([`tell_window_fd`]) and is
/// not an error, for the library's front path (inlined into the exports, no lock plumbing).
/// `None`: anything else; the caller then goes [`tell`]'s way, which answers the same or reports
/// the error (the only change made here, the read position taken back from the `FILE` words, is
/// the one [`tell`] makes first as well).
#[inline(always)]
pub fn tell_front(file: &[AtomicUsize], ext: &mut Ext) -> Option<u64> {
    tell_window_fd(file, ext)?.ok()
}

/// [`tell_front`] with the conversion state `fgetpos` stores beside the position.
#[inline(always)]
pub fn getpos_front(file: &[AtomicUsize], ext: &mut Ext) -> Option<(u64, [u8; 8])> {
    let p = tell_front(file, ext)?;
    Some((p, ext.wide.decode.to_bytes()))
}

/// `clearerr`.
pub fn clear_indicators(file: &[AtomicUsize]) {
    if let Some(w) = file.get(word::FLAGS) {
        w.fetch_and(!(EOF_SEEN | ERR_SEEN), Relaxed);
    }
}

/// `setvbuf(buf, mode, size)`: sets the buffering policy and optionally a caller buffer
/// (`EINVAL` for an unknown mode). `mode`: 0 `_IOFBF`, 1 `_IOLBF`, 2 `_IONBF`.
pub fn setvbuf<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, user: usize, mode: i32, size: usize) -> KResult<()> {
    let policy = match mode {
        0 => Policy::Full,
        1 => Policy::Line,
        2 => Policy::Unbuffered,
        _ => return Err(Errno::EINVAL),
    };
    load(file, ext);
    // After I/O the buffer is flushed first; read-ahead that cannot be given back to an
    // unseekable backing is discarded so the previous buffer can be detached safely.
    if ext.state.role() != Role::Idle {
        if matches!(ext.kind, Kind::Cookie(_)) {
            cookie_flush(env, file, ext)?;
            if ext.kind == Kind::Closed {
                return Err(Errno::EBADF);
            }
        } else {
            run(env, file, ext, |s, b, back| s.flush(b, back))??;
        }
        if ext.state.role() != Role::Idle {
            ext.state.purge();
            ext.wide.forget_input();
        }
    }
    if ext.buf_owned && ext.buf != 0 {
        env.free(ext.buf);
    }
    ext.buf = 0;
    ext.buf_len = 0;
    ext.buf_owned = false;
    ext.state.policy = policy;
    // Without a caller buffer the size is not used: the stream keeps its default size, as the
    // reference library does.
    let caller = policy != Policy::Unbuffered && user != 0;
    ext.user_buf = if caller { user } else { 0 };
    ext.want = if caller { size } else { 0 };
    store(file, ext);
    Ok(())
}

/// The `<stdio_ext.h>` queries (§12.4).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Info {
    /// `__fbufsize`.
    pub bufsize: usize,
    /// `__fpending`.
    pub pending: usize,
    /// `__flbf`.
    pub line_buffered: bool,
    /// `__freading`: read-only, or readable and the last operation read or repositioned.
    pub reading: bool,
    /// `__fwriting`: write-only, or writable and the last operation wrote (`fflush` keeps it).
    pub writing: bool,
    /// `__freadable`.
    pub readable: bool,
    /// `__fwritable`.
    pub writable: bool,
}

/// The `<stdio_ext.h>` facts of a stream.
pub fn info(file: &[AtomicUsize], ext: &mut Ext) -> Info {
    load(file, ext);
    let s = &ext.state;
    let info = Info {
        bufsize: if ext.user_buf != 0 { ext.want } else { ext.buf_len.saturating_sub(RESERVE) },
        pending: s.pending(),
        line_buffered: s.policy == Policy::Line,
        reading: s.readable && (!s.writable || s.reports(Role::Reading)),
        writing: s.writable && (!s.readable || s.reports(Role::Writing)),
        readable: s.readable,
        writable: s.writable,
    };
    match ext.kind {
        // A growing buffer answers the same in every state, as the reference library does:
        // reading for a byte stream, neither for a wide one (D-12.14).
        Kind::Grow(g) => Info { reading: !g.wide, writing: false, ..info },
        _ => info,
    }
}

/// `__fsetlocking`: 0 query, 1 internal, 2 by caller; the previous (1 or 2).
pub fn set_locking(file: &[AtomicUsize], how: i32) -> i32 {
    let w = file.get(word::FLAGS);
    let before = w.map_or(0, |w| w.load(Relaxed));
    let prev = if before & USER_LOCK != 0 { 2 } else { 1 };
    match (how, w) {
        (1, Some(w)) => {
            w.fetch_and(!USER_LOCK, Relaxed);
        }
        (2, Some(w)) => {
            w.fetch_or(USER_LOCK, Relaxed);
        }
        _ => {}
    }
    prev
}

/// Whether the caller does the locking (`__fsetlocking(FSETLOCKING_BYCALLER)`).
pub fn by_caller(file: &[AtomicUsize]) -> bool {
    get(file, word::FLAGS) & USER_LOCK != 0
}

/// `fwide(mode)`: the orientation after the call (negative byte, positive wide, 0 undecided).
/// Once decided it does not change; a stream becoming wide converts with `enc` from then on.
pub fn fwide(file: &[AtomicUsize], ext: &mut Ext, mode: i32, enc: Encoding) -> i32 {
    let cur = low_int(get(file, word::MODE));
    if cur != 0 || mode == 0 {
        return cur;
    }
    if mode > 0 {
        wide_oriented(file, ext, enc);
    } else {
        byte_oriented(file);
    }
    mode.signum()
}
