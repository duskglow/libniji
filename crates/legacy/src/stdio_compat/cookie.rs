//! Detached callback path for `fopencookie` streams (§12.3): neither `Slot::ext` nor `ext.buf`
//! is borrowed while a caller hook runs, so re-entrant stdio operations stay sound.

use core::sync::atomic::AtomicUsize;

use niji::error::{Errno, KResult};
use niji::stream::{Backing, Policy, Role, Transfer, Whence, RESERVE};

use super::read::{clear_indicators, input_flushes};
use super::{
    CookieStream, Env, Ext, Kind, ensure_buffer, ext_word, flush_line_buffered, load, store, whence_code,
};


/// A cookie hook's result: a negative count fails with the `errno` the hook left (`EIO` when it
/// left none that the kernel defines), as the reference library keeps it.
fn hook_result<E: Env>(env: &E, r: isize) -> KResult<usize> {
    usize::try_from(r).map_err(|_| Errno::new(env.errno()).unwrap_or(Errno::EIO))
}

/// Backing that never performs I/O, used only for pure `State` role transitions.
struct NoopBacking;

impl Backing for NoopBacking {
    fn read(&mut self, _: &mut [u8]) -> KResult<usize> {
        Err(Errno::EBADF)
    }

    fn write(&mut self, _: &[u8]) -> KResult<usize> {
        Err(Errno::EBADF)
    }

    fn seek(&mut self, _: i64, _: Whence) -> KResult<u64> {
        Err(Errno::ESPIPE)
    }
}

/// Backing that returns a precomputed seek offset so `State::seek` can update private direction state.
struct FixedSeek(u64);

impl Backing for FixedSeek {
    fn read(&mut self, _: &mut [u8]) -> KResult<usize> {
        Err(Errno::EBADF)
    }

    fn write(&mut self, _: &[u8]) -> KResult<usize> {
        Err(Errno::EBADF)
    }

    fn seek(&mut self, _: i64, _: Whence) -> KResult<u64> {
        Ok(self.0)
    }
}

/// Commit `ext` (a stack-local copy) and its `FILE` words to the slot before invoking a cookie
/// callback. Neither `Slot::ext` nor `ext.buf` is borrowed once this returns.
#[cold]
#[inline(never)]
fn cookie_commit<E: Env>(env: &E, file: &[AtomicUsize], ext: &Ext) {
    store(file, ext);
    let addr = ext_word(file);
    if addr != 0 {
        env.with_ext(addr, |slot| *slot = *ext);
    }
}

/// Reload `ext` from the slot and `FILE` words after a cookie callback returns so any re-entrant
/// changes (`clearerr`, `fwrite`, `fread`, `fflush`, `fclose`, `setvbuf`) are observed.
#[cold]
#[inline(never)]
fn cookie_reload<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) {
    let addr = ext_word(file);
    if addr != 0 {
        env.with_ext(addr, |slot| *ext = *slot);
    }
    load(file, ext);
}

/// Transition an idle writable cookie stream into `Role::Writing` with an empty window without
/// calling any backing hook.
#[cold]
#[inline(never)]
fn cookie_start_writing<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) {
    if ext.buf == 0 && ensure_buffer(env, file, ext).is_err() {
        return;
    }
    env.with_bytes_mut(ext.buf, ext.buf_len, |buf| {
        let _ = ext.state.write(buf, &mut NoopBacking, &[]);
    });
}

/// Record a failed cookie write unless a re-entrant `fclose` already closed the stream.
#[cold]
#[inline(never)]
fn cookie_write_failed(file: &[AtomicUsize], ext: &mut Ext, e: Errno) {
    if ext.kind == Kind::Closed {
        return;
    }
    ext.state.write_failed(e);
    store(file, ext);
}

/// Invoke a cookie read hook into `dst` (which must not borrow `ext.buf`).
#[cold]
#[inline(never)]
fn cookie_call_read<E: Env>(
    env: &E,
    file: &[AtomicUsize],
    ext: &mut Ext,
    c: CookieStream,
    dst: &mut [u8],
) -> KResult<usize> {
    if c.read == 0 {
        return Err(Errno::EBADF);
    }
    cookie_commit(env, file, ext);
    let r = env.call3(c.read, c.cookie, dst.as_mut_ptr().expose_provenance(), dst.len());
    let res = hook_result(env, r);
    cookie_reload(env, file, ext);
    res
}

