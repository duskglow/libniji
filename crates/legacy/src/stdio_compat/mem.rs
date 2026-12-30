//! Memory-backed streams (`fmemopen`, `open_memstream`, `open_wmemstream`, §12.3).

use core::sync::atomic::AtomicUsize;

use niji::error::{Errno, KResult};

use super::{Env, Ext, GrowStream, Kind, MemStream, Mode, run};

/// A write to a fixed buffer (the reference library's observed rules, §12.3): as much as fits;
/// in the modes that keep a NUL after the data, a write that would run past the end stops one
/// byte short, and a NUL follows the data whenever it ends before the buffer does.
#[inline(never)]
pub(super) fn mem_write<E: Env>(env: &E, m: &mut MemStream, data: &[u8]) -> KResult<usize> {
    if m.append && !m.old {
        m.pos = m.len;
    }
    let add_nul = usize::from(m.nul && data.last() != Some(&0));
    let mut n = data.len();
    if m.pos + n > m.size {
        if m.pos + add_nul >= m.size {
            return Err(Errno::ENOSPC);
        }
        n = m.size - m.pos - add_nul;
    }
    env.with_bytes_mut(m.addr, m.size, |buf| {
        if let (Some(d), Some(s)) = (buf.get_mut(m.pos..m.pos + n), data.get(..n)) {
            niji::mem::copy(d, s);
        }
        m.pos += n;
        if m.pos > m.len {
            m.len = m.pos;
            if m.len < m.size && add_nul == 1
                && let Some(b) = buf.get_mut(m.len) {
                    *b = 0;
                }
        }
    });
    Ok(n)
}

/// An `fmemopen` stream's backing for `mode` over the `size` bytes at `addr` (`owned`: the
/// library allocated them, zeroed): `r` and `r+` hold `size` bytes of data, `w` none (`w+`
/// also stores a NUL first), `a` up to the first NUL.
///
/// `old` is the `fmemopen@GLIBC_2.2.5` contract (probe record `spec/behaviour/compat.glibc.txt`):
/// `w` stores a NUL first without `+` too, `r+` holds the data up to the first NUL (its
/// `SEEK_END`), and every writable mode keeps a NUL after the data.
pub fn mem_backing<E: Env>(env: &E, addr: usize, size: usize, m: &Mode, owned: bool, old: bool) -> MemStream {
    let (len, pos) = env.with_bytes_mut(addr, size, |buf| {
        let strlen = |buf: &[u8]| buf.iter().position(|&b| b == 0).unwrap_or(size);
        match m.first {
            b'r' if old && m.write => (strlen(buf), 0),
            b'r' => (size, 0),
            b'w' => {
                if (old || (m.read && m.write))
                    && let Some(b) = buf.first_mut() {
                        *b = 0;
                    }
                (0, 0)
            }
            _ => {
                let l = strlen(buf);
                (l, l)
            }
        }
    });
    MemStream { addr, size, len, pos, owned, old, append: m.append, nul: old || m.first != b'r' }
}

/// Room in a growing buffer for `end` bytes and the terminator after them (and after `filled`).
fn grow_reserve<E: Env>(env: &E, g: &mut GrowStream, end: usize) -> KResult<()> {
    let unit = if g.wide { 4 } else { 1 };
    let need = end.max(g.filled).checked_add(unit).ok_or(Errno::ENOMEM)?;
    if need > g.cap {
        let cap = need.max(g.cap.saturating_mul(2)).max(64);
        let nb = env.realloc(g.buf, cap);
        if nb == 0 {
            return Err(Errno::ENOMEM);
        }
        g.buf = nb;
        g.cap = cap;
    }
    Ok(())
}

/// Extend a growing buffer's bytes to `at` with zeros and a terminator (a seek past them);
/// nothing changes if that fails.
pub(super) fn grow_fill<E: Env>(env: &E, g: &mut GrowStream, at: usize) -> KResult<()> {
    if at <= g.filled {
        return Ok(());
    }
    grow_reserve(env, g, at)?;
    let unit = if g.wide { 4 } else { 1 };
    env.with_bytes_mut(g.buf, g.cap, |buf| {
        if let Some(gap) = buf.get_mut(g.filled..at + unit) {
            niji::mem::fill(gap, 0);
        }
    });
    g.filled = at;
    Ok(())
}

/// A write to a growing buffer: grows it and keeps a terminator after the data.
#[inline(never)]
pub(super) fn grow_write<E: Env>(env: &E, g: &mut GrowStream, data: &[u8]) -> KResult<usize> {
    let unit = if g.wide { 4 } else { 1 };
    let end = g.pos.checked_add(data.len()).ok_or(Errno::ENOMEM)?;
    grow_fill(env, g, g.pos)?;
    grow_reserve(env, g, end)?;
    env.with_bytes_mut(g.buf, g.cap, |buf| {
        if let Some(d) = buf.get_mut(g.pos..end) {
            niji::mem::copy(d, data);
        }
        g.pos = end;
        g.len = g.len.max(end);
        if end > g.filled {
            g.filled = end;
            if let Some(t) = buf.get_mut(end..end + unit) {
                niji::mem::fill(t, 0);
            }
        }
    });
    Ok(data.len())
}

/// Publish a growing buffer through the caller's variables: the buffer, and the size (the
/// position, in units, if it lies before the end of the data, else the data's length).
fn grow_publish<E: Env>(env: &E, g: &GrowStream) {
    let unit = if g.wide { 4 } else { 1 };
    env.store_word(g.ptr_var, g.buf);
    env.store_word(g.size_var, g.pos.min(g.len) / unit);
}

/// Flush tail for a growing memory stream: zero-extend past a forward seek and publish pointer/size.
#[cold]
#[inline(never)]
pub(super) fn grow_flush<E: Env>(env: &E, g: &mut GrowStream) -> KResult<()> {
    if g.pos > g.len {
        grow_write(env, g, &[])?;
    }
    grow_publish(env, g);
    Ok(())
}

/// [`super::tell`] of a growing buffer (D-12.14): the write position; while that is 0, a byte
/// stream answers its read cursor instead. A nonzero answer also ends the data there and
/// restarts reading there, as a seek to it does.
pub(super) fn grow_tell<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<u64> {
    let (pending, unread) = run(env, file, ext, |s, _, _| (s.pending(), s.unread()))?;
    let back = ext.wide.back_bytes();
    let Kind::Grow(g) = &mut ext.kind else { return Err(Errno::EBADF) };
    let unit = if g.wide { 4 } else { 1 };
    let at = g.pos + pending;
    if at == 0 && !g.wide {
        return u64::try_from(g.rd.saturating_sub(unread)).map_err(|_| Errno::EOVERFLOW);
    }
    if at > 0 {
        run(env, file, ext, |s, b, back| s.flush(b, back))??;
        if let Kind::Grow(g) = &mut ext.kind {
            g.rd = g.pos;
            g.len = g.pos;
        }
    }
    u64::try_from(at.checked_sub(back).ok_or(Errno::EIO)? / unit).map_err(|_| Errno::EOVERFLOW)
}

