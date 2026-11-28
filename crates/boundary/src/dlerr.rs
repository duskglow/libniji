//! The calling thread's dlerror record (phase 14 DL-16a, plan/ph14/dl-16-dlopen.md §4, D-27.2),
//! shared by `ld.so` (which sets and clears it) and the C library (`dlerror` takes it).
//!
//! The record is a private anonymous mapping made at the thread's first `dl*` failure, never the
//! interposable `malloc` (R14-5); its address is the thread block's `dlerror` word (0x280). Word 0
//! says whether a text is pending, word 1 is the record's size, word 2 an earlier record still
//! mapped (below), and the NUL-terminated text follows. A failure sets the text, every successful
//! `dl*` call clears it (#5127, probe P-6; an `RTLD_NOLOAD` miss clears it too,
//! tools/probe/dl/gaps), and `dlerror` returns it once. The first record has [`RECORD`] bytes; a
//! longer text (a `dlsym` name of any length, issue #29) gets a record of its size, never a cut
//! text. The record it replaces may hold a text `dlerror` already returned, so it stays mapped
//! until the thread's next `dlerror` call (which POSIX lets overwrite it) or its exit. A returned
//! string therefore stays valid until the next `dlerror` call, or the next failure when no larger
//! record was needed (longer than dlopen(3) promises). The thread's exit unmaps the records
//! ([`thread_ending`], after every destructor). When the first mapping cannot be made the failure
//! has no text (`dlerror` returns NULL), the only way the record can be missing; when a larger one
//! cannot be made the text is cut to the record it has. This module names no niji-ld item (see
//! `compose`).

use crate::{conv, raw, tb};
use core::sync::atomic::Ordering::Relaxed;

/// Bytes of the first record: the header and a text of up to `RECORD - HEADER - 1` bytes (a path
/// of `PATH_MAX` and a reason fit). A longer text gets a larger record ([`set`]).
pub const RECORD: usize = 8192;
/// Offset of word 0, the pending word.
const PENDING: usize = 0;
/// Offset of word 1, the record's size in bytes.
const SIZE: usize = 8;
/// Offset of word 2, the replaced record still mapped (0: none).
const OLD: usize = 16;
/// Offset of the text in the record.
const TEXT: usize = 24;
/// Bytes a larger record is rounded up to.
const PAGE: usize = 4096;

const PROT_RW: i32 = 0x3;
const MAP_PRIVATE_ANON: i32 = 0x22;

/// The calling thread's record (0: none yet), made now when `make` and missing.
fn record(make: bool) -> usize {
    let slot = &tb::current().dlerror;
    let r = slot.load(Relaxed);
    if r != 0 || !make {
        return r;
    }
    let Some(at) = map(RECORD) else { return 0 };
    slot.store(at, Relaxed);
    at
}

/// A new record of `size` bytes (a multiple of the page), its size word set, or `None`.
fn map(size: usize) -> Option<usize> {
    let at = raw::mmap(0, size, PROT_RW, MAP_PRIVATE_ANON, -1, 0).ok()?;
    put(header(at), SIZE, u64::try_from(size).unwrap_or(0));
    Some(at)
}

/// The header words of the record at `r` (non-zero).
fn header(r: usize) -> &'static mut [u8] {
    // UNSAFE(slice): the header of one of the calling thread's dlerror records.
    #[allow(unsafe_code)]
    // SAFETY: `r` is the address of a live private mapping of at least RECORD (> TEXT) bytes made
    // by `map` for the calling thread and reachable only from its own block; only this thread
    // touches it (each `dl*` call and `dlerror` run on the thread whose record it is), and no other
    // reference to it is live.
    unsafe {
        conv::bytes_at_mut(r, TEXT)
    }
}

/// The word at `off` of a header.
fn get(h: &[u8], off: usize) -> u64 {
    h.get(off..off.wrapping_add(8)).and_then(|w| <[u8; 8]>::try_from(w).ok()).map_or(0, u64::from_ne_bytes)
}

