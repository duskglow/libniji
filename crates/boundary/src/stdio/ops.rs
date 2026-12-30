//! Positioning, locking, buffering, list iteration, and memory streams (spec §12.3, §12.8, §12.13).

use core::sync::atomic::{AtomicUsize, Ordering::{Acquire, Relaxed}};

use niji::error::{Errno, KResult};
use niji_legacy::stdio_compat::{self as sc, word, Env, Ext, Kind, StreamLock};
use niji_rt::cap::Alloc;

use crate::sys::CSys;
use crate::{caller_alloc, conv, data, tb, thread};

use super::io::{fwrite, low_byte};
use super::wide::encoding;
use super::{Glue, Locking, open_stream, parts, with, with_cookie_call};
fn whence(w: i32) -> KResult<niji::stream::Whence> {
    match w {
        0 => Ok(niji::stream::Whence::Set),
        1 => Ok(niji::stream::Whence::Cur),
        2 => Ok(niji::stream::Whence::End),
        _ => Err(Errno::EINVAL),
    }
}

/// The words and record of a stream an operation may use right away, with none
/// of [`with`]'s plumbing: set up (its record sealed to `fp`, as [`parts`] checks) and needing no
/// lock (the only thread, or the caller locks, as [`with`] decides; the mode first, so a process
/// with one thread does not load the flags word). `None`: a standard stream's first use, a
/// bad `FILE`, or a lock to take; the caller goes [`with`]'s way.
#[inline(always)]
fn front_parts<'a>(glue: &'a Glue<'_>, fp: usize) -> Option<(&'a [AtomicUsize], usize)> {
    let file = tb::file_words_for_stdio(glue, fp)?;
    let ext = sc::ext_word(file);
    if !glue.record(fp, ext) || !(matches!(niji_rt::thread::mode::now(), niji_rt::thread::mode::Now::Alone(_)) || sc::by_caller(file)) {
        return None;
    }
    Some((file, ext))
}

/// `f` on the stream `fp` under its lock: through [`front_parts`] when no lock is needed, else
/// [`with`] (the same call, the same answer).
#[inline(always)]
fn with_locked<T>(fp: usize, f: impl for<'a, 'id> FnOnce(&'a Glue<'id>, &'a [AtomicUsize], &'a mut Ext) -> T) -> KResult<T> {
    Glue::with(|glue| {
        if let Some((file, ext)) = front_parts(glue, fp) {
            if tb::with_stream_ext(ext, |e| matches!(e.kind, Kind::Cookie(_))) {
                return Ok(with_cookie_call(fp, ext, false, 0, f));
            }
            return Ok(tb::with_stream_ext(ext, |e| f(glue, file, e)));
        }
        with(fp, Locking::Locked, f)
    })
}

/// The position as an `off_t`.
fn signed_offset(p: u64) -> KResult<i64> {
    i64::try_from(p).map_err(|_| Errno::EOVERFLOW)
}

/// `fseeko`.
pub fn fseek(fp: usize, offset: i64, from: i32) -> KResult<()> {
    let w = whence(from)?;
    with_locked(fp, |g, file, ext| sc::seek(g, file, ext, offset, w).map(|_| ()))?
}

/// `ftello`. A stream that needs no lock and whose offset is known answers from
/// its window inline ([`sc::tell_front`]: a few loads, no call); anything else goes out of line.
#[inline(always)]
pub fn ftell(fp: usize) -> KResult<i64> {
    if let Some(p) = Glue::with(|glue| front_parts(glue, fp).and_then(|(file, ext)| tb::with_stream_ext(ext, |e| sc::tell_front(file, e))))
        && let Ok(v) = i64::try_from(p) {
            return Ok(v);
        }
    ftell_general(fp)
}

#[inline(never)]
fn ftell_general(fp: usize) -> KResult<i64> {
    signed_offset(with_locked(fp, |g, file, ext| sc::tell(g, file, ext))??)
}

/// `rewind`: to the start, indicators cleared, no error reported.
pub fn rewind(fp: usize) {
    let _ = with_locked(fp, |g, file, ext| sc::rewind(g, file, ext));
}