/// Invoke a cookie write hook on `data` (which must not borrow `ext.buf`).
#[cold]
#[inline(never)]
fn cookie_call_write<E: Env>(
    env: &E,
    file: &[AtomicUsize],
    ext: &mut Ext,
    c: CookieStream,
    data: &[u8],
) -> KResult<usize> {
    if c.write == 0 {
        return Err(Errno::EBADF);
    }
    cookie_commit(env, file, ext);
    let r = env.call3(c.write, c.cookie, data.as_ptr().expose_provenance(), data.len());
    let res = match hook_result(env, r) {
        Ok(0) => Err(Errno::EIO),
        other => other,
    };
    cookie_reload(env, file, ext);
    res
}

/// Invoke a cookie seek hook with a stack-local offset.
#[cold]
#[inline(never)]
fn cookie_call_seek<E: Env>(
    env: &E,
    file: &[AtomicUsize],
    ext: &mut Ext,
    c: CookieStream,
    offset: i64,
    whence: Whence,
) -> KResult<u64> {
    if c.seek == 0 {
        return Err(Errno::ESPIPE);
    }
    cookie_commit(env, file, ext);
    let mut off = offset;
    let code = usize::try_from(whence_code(whence)).unwrap_or(0);
    let r = env.call3(c.seek, c.cookie, core::ptr::from_mut(&mut off).expose_provenance(), code);
    let res = if r != 0 {
        Err(Errno::new(env.errno()).unwrap_or(Errno::EIO))
    } else {
        u64::try_from(off).map_err(|_| Errno::EINVAL)
    };
    cookie_reload(env, file, ext);
    res
}

/// Set the error indicator and publish `file` unless the stream was closed re-entrantly.
fn cookie_mark_err(file: &[AtomicUsize], ext: &mut Ext) {
    if ext.kind != Kind::Closed {
        ext.state.err = true;
        store(file, ext);
    }
}

/// Detach and write pending bytes `buf[RESERVE..upto]` of a cookie stream so neither `Slot::ext`
/// nor `ext.buf` is borrowed across the write callback and nested flushes do not re-flush them.
#[cold]
#[inline(never)]
fn cookie_drain_to<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, upto: usize) -> KResult<()> {
    if ext.state.role() != Role::Writing {
        return Ok(());
    }
    let Kind::Cookie(c) = ext.kind else { return Err(Errno::EBADF) };
    let mut remaining = upto.saturating_sub(RESERVE);
    if remaining == 0 {
        if upto >= ext.state.wpos {
            ext.state.purge();
        }
        return Ok(());
    }
    let mut stack_buf = [0u8; 512];
    let mut heap_buf = niji::mem::TryVec::<u8>::new();
    let use_heap = remaining > stack_buf.len() && heap_buf.reserve(remaining).is_ok();
    while remaining > 0 {
        if ext.kind == Kind::Closed {
            return Err(Errno::EBADF);
        }
        if ext.buf == 0 || ext.state.role() != Role::Writing {
            break;
        }
        let chunk_len = if use_heap { remaining } else { remaining.min(stack_buf.len()) };
        let take_end = RESERVE + chunk_len;
        let staged_len = env.with_bytes_mut(ext.buf, ext.buf_len, |buf| {
            let actual_end = take_end.min(ext.state.wpos).min(buf.len());
            let src = buf.get(RESERVE..actual_end).unwrap_or(&[]);
            let n = src.len();
            if use_heap {
                heap_buf.clear();
                let _ = heap_buf.extend_from_slice(src);
            } else if let Some(d) = stack_buf.get_mut(..n) {
                niji::mem::copy(d, src);
            }
            if actual_end >= ext.state.wpos {
                ext.state.purge();
            } else {
                let rest = ext.state.wpos - actual_end;
                buf.copy_within(actual_end..ext.state.wpos, RESERVE);
                ext.state.wpos = RESERVE + rest;
                ext.state.wend = if ext.state.policy == Policy::Full { ext.buf_len } else { ext.state.wpos };
            }
            n
        });
        if staged_len == 0 {
            break;
        }
        remaining = remaining.saturating_sub(staged_len);
        let staged: &[u8] = if use_heap { heap_buf.as_slice() } else { stack_buf.get(..staged_len).unwrap_or(&[]) };
        let mut from = 0usize;
        while from < staged.len() {
            if ext.kind == Kind::Closed {
                return Err(Errno::EBADF);
            }
            let piece = staged.get(from..).unwrap_or(&[]);
            match cookie_call_write(env, file, ext, c, piece) {
                Ok(n) if n > 0 => from += n.min(piece.len()),
                Ok(_) => {
                    cookie_write_failed(file, ext, Errno::EIO);
                    return Err(Errno::EIO);
                }
                Err(e) => {
                    cookie_write_failed(file, ext, e);
                    return Err(e);
                }
            }
        }
    }
    Ok(())
}