/// Set the word at `off` of a header.
fn put(h: &mut [u8], off: usize, v: u64) {
    if let Some(w) = h.get_mut(off..off.wrapping_add(8)) {
        w.copy_from_slice(&v.to_ne_bytes());
    }
}

/// The size of the record at `r` (non-zero), as `map` recorded it.
fn size_of(r: usize) -> usize {
    usize::try_from(get(header(r), SIZE)).unwrap_or(RECORD).max(RECORD)
}

/// The whole record at `r` (non-zero).
fn bytes(r: usize) -> &'static mut [u8] {
    first(r, size_of(r))
}

/// The first `n` bytes of the record at `r` (non-zero); `n` is at most its size: [`RECORD`] (the
/// least any record has) or the record's size word.
fn first(r: usize, n: usize) -> &'static mut [u8] {
    // UNSAFE(slice): the calling thread's dlerror record.
    #[allow(unsafe_code)]
    // SAFETY: as for `header`; `n` is at most the size `map` gave the mapping (every record has at
    // least RECORD bytes, and its size word keeps its size).
    unsafe {
        conv::bytes_at_mut(r, n)
    }
}

/// Unmap the record at `r` (non-zero) if it is mapped.
fn unmap(r: usize) {
    let _ = raw::munmap(r, size_of(r));
}

/// An address word as an address (0: none).
fn addr(w: u64) -> usize {
    usize::try_from(w).unwrap_or(0)
}

/// Set the calling thread's pending text to the concatenation of `parts`.
/// The common path is the one a text that fits [`RECORD`] takes: compose into the first `RECORD`
/// bytes of the record the thread has (every record has them). A longer text takes [`set_long`]
/// before anything is written (a text `dlerror` returned may still be in the record), so `set`
/// stays small enough to inline where the library calls it on a start-up path
/// (`locale::compat_ctype_objects`, in the layout gate's hot group; with constant parts the
/// length folds away).
pub fn set(parts: &[&[u8]]) {
    let r = record(true);
    if r == 0 {
        return;
    }
    let need = parts.iter().fold(TEXT.wrapping_add(1), |n, p| n.saturating_add(p.len()));
    if need > RECORD {
        set_long(r, parts, need);
        return;
    }
    let (head, text) = first(r, RECORD).split_at_mut(TEXT);
    compose(text, parts);
    put(head, PENDING, 1);
}

/// [`set`]'s rare half, for a text of `need` bytes with its header and NUL, more than [`RECORD`]:
/// when record `r` is smaller, a record of that size replaces it ([`grow`]); the text is composed
/// there and is pending.
#[cold]
#[inline(never)]
fn set_long(r: usize, parts: &[&[u8]], need: usize) {
    let r = if need > size_of(r) { grow(r, need) } else { r };
    let (head, text) = bytes(r).split_at_mut(TEXT);
    compose(text, parts);
    put(head, PENDING, 1);
}

/// [`set_long`]'s mapping step: a record of `need` bytes replaces `r`, the calling thread's, and is
/// returned (`r` itself, keeping the cut text, when the mapping cannot be made). A record whose text
/// `dlerror` may have returned (one made before the last `dlerror` call) stays mapped as the new
/// record's old one; one made since (its text never returned) is unmapped now.
fn grow(r: usize, need: usize) -> usize {
    let Some(at) = need.checked_next_multiple_of(PAGE).and_then(map) else { return r };
    let old = addr(get(header(r), OLD));
    let keep = if old != 0 {
        unmap(r);
        old
    } else {
        r
    };
    put(header(at), OLD, u64::try_from(keep).unwrap_or(0));
    tb::current().dlerror.store(at, Relaxed);
    at
}

