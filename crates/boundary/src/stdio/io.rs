//! Byte-oriented stdio operations (spec §12.5–§12.7).

use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use niji::error::{Errno, KResult};
use niji_legacy::stdio_compat::{self as sc, word, Env, Ext, Kind, StreamLock, FILE_WORDS};

use crate::sys::CSys;
use crate::{conv, tb, thread};

use super::{
    DelimMiss, Front, Glue, Held, Locking, front_bounded, front_done, front_lock_try,
    front_under_lock, front_wake, parts, put_front, put_front_ext, put_front_locked, stdin, stdout, with,
    with_cookie_call,
};
/// `fgetc` (and `__uflow` unlocked): the next byte, `None` at end of input.
pub fn getc(fp: usize, how: Locking) -> KResult<Option<u8>> {
    match read_front(fp, how) {
        Ok(b) => Ok(Some(b)),
        Err(f) => getc_past_front(fp, how, f),
    }
}

/// [`getc`] with its C result (the byte, or `EOF` with `errno` set; the exports' form): the
/// read front path, else one tail call to [`getc_slow`].
#[inline(always)]
pub fn getc_c(fp: usize, how: Locking) -> core::ffi::c_int {
    match read_front_ext(fp, how) {
        Ok(b) => core::ffi::c_int::from(b),
        // `fp` passed `file_words` in the front path; inlined here, this second
        // look folds into it, and the words go on as one fixed-size reference (no re-check).
        Err((ReadFront::Locked, ext)) => conv::with_scope(|scope| match file_array(scope, fp) {
            Some(file) => getc_lock_c(fp, how, file, ext),
            None => getc_slow_general(fp, how),
        }),
        // The general case is its own tail call with no `ReadFront` argument, so no constant
        // for it is set up on the hot path (otherwise hoisted to entry).
        Err((ReadFront::General, _)) => getc_slow_general(fp, how),
        Err((f, _)) => getc_slow(fp, how, f),
    }
}

/// A stream's words as one fixed-size reference ([`tb::file_words`]; the length is a constant,
/// so the conversion is free): passed to an out-of-line path, the stream need not be checked
/// again there.
#[inline(always)]
fn file_array<'a>(scope: &'a conv::Scope<'_>, fp: usize) -> Option<&'a [AtomicUsize; FILE_WORDS]> {
    tb::file_words(scope, fp).and_then(|w| w.try_into().ok())
}

/// [`getc_c`] when the stream's lock must be taken: the lock taken without waiting
/// ([`StreamLock::lock_fast`], the TID from the thread block), a byte in the open read window,
/// the lock released; every call it could need (a TID by system call, waiting for the lock, waking
/// a waiter, the slow path) is a tail call, so this path has no stack frame. Anything else is
/// [`getc_lock_full`]. `file` and `ext` are what [`read_front_ext`] accepted (the
/// words checked, the record sealed for `fp`), so neither is checked again here.
#[inline(never)]
fn getc_lock_c(fp: usize, how: Locking, file: &[AtomicUsize; FILE_WORDS], ext: usize) -> core::ffi::c_int {
    let Some(me) = thread::own_tid_fast() else { return getc_lock_full(fp, how, ext) };
    Glue::with(|glue| {
        let lock = glue.lock_of(ext);
        if !lock.lock_fast(me) {
            return getc_lock_full(fp, how, ext);
        }
        let got = sc::read_room(file).and_then(|p| tb::with_stream_ext(ext, |e| sc::get_front(glue, file, e, p)));
        if lock.unlock_held() {
            return getc_wake(lock, fp, how, got);
        }
        match got {
            Some(b) => core::ffi::c_int::from(b),
            None => getc_slow(fp, how, ReadFront::Locked),
        }
    })
}

/// [`getc_lock_c`] after its unlock freed a lock another thread waits for: wake it, then the result.
#[cold]
#[inline(never)]
fn getc_wake(lock: &StreamLock, fp: usize, how: Locking, got: Option<u8>) -> core::ffi::c_int {
    lock.wake(&CSys);
    match got {
        Some(b) => core::ffi::c_int::from(b),
        None => getc_slow(fp, how, ReadFront::Locked),
    }
}

/// [`getc_lock_c`]'s full form: the lock taken however it must be (waiting for it), a byte in the
/// open read window under it, everything read again under it; anything else (an
/// empty window, a refill, the engine) is [`getc_slow`], which takes the lock again in
/// [`getc_locked`].
#[cold]
#[inline(never)]
fn getc_lock_full(fp: usize, how: Locking, ext: usize) -> core::ffi::c_int {
    let got = Glue::with(|glue| {
        let file = tb::file_words_for_stdio(glue, fp)?;
        let lock = glue.lock_of(ext);
        let me = glue.tid();
        lock.lock(&CSys, me);
        let b = sc::read_room(file).and_then(|p| tb::with_stream_ext(ext, |e| sc::get_front(glue, file, e, p)));
        lock.unlock(&CSys, me);
        b
    });
    if let Some(b) = got {
        return core::ffi::c_int::from(b);
    }
    getc_slow(fp, how, ReadFront::Locked)
}

/// [`getc_c`] past its front path.
#[cold]
#[inline(never)]
// TIER(stdio::getc_c): cold out-of-line slow wrapper past the inline buffered-read front path.
fn getc_slow(fp: usize, how: Locking, f: ReadFront) -> core::ffi::c_int {
    crate::ret::byte_or_eof(getc_past_front(fp, how, f))
}

/// [`getc_slow`] for [`ReadFront::General`]: the engine's path ([`getc_general`]).
#[cold]
#[inline(never)]
// TIER(stdio::getc_c): cold out-of-line entry straight into the general stream reader.
fn getc_slow_general(fp: usize, how: Locking) -> core::ffi::c_int {
    crate::ret::byte_or_eof(getc_general(fp, how))
}