/// `fgetpos`: the position and the conversion state (as [`ftell`], the window's
/// answer inline when it needs no lock and no call).
#[inline(always)]
pub fn fgetpos(fp: usize) -> KResult<niji_abi::layout::fpos_t> {
    if let Some((p, mb)) = Glue::with(|glue| front_parts(glue, fp).and_then(|(file, ext)| tb::with_stream_ext(ext, |e| sc::getpos_front(file, e))))
        && let Ok(pos) = i64::try_from(p) {
            return Ok(fpos(pos, mb));
        }
    fgetpos_general(fp)
}

#[inline(never)]
fn fgetpos_general(fp: usize) -> KResult<niji_abi::layout::fpos_t> {
    let (p, mb) = with_locked(fp, |g, file, ext| sc::tell(g, file, ext).map(|p| (p, ext.wide.decode.to_bytes())))??;
    Ok(fpos(signed_offset(p)?, mb))
}

/// An `fpos_t` of a position and a conversion state.
#[inline(always)]
fn fpos(pos: i64, mb: [u8; 8]) -> niji_abi::layout::fpos_t {
    let [c0, c1, c2, c3, v0, v1, v2, v3] = mb;
    niji_abi::layout::fpos_t {
        __pos: pos,
        __state: niji_abi::layout::fpos_t__state { __count: i32::from_ne_bytes([c0, c1, c2, c3]), __value: niji_abi::layout::fpos_t__state__value { __wch: u32::from_ne_bytes([v0, v1, v2, v3]) } },
    }
}

/// `fsetpos`: back to a position `fgetpos` gave.
pub fn fsetpos(fp: usize, pos: Option<&niji_abi::layout::fpos_t>) -> KResult<()> {
    let pos = pos.ok_or(Errno::EINVAL)?.__pos;
    fseek(fp, pos, 0)
}

/// `feof` / `ferror`: the indicator.
pub fn indicator(fp: usize, bit: usize) -> KResult<bool> {
    tb::with_file_words(fp, |file| file.get(word::FLAGS).is_some_and(|w| w.load(Relaxed) & bit != 0)).ok_or(Errno::EINVAL)
}

/// `clearerr`.
pub fn clearerr(fp: usize) {
    tb::with_file_words(fp, sc::clear_indicators);
}

/// `fwide`.
pub fn fwide(fp: usize, mode: i32) -> KResult<i32> {
    let enc = encoding();
    with(fp, Locking::Locked, |_, file, ext| sc::fwide(file, ext, mode, enc))
}

/// The lock of a stream already set up, and the calling thread's TID from the thread block
/// (the direct path of `flockfile` and friends, one record check and no call);
/// `None` sends the caller to its full path ([`parts`]: a standard stream's first use, a TID by
/// system call, a stream that is not one).
#[inline(always)]
fn lock_direct<'a>(glue: &'a Glue<'_>, fp: usize) -> Option<(&'a StreamLock, u32)> {
    let file = tb::file_words_for_stdio(glue, fp)?;
    let ext = sc::ext_word(file);
    if !glue.record(fp, ext) {
        return None;
    }
    Some((glue.lock_of(ext), thread::own_tid_fast()?))
}

/// `flockfile`: taken without waiting on the direct path, else [`flockfile_full`].
pub fn flockfile(fp: usize) {
    if Glue::with(|glue| lock_direct(glue, fp).is_some_and(|(lock, me)| lock.lock_fast(me))) {
        return;
    }
    flockfile_full(fp);
}

/// [`flockfile`] the full way: the stream set up if it must be, the lock waited for.
#[cold]
#[inline(never)]
fn flockfile_full(fp: usize) {
    Glue::with(|glue| {
        if let Ok((_, lock, _)) = parts(glue, fp) {
            lock.lock(&CSys, glue.tid());
        }
    });
}

/// `ftrylockfile`: whether the lock was taken.
pub fn ftrylockfile(fp: usize) -> bool {
    Glue::with(|glue| lock_direct(glue, fp).map(|(lock, me)| lock.try_lock(me))).unwrap_or_else(|| ftrylockfile_full(fp))
}

/// [`ftrylockfile`] the full way (see [`flockfile_full`]).
#[cold]
#[inline(never)]
fn ftrylockfile_full(fp: usize) -> bool {
    Glue::with(|glue| parts(glue, fp).is_ok_and(|(_, lock, _)| lock.try_lock(glue.tid())))
}