/// Prepare a cookie stream for reading, draining any pending output first.
#[cold]
#[inline(never)]
fn cookie_enter_reading<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<()> {
    if !ext.state.readable {
        ext.state.err = true;
        store(file, ext);
        return Err(Errno::EBADF);
    }
    if ext.state.role() == Role::Writing {
        let wpos = ext.state.wpos;
        cookie_drain_to(env, file, ext, wpos)?;
        if ext.kind == Kind::Closed {
            return Err(Errno::EBADF);
        }
    }
    if ext.state.role() == Role::Idle {
        ext.state.begin_reading();
    }
    Ok(())
}

/// Prepare a cookie stream for writing, giving back unread bytes via `c.seek` when possible.
#[cold]
#[inline(never)]
fn cookie_enter_writing<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<()> {
    if !ext.state.writable {
        cookie_mark_err(file, ext);
        return Err(Errno::EBADF);
    }
    if ext.state.role() == Role::Reading {
        let unread = ext.state.unread();
        if unread > 0 && !ext.state.append {
            let back_by = i64::try_from(unread).map_err(|_| Errno::EOVERFLOW)?;
            let Kind::Cookie(c) = ext.kind else { return Err(Errno::EBADF) };
            match cookie_call_seek(env, file, ext, c, -back_by, Whence::Cur) {
                Ok(_) | Err(Errno::ESPIPE) => {}
                Err(e) => {
                    cookie_mark_err(file, ext);
                    return Err(e);
                }
            }
        }
        if ext.kind == Kind::Closed {
            return Err(Errno::EBADF);
        }
        if ext.state.role() == Role::Reading {
            ext.state.purge();
        }
    }
    if ext.state.role() == Role::Idle {
        cookie_start_writing(env, file, ext);
    }
    Ok(())
}

/// Fill a cookie stream's read buffer through a detached staging buffer so `ext.buf` is not
/// borrowed across `c.read`.
#[cold]
#[inline(never)]
fn cookie_fill<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<usize> {
    ext.state.rpos = RESERVE;
    ext.state.rend = RESERVE;
    ext.state.win_known = false;
    if ext.state.eof {
        return Ok(0);
    }
    let Kind::Cookie(c) = ext.kind else { return Err(Errno::EBADF) };
    let cap = ext.buf_len.saturating_sub(RESERVE);
    if cap == 0 {
        return Ok(0);
    }
    let mut stack_buf = [0u8; 512];
    let mut heap_buf = niji::mem::TryVec::<u8>::new();
    if cap <= stack_buf.len() {
        let dst = stack_buf.get_mut(..cap).unwrap_or(&mut []);
        let r = cookie_call_read(env, file, ext, c, dst);
        cookie_finish_fill(env, file, ext, dst, r)
    } else if heap_buf.resize(cap, 0).is_ok() {
        let dst = heap_buf.as_mut_slice();
        let r = cookie_call_read(env, file, ext, c, dst);
        cookie_finish_fill(env, file, ext, dst, r)
    } else {
        let r = cookie_call_read(env, file, ext, c, &mut stack_buf);
        cookie_finish_fill(env, file, ext, &stack_buf, r)
    }
}

/// Copy staged bytes from `cookie_fill` into the stream's current buffer after `c.read` returns.
#[cold]
#[inline(never)]
fn cookie_finish_fill<E: Env>(
    env: &E,
    file: &[AtomicUsize],
    ext: &mut Ext,
    src: &[u8],
    r: KResult<usize>,
) -> KResult<usize> {
    if ext.kind == Kind::Closed {
        return Err(Errno::EBADF);
    }
    match r {
        Ok(0) => {
            ext.state.eof = true;
            store(file, ext);
            Ok(0)
        }
        Ok(n) => {
            if ext.state.role() == Role::Writing && ext.state.pending() > 0 {
                let wpos = ext.state.wpos;
                let _ = cookie_drain_to(env, file, ext, wpos);
                if ext.kind == Kind::Closed {
                    return Err(Errno::EBADF);
                }
            }
            let n = n.min(src.len());
            if ext.buf == 0 {
                ensure_buffer(env, file, ext)?;
            }
            let k = n.min(ext.buf_len.saturating_sub(RESERVE));
            env.with_bytes_mut(ext.buf, ext.buf_len, |buf| {
                if let (Some(dst), Some(bytes)) = (buf.get_mut(RESERVE..RESERVE + k), src.get(..k)) {
                    niji::mem::copy(dst, bytes);
                }
            });
            ext.state.begin_reading();
            ext.state.rend = RESERVE + k;
            store(file, ext);
            Ok(k)
        }
        Err(e) => {
            ext.state.err = true;
            store(file, ext);
            Err(e)
        }
    }
}