/// [`getc`] past its front path: under the lock when needed ([`getc_locked`]); a sealed record
/// that needs no lock and has an empty window tries the refill path ([`sc::refill`]:
/// before [`with`]'s plumbing, the record already checked by [`read_front`]); else the engine.
#[inline(always)]
fn getc_past_front(fp: usize, how: Locking, f: ReadFront) -> KResult<Option<u8>> {
    match f {
        ReadFront::Locked => getc_locked(fp, how),
        ReadFront::Empty => getc_refill(fp, how),
        ReadFront::General => getc_general(fp, how),
    }
}

/// What [`read_front`] leaves to do.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ReadFront {
    /// Try again under the stream's lock ([`getc_locked`]).
    Locked,
    /// An empty published window on a stream whose words name a buffer: [`getc_refill`].
    Empty,
    /// The general path.
    General,
}

/// The read front path (D-12.19), the mirror of [`put_front`]: an open published read
/// window on a sealed record, under the lock as [`with`] decides; the byte, or what to do next.
#[inline(always)]
fn read_front(fp: usize, how: Locking) -> Result<u8, ReadFront> {
    read_front_ext(fp, how).map_err(|(f, _)| f)
}

/// [`read_front`] with the record it accepted (meaningful with [`ReadFront::Locked`]: the lock
/// is taken in it without reading and checking it again, as [`put_front_ext`]).
#[inline(always)]
fn read_front_ext(fp: usize, how: Locking) -> Result<u8, (ReadFront, usize)> {
    tb::with_file_words_trusted(fp, |file| {
        // No null or alignment test of the caller's `fp` on the hot read path.
        let Some(p) = sc::read_room(file) else {
            // No buffer published (a first read) goes straight to the engine.
            return Err((if sc::buf_hint(file) { ReadFront::Empty } else { ReadFront::General }, 0));
        };
        // Fast path (D-12.19): with no lock to take, the open window is
        // trusted as the refill that opened it left it (seal, bounds and orientation checked there,
        // the window bounded by the buffer and kept closed on any stream not byte-oriented): one
        // byte, `_IO_read_ptr` advanced, as header-inline `getc` does.
        if how == Locking::Unlocked || matches!(niji_rt::thread::mode::now(), niji_rt::thread::mode::Now::Alone(_)) || sc::by_caller(file) {
            let b = tb::window_byte(p);
            sc::set_read_ptr(file, p.wrapping_add(1));
            return Ok(b);
        }
        // The locked forms validate at lock time (`getc_lock_c`: the sealed record, then
        // `get_front`'s orientation and bounds under the lock).
        let ext = sc::ext_word(file);
        if !Glue::with(|glue| glue.record(fp, ext)) {
            return Err((ReadFront::General, 0));
        }
        Err((ReadFront::Locked, ext))
    })
}

/// [`getc`] on an empty window: on a sealed record that needs no lock, the refill
/// path ([`sc::refill`]) before [`with`]'s plumbing; under the lock [`getc_locked`]; else the
/// engine.
#[inline(never)]
fn getc_refill(fp: usize, how: Locking) -> KResult<Option<u8>> {
    Glue::with(|glue| {
        let Some(file) = tb::file_words_for_stdio(glue, fp) else { return getc_general(fp, how) };
        let ext = sc::ext_word(file);
        if !glue.record(fp, ext) {
            return getc_general(fp, how);
        }
        if how == Locking::Unlocked || matches!(niji_rt::thread::mode::now(), niji_rt::thread::mode::Now::Alone(_)) || sc::by_caller(file) {
            if let Some(r) = tb::with_stream_ext(ext, |e| sc::refill(glue, file, e)) {
                return r;
            }
            return getc_general(fp, how);
        }
        getc_locked(fp, how)
    })
}

/// [`getc`] under the stream's lock (another thread may use the stream): the front path again
/// with everything read under it, else the general path.
#[inline(never)]
fn getc_locked(fp: usize, how: Locking) -> KResult<Option<u8>> {
    let front = Glue::with(|glue| {
        let file = tb::file_words_for_stdio(glue, fp)?;
        let (lock, ext) = sc::parts(glue, file)?;
        let me = glue.tid();
        lock.lock(&CSys, me);
        let r = match sc::read_room(file) {
            Some(p) => tb::with_stream_ext(ext, |e| sc::get_front(glue, file, e, p)).map(|b| Ok(Some(b))),
            None => tb::with_stream_ext(ext, |e| sc::refill(glue, file, e)),
        };
        lock.unlock(&CSys, me);
        r
    });
    match front {
        Some(r) => r,
        None => getc_general(fp, how),
    }
}

/// [`getc`] past its front path: the engine's.
#[cold]
#[inline(never)]
fn getc_general(fp: usize, how: Locking) -> KResult<Option<u8>> {
    with(fp, how, |g, file, ext| sc::getc(g, file, ext))?
}

/// `__underflow`: the next byte without consuming it.
pub fn peek(fp: usize) -> KResult<Option<u8>> {
    with(fp, Locking::Unlocked, |g, file, ext| {
        let c = sc::getc(g, file, ext)?;
        if let Some(b) = c {
            sc::ungetc(g, file, ext, b)?;
        }
        Ok(c)
    })?
}

pub(super) fn low_byte(c: i32) -> u8 {
    c.to_ne_bytes()[0]
}

/// `fputc`: the byte written.
#[inline]
pub fn putc(fp: usize, how: Locking, c: i32) -> KResult<u8> {
    let b = low_byte(c);
    match put_front(fp, how, &[b]) {
        Front::Done => Ok(b),
        Front::Locked => putc_locked(fp, how, b),
        Front::General => putc_general(fp, how, b),
    }
}