/// Write `parts` one after another into `buf`, cut to leave room for the NUL written after them:
/// the length written (without the NUL). An empty `buf` gets nothing. Kept here, not in niji-ld:
/// this module is built in every boundary build, and a niji-ld edge from it would tie
/// niji-math's tests (boundary with `selftest`) to every loader change (xtask affected).
fn compose(buf: &mut [u8], parts: &[&[u8]]) -> usize {
    let room = buf.len().saturating_sub(1);
    let mut n = 0usize;
    for part in parts {
        for &b in *part {
            if n >= room {
                break;
            }
            if let Some(slot) = buf.get_mut(n) {
                *slot = b;
            }
            n = n.saturating_add(1);
        }
    }
    if let Some(slot) = buf.get_mut(n) {
        *slot = 0;
    }
    n
}

/// Run `f`, a lookup the library makes for itself (not a caller's `dl*` call), and leave the
/// calling thread's pending/not-pending state as it was: a success clears only the pending word
/// ([`clear`]), which is put back, so a text pending before `f` is still the one `dlerror` returns.
/// A failure inside `f` replaces the text; callers use this only for lookups that cannot fail.
pub fn keeping<T>(f: impl FnOnce() -> T) -> T {
    let r = record(false);
    let before = if r == 0 { 0 } else { get(header(r), PENDING) };
    let out = f();
    let r = record(false);
    if r != 0 && get(header(r), PENDING) != before {
        put(header(r), PENDING, before);
    }
    out
}

/// Clear the calling thread's pending text (a successful `dl*` call).
pub fn clear() {
    let r = record(false);
    if r != 0 {
        put(header(r), PENDING, 0);
    }
}

/// Unmap the calling thread's records (at its exit, after every destructor, which may still fail a
/// `dl*` call): a thread's text goes with it, so threads that fail and exit leave nothing behind.
/// The word is cleared first, so nothing on this thread can reach the records afterwards. A thread
/// that never failed pays one load.
#[inline]
pub(crate) fn thread_ending() {
    if tb::current().dlerror.load(Relaxed) != 0 {
        release();
    }
}

/// [`thread_ending`]'s rare half: clear the word, unmap the record and the one it replaced.
#[cold]
#[inline(never)]
fn release() {
    let r = tb::current().dlerror.swap(0, Relaxed);
    if r != 0 {
        let old = addr(get(header(r), OLD));
        if old != 0 {
            unmap(old);
        }
        unmap(r);
    }
}

/// The address of the calling thread's pending text, now no longer pending; 0 when none is. A
/// replaced record kept for a text returned earlier is unmapped first: this call may overwrite
/// that text (POSIX dlerror).
pub fn take() -> usize {
    let r = record(false);
    if r == 0 {
        return 0;
    }
    let old = addr(get(header(r), OLD));
    if old != 0 {
        drop_old(r, old);
    }
    if get(header(r), PENDING) == 0 {
        return 0;
    }
    put(header(r), PENDING, 0);
    r.wrapping_add(TEXT)
}

/// [`take`]'s rare half: unmap `old`, the record `r` replaced, and forget it.
#[cold]
#[inline(never)]
fn drop_old(r: usize, old: usize) {
    put(header(r), OLD, 0);
    unmap(old);
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use super::compose;

    // s27_1_c_5 (dlerror returns the text of the last failure): the text is the parts in order,
    // NUL-terminated, cut to the buffer so the NUL always fits; an empty buffer is left alone.
    #[test]
    fn s27_1_c_5_compose_concatenates_and_cuts_before_the_nul() {
        let mut b = [0xffu8; 8];
        assert_eq!(compose(&mut b, &[b"ab", b": ", b"c"]), 5);
        assert_eq!(&b[..6], b"ab: c\0");
        let mut b = [0xffu8; 4];
        assert_eq!(compose(&mut b, &[b"ab", b"cd"]), 3);
        assert_eq!(&b, b"abc\0");
        let mut b = [0xffu8; 1];
        assert_eq!(compose(&mut b, &[b"x"]), 0);
        assert_eq!(b, [0]);
        assert_eq!(compose(&mut [], &[b"x"]), 0);
    }
}