/// Give back read-ahead on a reading cookie stream during `fflush`.
#[cold]
#[inline(never)]
fn cookie_flush_reading<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<()> {
    let Kind::Cookie(c) = ext.kind else { return Err(Errno::EBADF) };
    let unread = i64::try_from(ext.state.unread()).map_err(|_| Errno::EOVERFLOW)?;
    let r = cookie_call_seek(env, file, ext, c, -unread, Whence::Cur);
    if ext.kind == Kind::Closed {
        return match r {
            Ok(_) | Err(Errno::ESPIPE) => Ok(()),
            Err(e) => Err(e),
        };
    }
    match r {
        Ok(_) => {
            ext.state.purge();
            store(file, ext);
            Ok(())
        }
        Err(Errno::ESPIPE) => {
            store(file, ext);
            Ok(())
        }
        Err(e) => {
            cookie_mark_err(file, ext);
            Err(e)
        }
    }
}

/// Flush a cookie stream without holding `Slot::ext` or `ext.buf` across callbacks.
#[cold]
#[inline(never)]
pub(super) fn cookie_flush<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<()> {
    if ext.kind == Kind::Closed {
        return Err(Errno::EBADF);
    }
    if ext.buf == 0 {
        return Ok(());
    }
    load(file, ext);
    match ext.state.role() {
        Role::Writing => {
            let wpos = ext.state.wpos;
            let r = cookie_drain_to(env, file, ext, wpos);
            if ext.kind != Kind::Closed {
                store(file, ext);
            }
            r
        }
        Role::Reading => cookie_flush_reading(env, file, ext),
        Role::Idle => Ok(()),
    }
}

/// Write `data` to a cookie stream without holding `Slot::ext` or `ext.buf` across callbacks.
#[cold]
#[inline(never)]
pub(super) fn cookie_write<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, data: &[u8]) -> Transfer {
    if ext.kind == Kind::Closed {
        return Transfer { done: 0, error: Some(Errno::EBADF) };
    }
    if let Err(e) = ensure_buffer(env, file, ext) {
        return Transfer { done: 0, error: Some(e) };
    }
    load(file, ext);
    if let Err(e) = cookie_enter_writing(env, file, ext) {
        return Transfer { done: 0, error: Some(e) };
    }
    if ext.kind == Kind::Closed {
        return Transfer { done: 0, error: Some(Errno::EBADF) };
    }
    let cap = ext.buf_len.saturating_sub(RESERVE);
    if ext.state.policy == Policy::Unbuffered || data.len() >= cap {
        cookie_write_direct(env, file, ext, data)
    } else {
        cookie_write_buffered(env, file, ext, data)
    }
}

/// Unbuffered or large write-through on a cookie stream.
#[cold]
#[inline(never)]
fn cookie_write_direct<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, data: &[u8]) -> Transfer {
    let wpos = ext.state.wpos;
    if let Err(e) = cookie_drain_to(env, file, ext, wpos) {
        return Transfer { done: 0, error: Some(e) };
    }
    let mut done = 0usize;
    while done < data.len() {
        let Kind::Cookie(c) = ext.kind else {
            return Transfer { done, error: Some(Errno::EBADF) };
        };
        let chunk = data.get(done..).unwrap_or(&[]);
        match cookie_call_write(env, file, ext, c, chunk) {
            Ok(n) if n > 0 => done += n.min(chunk.len()),
            Ok(_) => {
                cookie_mark_err(file, ext);
                return Transfer { done, error: Some(Errno::EIO) };
            }
            Err(e) => {
                cookie_mark_err(file, ext);
                return Transfer { done, error: Some(e) };
            }
        }
    }
    if ext.kind != Kind::Closed {
        if ext.state.role() == Role::Idle {
            cookie_start_writing(env, file, ext);
        }
        store(file, ext);
    }
    Transfer { done, error: None }
}