/// [`putc`] with its C result (the byte, or `EOF` with `errno` set; the exports' form). Every
/// case but the front path's is one tail call to [`putc_slow`], so the inlined part needs no
/// frame and no saved register.
#[inline(always)]
pub fn putc_c(fp: usize, how: Locking, c: i32) -> core::ffi::c_int {
    let b = low_byte(c);
    // Fast path (D-12.19): with no lock to take, an open write window is trusted as the flush
    // or setup that opened it left it (`store`: open only on a sealed, byte-oriented, fully
    // buffered stream that is writing, bounded by its buffer): one store, `_IO_write_ptr`
    // advanced, as header-inline `putc` does. Every other case validates below. No null or
    // alignment test of the caller's `fp` on the fast path.
    let fast = tb::with_file_words_trusted(fp, |file| {
        if let Some(p) = sc::window_room(file, 1)
            && (how == Locking::Unlocked || matches!(niji_rt::thread::mode::now(), niji_rt::thread::mode::Now::Alone(_)) || sc::by_caller(file)) {
                tb::window_set_byte(p, b);
                sc::set_write_ptr(file, p.wrapping_add(1));
                return true;
            }
        false
    });
    if fast {
        return core::ffi::c_int::from(b);
    }
    match put_front_ext(fp, how, &[b]) {
        (Front::Done, _) => core::ffi::c_int::from(b),
        (Front::Locked, ext) => putc_lock_c(fp, how, b, ext),
        (Front::General, _) => putc_slow(fp, how, b, Front::General),
    }
}

/// [`putc_c`] when the stream's lock must be taken (another thread exists): the front path
/// under the lock in one function, everything read again under it. As [`getc_lock_c`], the
/// lock is taken without waiting and every call is a tail call (no stack frame); anything else
/// is [`putc_lock_full`]. Combines the lock, the window and the one-byte store
/// without the layers of calls between them.
#[inline(never)]
fn putc_lock_c(fp: usize, how: Locking, b: u8, ext: usize) -> core::ffi::c_int {
    Glue::with(|glue| {
        let Some(file) = tb::file_words_for_stdio(glue, fp) else { return putc_slow(fp, how, b, Front::General) };
        let Some(me) = thread::own_tid_fast() else { return putc_lock_full(fp, how, b, ext) };
        let lock = glue.lock_of(ext);
        if !lock.lock_fast(me) {
            return putc_lock_full(fp, how, b, ext);
        }
        let done = sc::window_room(file, 1).is_some_and(|p| tb::with_stream_ext(ext, |e| sc::put_front(glue, file, e, &[b], p)));
        if lock.unlock_held() {
            return putc_wake(lock, fp, how, b, done);
        }
        if done { core::ffi::c_int::from(b) } else { putc_slow(fp, how, b, Front::General) }
    })
}

/// [`putc_lock_c`] after its unlock freed a lock another thread waits for: wake it, then the result.
#[cold]
#[inline(never)]
fn putc_wake(lock: &StreamLock, fp: usize, how: Locking, b: u8, done: bool) -> core::ffi::c_int {
    lock.wake(&CSys);
    if done { core::ffi::c_int::from(b) } else { putc_slow(fp, how, b, Front::General) }
}

/// [`putc_lock_c`]'s full form ([`front_under_lock`]: the lock taken however it must be); when
/// the front path does not apply, [`putc_slow`] goes the general way as [`putc_locked`] does.
#[cold]
#[inline(never)]
fn putc_lock_full(fp: usize, how: Locking, b: u8, ext: usize) -> core::ffi::c_int {
    if front_under_lock(fp, ext, &[b]) {
        return core::ffi::c_int::from(b);
    }
    putc_slow(fp, how, b, Front::General)
}

/// [`putc_c`] past its front path: the locked or the general way, as [`putc`] goes.
#[cold]
#[inline(never)]
// TIER(stdio::putc_c): cold out-of-line slow wrapper past the inline buffered-write front path.
fn putc_slow(fp: usize, how: Locking, b: u8, f: Front) -> core::ffi::c_int {
    crate::ret::byte_written(if f == Front::Locked { putc_locked(fp, how, b) } else { putc_general(fp, how, b) })
}

/// [`putc`] under the stream's lock: the front path again, else the general one.
#[inline(never)]
fn putc_locked(fp: usize, how: Locking, b: u8) -> KResult<u8> {
    if put_front_locked(fp, &[b]) {
        return Ok(b);
    }
    putc_general(fp, how, b)
}

/// [`putc`] past its front path.
#[cold]
#[inline(never)]
fn putc_general(fp: usize, how: Locking, b: u8) -> KResult<u8> {
    with(fp, how, |g, file, ext| sc::putc(g, file, ext, b).map(|()| b))?
}

/// `__overflow(fp, c)`: write `c`; with `EOF`, only flush (0).
pub fn overflow(fp: usize, c: i32) -> KResult<i32> {
    if c == -1 {
        return with(fp, Locking::Unlocked, |g, file, ext| sc::flush(g, file, ext))?.map(|()| 0);
    }
    putc(fp, Locking::Unlocked, c).map(i32::from)
}

/// `ungetc(c, fp)`: `EOF` is refused.
pub fn ungetc(fp: usize, c: i32) -> KResult<u8> {
    if c == -1 {
        return Err(Errno::EINVAL);
    }
    let b = low_byte(c);
    with(fp, Locking::Locked, |g, file, ext| sc::ungetc(g, file, ext, b).map(|()| b))?
}

/// `fgets(buf, n, fp)`: the bytes stored, `None` at end of input before any byte.
pub fn fgets(buf: KResult<&mut [u8]>, fp: usize, how: Locking) -> KResult<Option<usize>> {
    let buf = buf?;
    if buf.is_empty() {
        return Err(Errno::EINVAL);
    }
    match window_front(fp, how, |g, file, ext, p| sc::gets_front(g, file, ext, p, buf)) {
        Ok(n) => Ok(Some(n)),
        Err(f) => fgets_slow(buf, fp, how, f),
    }
}

/// [`fgets`] past its front path: the front path again under the stream's lock when another
/// thread may use the stream, else the engine's.
#[inline(never)]
// TIER(stdio::fgets): out-of-line locked or general line-read path past the front window.
fn fgets_slow(buf: &mut [u8], fp: usize, how: Locking, f: Front) -> KResult<Option<usize>> {
    if f == Front::Locked
        && let Some(n) = window_locked(fp, |g, file, ext, p| sc::gets_front(g, file, ext, p, buf)) {
            return Ok(Some(n));
        }
    with(fp, how, |g, file, ext| sc::gets_into(g, file, ext, buf))?
}