/// `funlockfile`: one level released if the calling thread holds the lock.
pub fn funlockfile(fp: usize) {
    let unlocked = Glue::with(|glue| {
        if let Some((lock, me)) = lock_direct(glue, fp) {
            lock.unlock(&CSys, me);
            true
        } else {
            false
        }
    });
    if !unlocked {
        funlockfile_full(fp);
    }
}

/// [`funlockfile`] the full way (see [`flockfile_full`]).
#[cold]
#[inline(never)]
fn funlockfile_full(fp: usize) {
    Glue::with(|glue| {
        if let Ok((_, lock, _)) = parts(glue, fp) {
            lock.unlock(&CSys, glue.tid());
        }
    });
}

/// Run `f` with the stream `fp` locked as `flockfile` locks it (recursive), released after: `f`
/// reads and writes `fp` with [`Locking::Unlocked`]. One lock for many operations, and no other
/// thread's operation on `fp` comes between them.
pub fn with_lock<T>(fp: usize, f: impl FnOnce() -> T) -> T {
    flockfile(fp);
    let r = f();
    funlockfile(fp);
    r
}

/// Configure buffering discipline and optional caller-owned storage on a stream.
pub fn setvbuf(fp: usize, buf: usize, mode: i32, size: usize) -> KResult<()> {
    with(fp, Locking::Locked, |g, file, ext| sc::setvbuf(g, file, ext, buf, mode, size))?
}

/// The `<stdio_ext.h>` facts.
pub fn info(fp: usize) -> KResult<sc::Info> {
    with(fp, Locking::Unlocked, |_, file, ext| sc::info(file, ext))
}

/// `__fsetlocking`.
pub fn fsetlocking(fp: usize, how: i32) -> KResult<i32> {
    Glue::with(|glue| {
        let (file, _, _) = parts(glue, fp)?;
        Ok(sc::set_locking(file, how))
    })
}

/// `__fpurge`.
pub fn fpurge(fp: usize) {
    let _ = with(fp, Locking::Locked, |_, file, ext| sc::purge(file, ext));
}

/// `_flushlbf`.
pub fn flushlbf() {
    Glue::with(|glue| sc::flush_line_buffered(glue, false));
}

// ------------------------------------------------------------------------------ §12.13

/// `_IO_list_lock` (`true`), `_IO_list_unlock` (`false`).
pub fn list_lock(take: bool) {
    sc::hold_list(&CSys, take);
}

/// Reinitialize the global open-stream list mutex after `fork`.
pub fn list_resetlock() {
    sc::reset_list_lock();
}

/// `_IO_iter_begin`: the most recently opened stream (0: none).
pub fn iter_begin() -> usize {
    data::_IO_list_all.load(Acquire)
}

/// `_IO_iter_next(fp)`: the stream opened before `fp` (its `_chain`).
pub fn iter_next(fp: usize) -> usize {
    tb::with_file_words(fp, |f| f.get(word::CHAIN).map_or(0, |w| w.load(Acquire))).unwrap_or(0)
}

/// `_IO_peekc_locked(fp)`: the next byte without consuming it, the stream locked.
pub fn peek_locked(fp: usize) -> KResult<Option<u8>> {
    with(fp, Locking::Locked, |g, file, ext| {
        let c = sc::getc(g, file, ext)?;
        if let Some(b) = c {
            sc::ungetc(g, file, ext, b)?;
        }
        Ok(c)
    })?
}

/// `_IO_padn(fp, pad, count)`: `count` copies of `pad` written (unlocked); the number written.
pub fn padn(fp: usize, pad: i32, count: isize) -> usize {
    let block = [pad.to_ne_bytes()[0]; 64];
    let mut left = usize::try_from(count).unwrap_or(0);
    let mut done = 0usize;
    while left > 0 {
        let n = left.min(block.len());
        let t = fwrite(Ok(block.get(..n).unwrap_or(&[])), fp, Locking::Unlocked);
        done = done.saturating_add(t.done);
        if t.done < n {
            break;
        }
        left = left.saturating_sub(n);
    }
    done
}

/// `_IO_seekoff(fp, offset, dir, mode)` and `_IO_seekpos(fp, pos, mode)`: the new position.
pub fn seekoff(fp: usize, offset: i64, from: i32) -> KResult<i64> {
    fseek(fp, offset, from)?;
    ftell(fp)
}