/// Buffered write on a cookie stream, flushing on buffer full or line-buffered newline.
#[cold]
#[inline(never)]
fn cookie_write_buffered<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, data: &[u8]) -> Transfer {
    let mut done = 0usize;
    while done < data.len() {
        if let Err(e) = cookie_prepare_write_slot(env, file, ext) {
            return Transfer { done, error: Some(e) };
        }
        let n = (ext.buf_len - ext.state.wpos).min(data.len() - done);
        if n == 0 {
            break;
        }
        env.with_bytes_mut(ext.buf, ext.buf_len, |buf| {
            if let (Some(dst), Some(src)) = (buf.get_mut(ext.state.wpos..ext.state.wpos + n), data.get(done..done + n)) {
                niji::mem::copy(dst, src);
            }
        });
        ext.state.wpos += n;
        done += n;
    }
    if ext.kind == Kind::Closed {
        return Transfer { done, error: None };
    }
    ext.state.wend = if ext.state.policy == Policy::Full { ext.buf_len } else { ext.state.wpos };
    if ext.state.policy == Policy::Line && data.contains(&b'\n') {
        let last = env
            .bytes(ext.buf, ext.buf_len)
            .get(RESERVE..ext.state.wpos)
            .and_then(|p| p.iter().rposition(|&c| c == b'\n'));
        if let Some(i) = last {
            if let Err(e) = cookie_drain_to(env, file, ext, RESERVE + i + 1) {
                return Transfer { done, error: Some(e) };
            }
            if ext.kind != Kind::Closed && ext.state.role() == Role::Idle {
                cookie_start_writing(env, file, ext);
            }
        }
    }
    if ext.kind != Kind::Closed {
        store(file, ext);
    }
    Transfer { done, error: None }
}

/// Ensure a cookie stream is open, writing, and has buffer room for at least one byte.
#[cold]
#[inline(never)]
fn cookie_prepare_write_slot<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<()> {
    loop {
        if ext.kind == Kind::Closed {
            return Err(Errno::EBADF);
        }
        if ext.buf == 0 {
            ensure_buffer(env, file, ext)?;
        }
        if ext.state.role() != Role::Writing {
            cookie_enter_writing(env, file, ext)?;
        }
        if ext.state.wpos < ext.buf_len {
            return Ok(());
        }
        let wpos = ext.state.wpos;
        cookie_drain_to(env, file, ext, wpos)?;
        if ext.kind == Kind::Closed {
            return Err(Errno::EBADF);
        }
        if ext.buf == 0 {
            ensure_buffer(env, file, ext)?;
        }
        if ext.state.role() == Role::Idle {
            cookie_start_writing(env, file, ext);
        }
    }
}

/// Read one byte from a cookie stream.
#[cold]
#[inline(never)]
pub(super) fn cookie_getc<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<Option<u8>> {
    if ext.kind == Kind::Closed {
        return Err(Errno::EBADF);
    }
    ensure_buffer(env, file, ext)?;
    load(file, ext);
    if ext.state.role() != Role::Reading || ext.state.rpos >= ext.state.rend {
        cookie_enter_reading(env, file, ext)?;
        if ext.state.rpos >= ext.state.rend && cookie_fill(env, file, ext)? == 0 {
            return Ok(None);
        }
    }
    if ext.kind == Kind::Closed || ext.buf == 0 {
        return Err(Errno::EBADF);
    }
    let b = env.bytes(ext.buf, ext.buf_len).get(ext.state.rpos).copied().ok_or(Errno::EINVAL)?;
    ext.state.rpos += 1;
    store(file, ext);
    Ok(Some(b))
}

/// Ensure a non-empty read window on a cookie stream and return its length.
#[cold]
#[inline(never)]
pub(super) fn cookie_window<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<usize> {
    if ext.kind == Kind::Closed {
        return Err(Errno::EBADF);
    }
    ensure_buffer(env, file, ext)?;
    load(file, ext);
    if ext.state.role() != Role::Reading || ext.state.rpos >= ext.state.rend {
        cookie_enter_reading(env, file, ext)?;
        if ext.state.rpos >= ext.state.rend {
            cookie_fill(env, file, ext)?;
        }
    }
    if ext.kind == Kind::Closed {
        return Err(Errno::EBADF);
    }
    store(file, ext);
    Ok(ext.state.rend.saturating_sub(ext.state.rpos))
}