/// The read front paths' entry (D-12.19), as [`read_front`] decides for one byte: an
/// open published read window on a sealed record and the lock held or needed by none; then `f`
/// (the stream's words, its record, `_IO_read_ptr`) decides, `None` meaning the general path.
#[inline(always)]
fn window_front<R>(fp: usize, how: Locking, f: impl for<'a, 'id> FnOnce(&'a Glue<'id>, &'a [AtomicUsize], &Ext, usize) -> Option<R>) -> Result<R, Front> {
    Glue::with(|glue| {
        let Some(file) = tb::file_words_for_stdio(glue, fp) else { return Err(Front::General) };
        let Some(p) = sc::read_room(file) else { return Err(Front::General) };
        let ext = sc::ext_word(file);
        if !glue.record(fp, ext) {
            return Err(Front::General);
        }
        if how == Locking::Unlocked || matches!(niji_rt::thread::mode::now(), niji_rt::thread::mode::Now::Alone(_)) || sc::by_caller(file) {
            return tb::with_stream_ext(ext, |e| f(glue, file, e, p)).ok_or(Front::General);
        }
        Err(Front::Locked)
    })
}

/// [`window_front`] under the stream's lock (another thread may use the stream): everything is
/// read again under it.
#[inline(always)]
fn window_locked<R>(fp: usize, f: impl for<'a, 'id> FnOnce(&'a Glue<'id>, &'a [AtomicUsize], &Ext, usize) -> Option<R>) -> Option<R> {
    Glue::with(|glue| {
        let file = tb::file_words_for_stdio(glue, fp)?;
        let (lock, ext) = sc::parts(glue, file)?;
        let me = glue.tid();
        lock.lock(&CSys, me);
        let r = sc::read_room(file).and_then(|p| tb::with_stream_ext(ext, |e| f(glue, file, e, p)));
        lock.unlock(&CSys, me);
        r
    })
}

/// `__fgets_chk(s, size, n, fp)` (C0.5): `fgets` with `n` bytes into an object of `buf.len()`
/// (`min(n, size)`). The process terminates only when the line would not fit the object: the
/// buffer filled without a newline and another byte follows (`fgets` would have written past
/// the object); at the end of the input it fits.
pub fn fgets_chk(buf: KResult<&mut [u8]>, n: usize, fp: usize, how: Locking) -> KResult<Option<usize>> {
    let buf = buf?;
    let cap = buf.len();
    if cap == 0 {
        return Err(Errno::EINVAL);
    }
    with(fp, how, |g, file, ext| {
        let got = sc::gets_into(g, file, ext, buf)?;
        let filled = got.is_some_and(|k| k.saturating_add(1) == cap && k.checked_sub(1).and_then(|i| buf.get(i)) != Some(&b'\n'));
        if n > cap && filled && sc::getc(g, file, ext).ok().flatten().is_some() {
            crate::ret::chk_fail();
        }
        Ok(got)
    })?
}

/// `fputs(s, fp)`: a non-negative count (1, as the reference library returns). Front path as
/// [`fwrite_elements`]'s leaf (D-12.19): a string of 1 to [`sc::FRONT_INLINE`] bytes that fits
/// the open window is an inline copy and nothing else; every other case is one jump to
/// [`fputs_slow`], keeping the locked and general paths out of the leaf.
#[inline(always)]
pub fn fputs(s: KResult<&[u8]>, fp: usize, how: Locking) -> KResult<usize> {
    let s = s?;
    if front_bounded(s) {
        return match put_front_ext(fp, how, s) {
            (Front::Done, _) => Ok(1),
            (Front::Locked, ext) => fputs_locked(s, fp, ext).map(|()| 1),
            (Front::General, _) => fputs_slow(s, fp, WriteFrom::General(how)),
        };
    }
    fputs_long(s, fp, how)
}

/// [`fputs`]'s leaf when the lock must be taken: the front path under the lock in the record
/// the leaf accepted, without reading and checking it again; the general path when the front
/// path does not apply. Uses [`front_lock_try`] and one tail call for each case it does not
/// finish, so the uncontended call has no stack frame. Returns `Ok(())` for [`fputs`]'s 1 so
/// the return stays in registers (a `KResult<usize>` returns in memory and prevents tail calls).
#[inline(never)]
fn fputs_locked(s: &[u8], fp: usize, ext: usize) -> KResult<()> {
    if !front_bounded(s) {
        return fputs_lock_full(s, fp, ext);
    }
    match front_lock_try(fp, ext, s) {
        Held::Done => Ok(()),
        Held::Missed => fputs_general_unit(s, fp),
        Held::Wake(done) => fputs_wake(s, fp, ext, done),
        Held::Full => fputs_lock_full(s, fp, ext),
    }
}

/// [`fputs_locked`] after its release freed a lock another thread waits for: wake it, then the
/// answer ([`Held::Wake`]).
#[cold]
#[inline(never)]
fn fputs_wake(s: &[u8], fp: usize, ext: usize, done: bool) -> KResult<()> {
    Glue::with(|glue| front_wake(glue.lock_of(ext)));
    if done { Ok(()) } else { fputs_general_unit(s, fp) }
}

/// [`fputs_general`] with the lock for [`fputs_locked`]: its answer is always 1 when it is not
/// an error.
#[inline(never)]
fn fputs_general_unit(s: &[u8], fp: usize) -> KResult<()> {
    fputs_general(s, fp, Locking::Locked).map(|_| ())
}

/// [`fputs_locked`] when the lock could not be taken without waiting: [`front_under_lock`]
/// (the lock taken however it must be), else the general path.
#[cold]
#[inline(never)]
fn fputs_lock_full(s: &[u8], fp: usize, ext: usize) -> KResult<()> {
    if front_under_lock(fp, ext, s) {
        return Ok(());
    }
    fputs_general_unit(s, fp)
}

/// [`fputs`] of an empty text or one longer than its leaf: the whole front path, then the
/// general path, as before (its own entry, so a long text pays no [`WriteFrom`] dispatch).
#[inline(never)]
fn fputs_long(s: &[u8], fp: usize, how: Locking) -> KResult<usize> {
    if front_done(fp, how, s) {
        return Ok(1);
    }
    fputs_general(s, fp, how)
}

/// [`fputs`] past its leaf: the front path with the lock or the general path, as before.
#[inline(never)]
// TIER(stdio::fputs): out-of-line locked or general string-write path past the front leaf.
fn fputs_slow(s: &[u8], fp: usize, from: WriteFrom) -> KResult<usize> {
    let how = match from {
        WriteFrom::Locked if put_front_locked(fp, s) => return Ok(1),
        WriteFrom::Start(how) | WriteFrom::General(how) => how,
        WriteFrom::Locked => Locking::Locked,
        WriteFrom::Fail(e) => return Err(e),
    };
    fputs_general(s, fp, how)
}

/// [`fputs`] past its front path.
#[inline(never)]
fn fputs_general(s: &[u8], fp: usize, how: Locking) -> KResult<usize> {
    let t = with(fp, how, |g, file, ext| sc::write(g, file, ext, s))?;
    t.error.map_or(Ok(1), Err)
}

/// `puts(s)`: `s` and a newline on `stdout`; the bytes written. When no lock is
/// needed (one thread, or the caller took over locking) and the open window holds `s` and the
/// newline, both go there ([`puts_front`]); otherwise, and for whatever the front path left, the
/// general path.
#[inline(always)]
pub fn puts(s: KResult<&[u8]>) -> KResult<usize> {
    let s = s?;
    let fp = stdout();
    match puts_front(fp, s) {
        2 => Ok(s.len().saturating_add(1)),
        done => puts_general(fp, s, done == 1),
    }
}

/// [`puts`]'s front path (D-12.19, the checks of [`put_front_ext`] for `s.len() + 1` bytes): 2 when
/// `s` and the newline are in the window, 1 when only `s` is (the newline is then the general
/// path's), 0 when nothing was written.
#[inline(always)]
fn puts_front(fp: usize, s: &[u8]) -> u8 {
    Glue::with(|glue| {
        let Some(file) = tb::file_words_for_stdio(glue, fp) else { return 0 };
        let Some(p) = sc::window_room(file, s.len().saturating_add(1)) else { return 0 };
        let ext = sc::ext_word(file);
        if !glue.record(fp, ext) || !(matches!(niji_rt::thread::mode::now(), niji_rt::thread::mode::Now::Alone(_)) || sc::by_caller(file)) {
            return 0;
        }
        tb::with_stream_ext(ext, |x| {
            if !sc::put_front(glue, file, x, s, p) {
                return 0;
            }
            if sc::put_front(glue, file, x, b"\n", p.wrapping_add(s.len())) { 2 } else { 1 }
        })
    })
}

/// [`puts`] past its front path: `s` (unless `s_done`) and the newline under the stream's lock.
#[inline(never)]
fn puts_general(fp: usize, s: &[u8], s_done: bool) -> KResult<usize> {
    with(fp, Locking::Locked, |g, file, ext| {
        if !s_done
            && let Some(e) = sc::write(g, file, ext, s).error {
                return Err(e);
            }
        sc::write(g, file, ext, b"\n").error.map_or(Ok(s.len().saturating_add(1)), Err)
    })?
}

/// Scan and copy up to 15 bytes from `src` into `dst` until `d` (inclusive) plus a NUL.
#[inline]
// TIER(stdio::fgets): inline <=15-byte byte-by-byte scan-and-copy avoiding memchr+memcpy overhead.
fn find_copy_small(src: &[u8], dst: &mut [u8], d: u8) -> Option<usize> {
    let lim = dst.len().checked_sub(1)?.min(src.len());
    let mut i = 0usize;
    while i < lim {
        let b = *src.get(i)?;
        *dst.get_mut(i)? = b;
        if b == d {
            let n = i.wrapping_add(1);
            *dst.get_mut(n)? = 0;
            return Some(n);
        }
        i = i.wrapping_add(1);
    }
    None
}

/// True when `FILE`'s `_mode` word indicates byte orientation (`_mode < 0`).
#[inline(always)]
fn mode_is_byte(file: &[AtomicUsize]) -> bool {
    let w = file.get(word::MODE).map_or(0, |a| a.load(Relaxed));
    let bytes = w.to_ne_bytes().first_chunk::<4>().copied().unwrap_or([0; 4]);
    i32::from_ne_bytes(bytes) < 0
}

/// `getdelim`/`getline` in its C export form: returns the record length, or `-1` on EOF/error.
/// On an open, sealed, byte-oriented read window that needs no lock (D-12.19), scans and copies
/// directly from `ext.buf[at..rend]` into `*line` without `load_word`/`with_bytes_mut`/`KResult`
/// layers or inline `Partial` miss plumbing; every other case tail-calls out of line.
#[inline(always)]
pub fn getdelim_c(
    line: Option<&mut *mut core::ffi::c_char>,
    cap: Option<&mut usize>,
    delim: i32,
    fp: usize,
) -> isize {
    let (Some(line_ref), Some(cap_ref)) = (line, cap) else {
        return getdelim_einval();
    };
    let d = low_byte(delim);
    let buf = *line_ref;
    let cap_val = *cap_ref;
    if fp != 0 && fp.is_multiple_of(8) && !buf.is_null() && cap_val >= 2 {
        let hit = Glue::with(|glue| {
            let file = tb::file_words_trusted_for_stdio(glue, fp);
            let p = file.get(word::READ_PTR).map_or(0, |w| w.load(Relaxed));
            let e = file.get(word::READ_END).map_or(0, |w| w.load(Relaxed));
            if p < e {
                let ext_addr = sc::ext_word(file);
                if glue.record(fp, ext_addr)
                    && (matches!(niji_rt::thread::mode::now(), niji_rt::thread::mode::Now::Alone(_)) || sc::by_caller(file))
                    && mode_is_byte(file)
                {
                    let ext = tb::stream_ext_ref(glue, ext_addr);
                    let at = p.wrapping_sub(ext.buf);
                    let rend = ext.state.rend.min(ext.buf_len);
                    if ext.buf != 0 && at < rend {
                        let win_len = rend.wrapping_sub(at);
                        if win_len < usize::try_from(isize::MAX).unwrap_or(0) {
                            let room = cap_val.min(win_len.wrapping_add(1));
                            let found = tb::with_delim_window(p, win_len, buf.cast::<u8>(), room, |src, dst| {
                                if room > 32 && crate::dispatch::avx2() {
                                    crate::hot::delim_copy(src, dst, d)
                                } else if room > 16 {
                                    crate::hot::delim_copy_sse2(src, dst, d)
                                } else {
                                    find_copy_small(src, dst, d)
                                }
                            });
                            if let Some(n) = found {
                                sc::set_read_ptr(file, p.wrapping_add(n));
                                return isize::try_from(n).unwrap_or(-1);
                            }
                        }
                    }
                }
            }
            -1
        });
        if hit >= 0 {
            return hit;
        }
    }
    getdelim_miss(line_ref, cap_ref, d, fp)
}

/// [`getdelim_c`] for a NULL `lineptr` or `n` argument (`EINVAL`).
#[cold]
#[inline(never)]
fn getdelim_einval() -> isize {
    crate::errno::set(Errno::EINVAL);
    -1
}

/// [`getdelim_c`] past its unlocked open-window path: locked front path when another thread may
/// use the stream, `Partial` continuation when an open window held no delimiter and fit whole in
/// `*line`, else [`getdelim_general`].
#[inline(never)]
fn getdelim_miss(
    line_ref: &mut *mut core::ffi::c_char,
    cap_ref: &mut usize,
    d: u8,
    fp: usize,
) -> isize {
    let line_addr = core::ptr::from_mut(line_ref).expose_provenance();
    let cap_addr = core::ptr::from_mut(cap_ref).expose_provenance();
    let buf = *line_ref;
    let cap_val = *cap_ref;
    let (need_lock, prefix) = if fp != 0 && fp.is_multiple_of(8) {
        Glue::with(|glue| {
            let file = tb::file_words_trusted_for_stdio(glue, fp);
            let ext_addr = sc::ext_word(file);
            if !glue.record(fp, ext_addr) {
                return (false, 0);
            }
            if !matches!(niji_rt::thread::mode::now(), niji_rt::thread::mode::Now::Alone(_)) && !sc::by_caller(file) {
                return (true, 0);
            }
            let p = file.get(word::READ_PTR).map_or(0, |w| w.load(Relaxed));
            let e = file.get(word::READ_END).map_or(0, |w| w.load(Relaxed));
            if p < e
                && !buf.is_null()
                && mode_is_byte(file)
                && file.get(word::FLAGS).map_or(0, |w| w.load(Relaxed)) & sc::ERR_SEEN == 0
            {
                let ext = tb::stream_ext_ref(glue, ext_addr);
                let at = p.wrapping_sub(ext.buf);
                let rend = ext.state.rend.min(ext.buf_len);
                if ext.buf != 0 && at < rend {
                    let win_len = rend.wrapping_sub(at);
                    if win_len < usize::try_from(isize::MAX).unwrap_or(0) && cap_val >= win_len.wrapping_add(1) {
                        let done = if win_len >= 32 && crate::dispatch::avx2() { win_len & !31 } else { 0 };
                        tb::with_delim_window(p, win_len, buf.cast::<u8>(), win_len.wrapping_add(1), |src, dst| {
                            if let (Some(to), Some(from)) = (dst.get_mut(done..win_len), src.get(done..win_len)) {
                                niji::mem::copy(to, from);
                            }
                        });
                        sc::set_read_ptr(file, p.wrapping_add(win_len));
                        return (false, win_len);
                    }
                }
            }
            (false, 0)
        })
    } else {
        (false, 0)
    };
    let r = if need_lock {
        delim_locked(fp, line_addr, cap_addr, d)
    } else {
        getdelim_general(fp, line_addr, cap_addr, d, prefix)
    };
    crate::ret::record(r)
}

/// `getdelim(&line, &n, delim, fp)`: the record's length, `None` at end of input. Inlined into
/// the exports so the front path's result stays in registers.
#[inline(always)]
pub fn getdelim(line: KResult<usize>, cap: KResult<usize>, delim: i32, fp: usize) -> KResult<Option<usize>> {
    let (line, cap) = (line?, cap?);
    let d = low_byte(delim);
    match delim_front(fp, line, cap, d) {
        Ok(n) => Ok(Some(n)),
        Err(DelimMiss::Locked) => delim_locked(fp, line, cap, d),
        Err(DelimMiss::Missed(k)) => getdelim_general(fp, line, cap, d, k),
        Err(DelimMiss::General) => getdelim_general(fp, line, cap, d, 0),
    }
}

/// [`getdelim`] past its front path: the engine's.
#[inline(never)]
fn getdelim_general(fp: usize, line: usize, cap: usize, d: u8, prefix: usize) -> KResult<Option<usize>> {
    with(fp, Locking::Locked, |g, file, ext| sc::getdelim(g, file, ext, line, cap, d, prefix))?
}

/// The `getdelim` front path (GETDELIM, D-12.19), the mirror of [`read_front`]: a whole record
/// in an open published read window on a sealed record that fits the caller's buffer.
#[inline(always)]
fn delim_front(fp: usize, line: usize, cap: usize, d: u8) -> Result<usize, DelimMiss> {
    Glue::with(|glue| {
        let Some(file) = tb::file_words_for_stdio(glue, fp) else { return Err(DelimMiss::General) };
        let Some(p) = sc::read_room(file) else { return Err(DelimMiss::General) };
        let ext = sc::ext_word(file);
        if !glue.record(fp, ext) {
            return Err(DelimMiss::General);
        }
        if matches!(niji_rt::thread::mode::now(), niji_rt::thread::mode::Now::Alone(_)) || sc::by_caller(file) {
            return tb::with_stream_ext(ext, |e| sc::getdelim_front(glue, file, e, p, (line, cap), d, true))
                .map_err(|m| if m.0 > 0 { DelimMiss::Missed(m.0) } else { DelimMiss::General });
        }
        Err(DelimMiss::Locked)
    })
}

/// [`delim_front`] under the stream's lock (another thread may use the stream): everything is
/// read again under it, else the general path.
#[inline(never)]
fn delim_locked(fp: usize, line: usize, cap: usize, d: u8) -> KResult<Option<usize>> {
    let front = Glue::with(|glue| {
        let file = tb::file_words_for_stdio(glue, fp)?;
        let (lock, ext) = sc::parts(glue, file)?;
        let me = glue.tid();
        lock.lock(&CSys, me);
        let n = sc::read_room(file).map(|p| tb::with_stream_ext(ext, |e| sc::getdelim_front(glue, file, e, p, (line, cap), d, false)));
        lock.unlock(&CSys, me);
        n
    });
    // The lock was released: the window may have changed, so a miss is not carried over.
    match front {
        Some(Ok(n)) => Ok(Some(n)),
        _ => getdelim_general(fp, line, cap, d, 0),
    }
}

/// `gets(buf)` and `__gets_chk(buf, size)`: a line without its newline. Unbounded (`size`
/// `None`): the caller vouches for the room (spec 12.5, HIST). Bounded: a longer line aborts.
pub fn gets(buf: usize, size: Option<usize>) -> KResult<Option<usize>> {
    with(stdin(), Locking::Locked, |g, file, ext| {
        let mut n = 0usize;
        loop {
            match sc::getc(g, file, ext) {
                Ok(Some(b'\n')) => break,
                Ok(Some(c)) => {
                    if size.is_some_and(|s| n.saturating_add(1) >= s) {
                        crate::ret::chk_fail();
                    }
                    conv::with_out_bytes(buf.wrapping_add(n), 1, |dst| {
                        if let Some(slot) = dst.first_mut() {
                            *slot = c;
                        }
                    });
                    n = n.saturating_add(1);
                }
                Ok(None) if n == 0 => return Ok(None),
                Ok(None) => break,
                Err(e) => return Err(e),
            }
        }
        conv::with_out_bytes(buf.wrapping_add(n), 1, |dst| {
            if let Some(slot) = dst.first_mut() {
                *slot = 0;
            }
        });
        Ok(Some(n))
    })?
}

/// `fread`: the bytes moved, and the error that stopped it. Two entries before the general
/// plumbing, both on a sealed record whose lock is held or needed by none (as [`window_front`]
/// decides): the front path when the published read window holds a byte, and an empty-window
/// entry that hands the stream straight to the engine's [`sc::read`] (the call
/// [`with`] would make, without its second `parts` and closure; for a request at least the
/// buffer's size that is [`sc::read`]'s direct path, the caller's buffer filled by the backing).
pub fn fread(out: KResult<&mut [u8]>, fp: usize, how: Locking) -> niji::stream::Transfer {
    let out = match out {
        Ok(out) => out,
        Err(e) => return niji::stream::Transfer { done: 0, error: Some(e) },
    };
    Glue::with(|glue| {
        let Some(file) = tb::file_words_for_stdio(glue, fp) else { return fread_slow(out, fp, how, Front::General) };
        let room = sc::read_room(file);
        let ext = sc::ext_word(file);
        if !glue.record(fp, ext) {
            return fread_slow(out, fp, how, Front::General);
        }
        if how != Locking::Unlocked && !matches!(niji_rt::thread::mode::now(), niji_rt::thread::mode::Now::Alone(_)) && !sc::by_caller(file) {
            // With nothing in the window the locked front path cannot apply: straight to `with`.
            return fread_slow(out, fp, how, if room.is_some() { Front::Locked } else { Front::General });
        }
        match room {
            Some(p) => match tb::with_stream_ext(ext, |e| sc::read_front(glue, file, e, p, out)) {
                Some(n) => niji::stream::Transfer { done: n, error: None },
                None => fread_engine(out, fp, ext),
            },
            None => fread_engine(out, fp, ext),
        }
    })
}

/// [`fread`]'s engine call for a sealed record `ext` of `fp` whose lock is held or needed by
/// none: exactly what [`with`] runs then.
#[inline(never)]
fn fread_engine(out: &mut [u8], fp: usize, ext: usize) -> niji::stream::Transfer {
    if tb::with_stream_ext(ext, |e| matches!(e.kind, Kind::Cookie(_))) {
        return with_cookie_call(fp, ext, false, 0, |g, f_words, e| sc::read(g, f_words, e, out));
    }
    Glue::with(|glue| {
        let file = tb::file_words_trusted_for_stdio(glue, fp);
        tb::with_stream_ext(ext, |e| sc::read(glue, file, e, out))
    })
}

/// [`fread`] past its front path: as [`fgets_slow`].
#[inline(never)]
// TIER(stdio::fread): out-of-line locked or general read path past the front buffer window.
fn fread_slow(out: &mut [u8], fp: usize, how: Locking, f: Front) -> niji::stream::Transfer {
    if f == Front::Locked
        && let Some(n) = window_locked(fp, |g, file, ext, p| sc::read_front(g, file, ext, p, out)) {
            return niji::stream::Transfer { done: n, error: None };
        }
    with(fp, how, |g, file, ext| sc::read(g, file, ext, out)).unwrap_or_else(|e| niji::stream::Transfer { done: 0, error: Some(e) })
}

/// `fwrite`: the bytes moved, and the error that stopped it. Always inlined: with the front
/// path's inline small copy a plain `#[inline]` stayed out of line (a call and a `Transfer`
/// through memory per small write, +2% instructions on uniq).
#[inline(always)]
pub fn fwrite(data: KResult<&[u8]>, fp: usize, how: Locking) -> niji::stream::Transfer {
    match data {
        Ok(d) if front_done(fp, how, d) => niji::stream::Transfer { done: d.len(), error: None },
        _ => fwrite_general(data, fp, how),
    }
}

/// `fwrite` and `fwrite_unlocked` as the exports answer: the whole elements written (`size`, `n`
/// as the caller passed them, `data` their `size * n` bytes). A write of 1 to
/// [`sc::FRONT_INLINE`] bytes that fits the open window is a leaf without a frame (checking the
/// window, record seal and buffer bounds as [`put_front`] does, an inline copy, returning `n`);
/// everything else is one jump to [`fwrite_slow`], avoiding a frame, `memcpy` call and
/// `Transfer` round trip on small writes.
#[inline(always)]
pub fn fwrite_elements(data: KResult<&[u8]>, size: usize, n: usize, fp: usize, how: Locking) -> usize {
    let d = match data {
        Ok(d) => d,
        Err(e) => return fwrite_slow(&[], size, n, fp, WriteFrom::Fail(e)),
    };
    if front_bounded(d) {
        return match put_front_ext(fp, how, d) {
            (Front::Done, _) => n,
            (Front::Locked, ext) => fwrite_locked(d, size, n, fp, ext),
            (Front::General, _) => fwrite_slow(d, size, n, fp, WriteFrom::General(how)),
        };
    }
    fwrite_slow(d, size, n, fp, WriteFrom::Start(how))
}

/// [`fwrite_elements`]'s leaf when the lock must be taken: as
/// [`fputs_locked`], in the record the leaf accepted, with no stack frame on the uncontended
/// call; every other case is one jump.
#[inline(never)]
fn fwrite_locked(d: &[u8], size: usize, n: usize, fp: usize, ext: usize) -> usize {
    if !front_bounded(d) {
        return fwrite_slow(d, size, n, fp, WriteFrom::Locked);
    }
    match front_lock_try(fp, ext, d) {
        Held::Done => n,
        Held::Missed => fwrite_slow(d, size, n, fp, WriteFrom::General(Locking::Locked)),
        Held::Wake(true) => fwrite_wake(ext, n),
        Held::Wake(false) => fwrite_wake_general(d, size, n, fp, ext),
        Held::Full => fwrite_slow(d, size, n, fp, WriteFrom::Locked),
    }
}

/// [`fwrite_locked`] after its release freed a lock another thread waits for, the bytes written:
/// wake it; `n`.
#[cold]
#[inline(never)]
fn fwrite_wake(ext: usize, n: usize) -> usize {
    Glue::with(|glue| front_wake(glue.lock_of(ext)));
    n
}

/// [`fwrite_wake`] when the front path did not apply: wake, then the general path.
#[cold]
#[inline(never)]
fn fwrite_wake_general(d: &[u8], size: usize, n: usize, fp: usize, ext: usize) -> usize {
    Glue::with(|glue| front_wake(glue.lock_of(ext)));
    fwrite_slow(d, size, n, fp, WriteFrom::General(Locking::Locked))
}

/// Where [`fwrite_slow`] takes over from [`fwrite_elements`]. With the bytes as a plain slice,
/// all of [`fwrite_slow`]'s arguments travel in registers, so the leaf reaches it by a jump.
#[derive(Clone, Copy)]
enum WriteFrom {
    /// Nothing tried yet (an empty write or one too long for the leaf).
    Start(Locking),
    /// The front path did not apply: the general path.
    General(Locking),
    /// The front path needs the stream's lock ([`put_front_locked`]), then the general path.
    Locked,
    /// The arguments name no bytes (`size * n` overflows, or a NULL buffer): this error.
    Fail(Errno),
}

/// [`fwrite_elements`] past its leaf: the answer of the front path with the lock or of the
/// general path, as [`fwrite`] gives it.
#[inline(never)]
// TIER(stdio::fwrite_elements): out-of-line locked or general write path past the front leaf.
fn fwrite_slow(d: &[u8], size: usize, n: usize, fp: usize, from: WriteFrom) -> usize {
    let t = match from {
        WriteFrom::Start(how) => fwrite(Ok(d), fp, how),
        WriteFrom::General(how) => fwrite_general(Ok(d), fp, how),
        WriteFrom::Locked if put_front_locked(fp, d) => return n,
        WriteFrom::Locked => fwrite_general(Ok(d), fp, Locking::Locked),
        WriteFrom::Fail(e) => fwrite_general(Err(e), fp, Locking::Locked),
    };
    crate::ret::elements(t, size, n)
}

/// [`fwrite`] past its front path.
#[inline(never)]
fn fwrite_general(data: KResult<&[u8]>, fp: usize, how: Locking) -> niji::stream::Transfer {
    let fail = |e| niji::stream::Transfer { done: 0, error: Some(e) };
    match data {
        Ok(data) => with(fp, how, |g, file, ext| sc::write(g, file, ext, data)).unwrap_or_else(fail),
        Err(e) => fail(e),
    }
}

/// `getw`: a native `int`.
pub fn getw(fp: usize) -> KResult<Option<i32>> {
    let mut b = [0u8; 4];
    let t = with(fp, Locking::Locked, |g, file, ext| sc::read(g, file, ext, &mut b))?;
    match (t.done, t.error) {
        (4, _) => Ok(Some(i32::from_ne_bytes(b))),
        (_, Some(e)) => Err(e),
        _ => Ok(None),
    }
}

/// `putw`: a native `int`.
pub fn putw(w: i32, fp: usize) -> KResult<()> {
    let t = with(fp, Locking::Locked, |g, file, ext| sc::write(g, file, ext, &w.to_ne_bytes()))?;
    t.error.map_or(Ok(()), Err)
}