/// `_IO_getline_info(fp, buf, n, delim, extract, &eof)` and `_IO_getline` (`eof_var` 0: no
/// `eof` argument): the count stored, at most `n` bytes and no NUL. Reading stops at the
/// delimiter, which `extract` > 0 stores (and counts), 0 consumes, and < 0 leaves in the
/// stream; it also stops when the buffer is full, without reading further. `*eof` is 0, or
/// `EOF` once end of input (or an error) stopped the read. The stream is not locked, as
/// observed (the caller's contract). The delimiter compares by its low byte (D-12.15).
pub fn getline_info(fp: usize, buf: KResult<&mut [u8]>, delim: i32, extract: i32, eof_var: usize) -> usize {
    conv::store_int(eof_var, 4, 0);
    let Ok(buf) = buf else {
        return 0;
    };
    let d = low_byte(delim);
    let (n, ended) = with(fp, Locking::Unlocked, |g, file, ext| {
        let mut n = 0usize;
        for slot in buf.iter_mut() {
            let Ok(Some(c)) = sc::getc(g, file, ext) else {
                return (n, true);
            };
            let hit = c == d;
            if hit && extract < 0 {
                let _ = sc::ungetc(g, file, ext, c);
            }
            if !hit || extract > 0 {
                *slot = c;
                n = n.saturating_add(1);
            }
            if hit {
                break;
            }
        }
        (n, false)
    })
    .unwrap_or((0, true));
    if ended {
        conv::store_int(eof_var, 4, -1);
    }
    n
}


// ------------------------------------------------------------------------------ §12.3

/// `fmemopen(buf, size, mode)` (the `GLIBC_2.22` contract): a NULL `buf` is allocated, zeroed,
/// and freed at close.
pub fn fmemopen(al: Alloc<'_>, buf: usize, size: usize, mode: KResult<&[u8]>) -> KResult<usize> {
    fmemopen_contract(al, buf, size, mode, false)
}

/// `fmemopen@GLIBC_2.2.5` (probe-settled): size 0 fails with `EINVAL`; otherwise the old
/// buffer rules of [`sc::mem_backing`] (`old`).
pub fn fmemopen_2_2_5(al: Alloc<'_>, buf: usize, size: usize, mode: KResult<&[u8]>) -> KResult<usize> {
    if size == 0 {
        return Err(Errno::EINVAL);
    }
    fmemopen_contract(al, buf, size, mode, true)
}

fn fmemopen_contract(al: Alloc<'_>, buf: usize, size: usize, mode: KResult<&[u8]>, old: bool) -> KResult<usize> {
    let m = sc::parse_mode(mode?)?;
    let (addr, owned) = if buf == 0 {
        let a = caller_alloc::calloc(size.max(1), 1).expose_provenance();
        if a == 0 {
            return Err(Errno::ENOMEM);
        }
        (a, true)
    } else {
        (buf, false)
    };
    let mem = Glue::with(|glue| sc::mem_backing(glue, addr, size, &m, owned, old));
    open_stream(al, Kind::Mem(mem), &m, -1).inspect_err(|_| {
        if owned {
            Glue::with(|glue| glue.free(addr));
        }
    })
}

/// `open_memstream(&ptr, &size)`: a read/write stream on a growing buffer, published through
/// the caller's variables at `fflush` and `fclose`.
pub fn open_memstream(al: Alloc<'_>, ptr: KResult<usize>, size: KResult<usize>, wide: bool) -> KResult<usize> {
    let (ptr_var, size_var) = (ptr?, size?);
    let buf = caller_alloc::calloc(64, 1).expose_provenance();
    if buf == 0 {
        return Err(Errno::ENOMEM);
    }
    let g = sc::GrowStream { ptr_var, size_var, buf, cap: 64, len: 0, filled: 0, pos: 0, rd: 0, wide };
    let m = sc::Mode { read: true, write: true, first: b'w', ..sc::Mode::default() };
    let fp = open_stream(al, Kind::Grow(g), &m, -1).inspect_err(|_| Glue::with(|glue| glue.free(buf)))?;
    if wide {
        // `open_wmemstream`: wide-oriented from the start, on `wchar_t` units.
        with(fp, Locking::Locked, |_, file, ext| sc::set_wide(file, ext, sc::Codec::Units))?;
    }
    Ok(fp)
}