/// Read up to `out.len()` bytes from a cookie stream.
#[cold]
#[inline(never)]
pub(super) fn cookie_read<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, out: &mut [u8]) -> Transfer {
    if ext.kind == Kind::Closed {
        return Transfer { done: 0, error: Some(Errno::EBADF) };
    }
    if let Err(e) = ensure_buffer(env, file, ext) {
        return Transfer { done: 0, error: Some(e) };
    }
    load(file, ext);
    let mut done = 0usize;
    if let Err(e) = cookie_enter_reading(env, file, ext) {
        return Transfer { done, error: Some(e) };
    }
    while done < out.len() {
        if ext.kind == Kind::Closed {
            return Transfer { done, error: Some(Errno::EBADF) };
        }
        let avail = if ext.state.role() == Role::Reading {
            ext.state.rend.saturating_sub(ext.state.rpos)
        } else {
            0
        };
        if avail > 0 && ext.buf != 0 {
            let n = avail.min(out.len() - done);
            let buf = env.bytes(ext.buf, ext.buf_len);
            let src = buf.get(ext.state.rpos..ext.state.rpos + n);
            if let (Some(dst), Some(src)) = (out.get_mut(done..done + n), src) {
                niji::mem::copy(dst, src);
            }
            ext.state.rpos += n;
            done += n;
            continue;
        }
        if ext.buf == 0
            && let Err(e) = ensure_buffer(env, file, ext) {
                return Transfer { done, error: Some(e) };
            }
        if ext.state.role() != Role::Reading
            && let Err(e) = cookie_enter_reading(env, file, ext) {
                return Transfer { done, error: Some(e) };
            }
        let cap = ext.buf_len.saturating_sub(RESERVE);
        if out.len() - done >= cap {
            match cookie_read_direct_chunk(env, file, ext, out.get_mut(done..).unwrap_or(&mut [])) {
                Ok(0) => break,
                Ok(n) => done += n,
                Err(e) => return Transfer { done, error: Some(e) },
            }
        } else {
            match cookie_fill(env, file, ext) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) => return Transfer { done, error: Some(e) },
            }
        }
    }
    if ext.kind != Kind::Closed {
        store(file, ext);
    }
    Transfer { done, error: None }
}

/// Direct read of one chunk into `dst` on a cookie stream.
#[cold]
#[inline(never)]
fn cookie_read_direct_chunk<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, dst: &mut [u8]) -> KResult<usize> {
    if ext.state.eof {
        return Ok(0);
    }
    ext.state.win_known = false;
    let Kind::Cookie(c) = ext.kind else { return Err(Errno::EBADF) };
    match cookie_call_read(env, file, ext, c, dst) {
        Ok(0) => {
            if ext.kind != Kind::Closed {
                ext.state.eof = true;
                store(file, ext);
            }
            Ok(0)
        }
        Ok(n) => Ok(n.min(dst.len())),
        Err(e) => {
            cookie_mark_err(file, ext);
            Err(e)
        }
    }
}

/// Push `c` back into a cookie stream.
#[cold]
#[inline(never)]
pub(super) fn cookie_ungetc<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, c: u8) -> KResult<()> {
    if ext.kind == Kind::Closed {
        return Err(Errno::EBADF);
    }
    ensure_buffer(env, file, ext)?;
    load(file, ext);
    cookie_enter_reading(env, file, ext)?;
    if ext.kind == Kind::Closed || ext.buf == 0 {
        return Err(Errno::EBADF);
    }
    if ext.state.rpos == 0 {
        store(file, ext);
        return Err(Errno::EAGAIN);
    }
    ext.state.rpos -= 1;
    env.with_bytes_mut(ext.buf, ext.buf_len, |buf| -> KResult<()> {
        let slot = buf.get_mut(ext.state.rpos).ok_or(Errno::EINVAL)?;
        if ext.state.rpos >= RESERVE && *slot != c {
            ext.state.win_known = false;
        }
        *slot = c;
        Ok(())
    })?;
    ext.state.eof = false;
    store(file, ext);
    Ok(())
}

/// Read a line piece into `out` from a cookie stream (`fgets`).
#[cold]
#[inline(never)]
pub(super) fn cookie_read_line_into<E: Env>(
    env: &E,
    file: &[AtomicUsize],
    ext: &mut Ext,
    delim: u8,
    out: &mut [u8],
    once: bool,
) -> KResult<(usize, bool)> {
    if ext.kind == Kind::Closed {
        return Err(Errno::EBADF);
    }
    ensure_buffer(env, file, ext)?;
    load(file, ext);
    cookie_enter_reading(env, file, ext)?;
    let mut total = 0usize;
    let mut may_fill = true;
    while total < out.len() {
        if ext.kind == Kind::Closed {
            return Err(Errno::EBADF);
        }
        if ext.state.role() != Role::Reading || ext.state.rpos >= ext.state.rend {
            if !may_fill {
                store(file, ext);
                return Ok((total, false));
            }
            if ext.state.role() != Role::Reading {
                cookie_enter_reading(env, file, ext)?;
            }
            if cookie_fill(env, file, ext)? == 0 {
                if ext.kind != Kind::Closed {
                    store(file, ext);
                }
                return Ok((total, true));
            }
        }
        may_fill = !once;
        if ext.kind == Kind::Closed || ext.buf == 0 {
            return Err(Errno::EBADF);
        }
        let buf = env.bytes(ext.buf, ext.buf_len);
        let window = buf.get(ext.state.rpos..ext.state.rend).unwrap_or(&[]);
        let window = window.get(..window.len().min(out.len() - total)).unwrap_or(&[]);
        let (n, found) = match env.find(window, delim) {
            Some(i) => (i + 1, true),
            None => (window.len(), false),
        };
        if let (Some(dst), Some(src)) = (out.get_mut(total..total + n), window.get(..n)) {
            niji::mem::copy(dst, src);
        }
        ext.state.rpos += n;
        total += n;
        if found || n == 0 {
            store(file, ext);
            return Ok((total, true));
        }
    }
    if ext.kind != Kind::Closed {
        store(file, ext);
    }
    Ok((total, true))
}

/// Read until `delim` from a cookie stream into `sink` (`getdelim`, `read_record`).
#[cold]
#[inline(never)]
pub(super) fn cookie_read_until<E: Env>(
    env: &E,
    file: &[AtomicUsize],
    ext: &mut Ext,
    delim: u8,
    sink: &mut dyn FnMut(&[u8]) -> KResult<()>,
) -> KResult<usize> {
    if ext.kind == Kind::Closed {
        return Err(Errno::EBADF);
    }
    ensure_buffer(env, file, ext)?;
    load(file, ext);
    cookie_enter_reading(env, file, ext)?;
    let mut total = 0usize;
    loop {
        if ext.kind == Kind::Closed {
            return Err(Errno::EBADF);
        }
        if ext.state.role() != Role::Reading || ext.state.rpos >= ext.state.rend {
            if ext.state.role() != Role::Reading {
                cookie_enter_reading(env, file, ext)?;
            }
            if cookie_fill(env, file, ext)? == 0 {
                if ext.kind != Kind::Closed {
                    store(file, ext);
                }
                return Ok(total);
            }
        }
        if ext.kind == Kind::Closed || ext.buf == 0 {
            return Err(Errno::EBADF);
        }
        let step = {
            let buf = env.bytes(ext.buf, ext.buf_len);
            let window = buf.get(ext.state.rpos..ext.state.rend).unwrap_or(&[]);
            let (n, found) = match env.find(window, delim) {
                Some(i) => (i + 1, true),
                None => (window.len(), false),
            };
            sink(window.get(..n).unwrap_or(&[])).map(|()| (n, found))
        };
        let (n, found) = match step {
            Ok(v) => v,
            Err(e) => {
                store(file, ext);
                return Err(e);
            }
        };
        ext.state.rpos += n;
        total += n;
        if found || n == 0 {
            store(file, ext);
            return Ok(total);
        }
    }
}

/// Query the logical position of a cookie stream (`ftello`).
#[cold]
#[inline(never)]
pub(super) fn cookie_tell<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<u64> {
    if ext.kind == Kind::Closed {
        return Err(Errno::EBADF);
    }
    load(file, ext);
    let Kind::Cookie(c) = ext.kind else { return Err(Errno::EBADF) };
    let whence = if ext.state.role() == Role::Writing && ext.state.append { Whence::End } else { Whence::Cur };
    let at = cookie_call_seek(env, file, ext, c, 0, whence)?;
    if ext.kind == Kind::Closed {
        return Err(Errno::EBADF);
    }
    let unread = u64::try_from(ext.state.unread()).map_err(|_| Errno::EOVERFLOW)?;
    let pending = u64::try_from(ext.state.pending()).map_err(|_| Errno::EOVERFLOW)?;
    let p = at.checked_sub(unread).and_then(|p| p.checked_add(pending)).ok_or(Errno::EINVAL)?;
    store(file, ext);
    p.checked_sub(u64::try_from(ext.wide.back_bytes()).unwrap_or(u64::MAX)).ok_or(Errno::EIO)
}

/// Reposition a cookie stream (`fseeko`, `rewind`).
#[cold]
#[inline(never)]
pub(super) fn cookie_seek<E: Env>(
    env: &E,
    file: &[AtomicUsize],
    ext: &mut Ext,
    offset: i64,
    whence: Whence,
    rewind: bool,
) -> KResult<u64> {
    if ext.kind == Kind::Closed {
        if rewind {
            clear_indicators(file);
        }
        return Err(Errno::EBADF);
    }
    ensure_buffer(env, file, ext)?;
    load(file, ext);
    let (target, from) = match whence {
        Whence::Cur => {
            let Kind::Cookie(c) = ext.kind else { return Err(Errno::EBADF) };
            let w = if ext.state.role() == Role::Writing && ext.state.append { Whence::End } else { Whence::Cur };
            let at = cookie_call_seek(env, file, ext, c, 0, w)?;
            if ext.kind == Kind::Closed {
                return Err(Errno::EBADF);
            }
            let unread = u64::try_from(ext.state.unread()).map_err(|_| Errno::EOVERFLOW)?;
            let pending = u64::try_from(ext.state.pending()).map_err(|_| Errno::EOVERFLOW)?;
            let here = at.checked_sub(unread).and_then(|p| p.checked_add(pending)).ok_or(Errno::EINVAL)?;
            let here = i64::try_from(here).map_err(|_| Errno::EOVERFLOW)?;
            (here.checked_add(offset).ok_or(Errno::EOVERFLOW)?, Whence::Set)
        }
        w => (offset, w),
    };
    if from == Whence::Set && target < 0 {
        if rewind {
            ext.state.eof = false;
            ext.state.err = false;
            store(file, ext);
        }
        return Err(Errno::EINVAL);
    }
    if ext.state.role() == Role::Writing {
        let wpos = ext.state.wpos;
        if let Err(e) = cookie_drain_to(env, file, ext, wpos) {
            if rewind && ext.kind != Kind::Closed {
                ext.state.eof = false;
                ext.state.err = false;
                store(file, ext);
            }
            return Err(e);
        }
    }
    let Kind::Cookie(c) = ext.kind else { return Err(Errno::EBADF) };
    let r = cookie_call_seek(env, file, ext, c, target, from);
    if ext.kind == Kind::Closed {
        return r;
    }
    match r {
        Ok(at) => {
            ext.state.purge();
            let _ = ext.state.seek(&mut [], &mut FixedSeek(at), 0, Whence::Set);
            if rewind {
                ext.state.err = false;
            }
            ext.wide.forget_input();
            store(file, ext);
            Ok(at)
        }
        Err(e) => {
            if rewind {
                ext.state.eof = false;
                ext.state.err = false;
            }
            store(file, ext);
            Err(e)
        }
    }
}

/// Close a cookie stream: free its buffer and mark `Kind::Closed` before invoking `c.close` so
/// re-entrant calls cannot alias `Slot::ext`, touch the freed buffer, or run `c.close` twice.
#[cold]
#[inline(never)]
pub(super) fn cookie_close<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, c: CookieStream) -> KResult<()> {
    if ext.buf_owned && ext.buf != 0 {
        env.free(ext.buf);
    }
    ext.buf = 0;
    ext.buf_len = 0;
    ext.buf_owned = false;
    ext.state.purge();
    ext.kind = Kind::Closed;
    cookie_commit(env, file, ext);
    if c.close == 0 {
        return Ok(());
    }
    let r = env.call3(c.close, c.cookie, 0, 0);
    cookie_reload(env, file, ext);
    if r != 0 { Err(Errno::EIO) } else { Ok(()) }
}

/// Flush line-buffered streams before input if `ext`'s policy requires it, committing and
/// reloading a cookie stream around the flush so any flush on the same stream stays in sync.
pub(super) fn maybe_flush_lbf<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) {
    if input_flushes(ext) {
        if matches!(ext.kind, Kind::Cookie(_)) {
            cookie_commit(env, file, ext);
            flush_line_buffered(env, true);
            cookie_reload(env, file, ext);
        } else {
            flush_line_buffered(env, true);
        }
    }
}

/// Run `f` on a locked cookie stream during a list walk, pinning the slot and copying `Ext` onto
/// the stack so callbacks never alias `Slot::ext` and the lock unlocks before any deferred free.
#[cold]
#[inline(never)]
pub(super) fn with_cookie_locked<E: Env, R>(
    env: &E,
    fp: usize,
    ext_addr: usize,
    me: u32,
    f: impl FnOnce(&[AtomicUsize], &mut Ext) -> R,
) -> R {
    struct Pin<'a, E: Env> {
        env: &'a E,
        fp: usize,
        ext: usize,
    }
    impl<E: Env> Drop for Pin<'_, E> {
        fn drop(&mut self) {
            self.env.cookie_leave(self.fp, self.ext);
        }
    }
    struct Unlock<'a, E: Env> {
        env: &'a E,
        ext: usize,
        me: u32,
    }
    impl<E: Env> Drop for Unlock<'_, E> {
        fn drop(&mut self) {
            self.env.lock_of(self.ext).unlock(self.env.sys(), self.me);
        }
    }
    env.cookie_enter(ext_addr);
    let _pin = Pin { env, fp, ext: ext_addr };
    let _unlock = Unlock { env, ext: ext_addr, me };
    let mut local = env.with_ext(ext_addr, |e| *e);
    let r = {
        let file = env.file_at(fp);
        f(file, &mut local)
    };
    env.with_ext(ext_addr, |slot| {
        if slot.kind != Kind::Closed {
            *slot = local;
        }
    });
    r
}
