//! The C `FILE` (spec §12; D-12.2, D-12.11): the object C programs hold, its buffer window, the
//! state behind it, the open-streams list, and the stdio operations over them.
//!
//! **The object.** A `FILE *` addresses [`FILE_WORDS`] words: `struct _IO_FILE` (Appendix C.7)
//! and the vtable word that follows it in the exported `_IO_2_1_*_` objects. Header-inline
//! `getc`/`putc` and `feof`/`ferror` read the buffer window and `_flags` directly (Appendix
//! C.9), so those words always describe the stream: before an operation the engine's window is
//! read back from them (C code may have advanced it), and after the operation written to them.
//! libniji's own state is an [`Ext`] record that `_codecvt` points to, and the stream's recursive
//! lock a [`StreamLock`] that `_lock` points to; both are private to the library.
//!
//! **Locking order.** The open-streams list lock is taken before a stream's lock, never while
//! holding one (except by try-lock, in the line-buffered flush that input triggers).

#![allow(clippy::arithmetic_side_effects)] // offsets within buffers the stream allocated, checked against their lengths

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};

use niji::error::{Errno, KResult};
use niji::iconv;
use niji::locale::Locale;
use niji::stream::{Backing, Policy, Role, State, Transfer, Whence, RESERVE};
use niji::text::{Encoding, MbState};
use niji_kernel::fd::Fd;
use niji_kernel::sys::Sys;
use niji_rt::futex::Scope;
use niji_rt::sync::RawMutex;
use niji_rt::thread::mode::Mode as ThreadMode;

mod cookie;
mod mem;
mod read;
mod wide;

use cookie::{cookie_close, cookie_flush, cookie_write, with_cookie_locked};
use mem::{grow_fill, grow_flush, grow_write, mem_write};

pub use mem::mem_backing;
pub use read::{
    FRONT_INLINE, Info, Partial, buf_hint, by_caller, clear_indicators, consume_window, find_copy, front_copy, fwide,
    get_front, getc, getdelim, getdelim_front, getpos_front, gets_front, gets_into, info, lend_window, purge,
    put_front, put_front_short, read, read_front, read_record, read_room, refill, rewind, seek, set_locking,
    set_read_ptr, set_write_ptr, setvbuf, short_copy, tell, tell_front, unget_last, ungetc, window_room,
};
pub use wide::{
    getwc, getwc_front, getwc_slow, getws_into, mode_charset, putwc, set_wide, unget_last_wide, ungetwc,
    wide_oriented, write_text,
};

/// The words of a `FILE` object: `struct _IO_FILE` (216 bytes) and the vtable word (224 bytes,
/// the size of the exported `_IO_2_1_*_` objects).
pub const FILE_WORDS: usize = 28;

/// Word indices in a `FILE` (Appendix C.7 offsets / 8).
pub mod word {
    /// `_flags` (low 32 bits).
    pub const FLAGS: usize = 0;
    /// Word offset of the current input cursor in `FILE`.
    pub const READ_PTR: usize = 1;
    /// Word offset of the valid input limit in `FILE`.
    pub const READ_END: usize = 2;
    /// Word offset of the input region origin in `FILE`.
    pub const READ_BASE: usize = 3;
    /// Word offset of the output region origin in `FILE`.
    pub const WRITE_BASE: usize = 4;
    /// Word offset of the current output cursor in `FILE`.
    pub const WRITE_PTR: usize = 5;
    /// Word offset of the writable buffer limit in `FILE`.
    pub const WRITE_END: usize = 6;
    /// Word offset of the backing storage start in `FILE`.
    pub const BUF_BASE: usize = 7;
    /// Word offset of the backing storage end in `FILE`.
    pub const BUF_END: usize = 8;
    /// `_chain`: the next stream in the open-streams list.
    pub const CHAIN: usize = 13;
    /// `_fileno` (low 32 bits) and `_flags2` (high 32 bits).
    pub const FILENO: usize = 14;
    /// `_lock`: the address of the stream's [`super::StreamLock`].
    pub const LOCK: usize = 17;
    /// `_codecvt`: the address of the stream's [`super::Ext`] (0 before first use).
    pub const EXT: usize = 19;
    /// `_mode` (low 32 bits): the orientation, negative byte, positive wide, 0 undecided.
    pub const MODE: usize = 24;
}

/// Stream flag recording end-of-file status (Appendix C.9).
pub const EOF_SEEN: usize = 0x10;
/// Stream flag recording a latched I/O error (Appendix C.9).
pub const ERR_SEEN: usize = 0x20;
/// `_IO_USER_LOCK` (public, Appendix C.9): the caller locks (`__fsetlocking`).
pub const USER_LOCK: usize = 0x8000;

/// `BUFSIZ`: the buffer of a stream whose backing gives no block size.
pub const BUFSIZ: usize = 8192;

fn get(file: &[AtomicUsize], i: usize) -> usize {
    file.get(i).map_or(0, |w| w.load(Relaxed))
}

fn set(file: &[AtomicUsize], i: usize, v: usize) {
    if let Some(w) = file.get(i) {
        w.store(v, Relaxed);
    }
}

/// The low 32 bits of a word as a C `int`.
fn low_int(v: usize) -> i32 {
    i32::from_ne_bytes(u32::try_from(v & 0xFFFF_FFFF).unwrap_or(0).to_ne_bytes())
}

fn with_low_int(v: usize, x: i32) -> usize {
    (v & !0xFFFF_FFFF) | usize::try_from(u32::from_ne_bytes(x.to_ne_bytes())).unwrap_or(0)
}

/// `_fileno`.
pub fn fileno(file: &[AtomicUsize]) -> i32 {
    low_int(get(file, word::FILENO))
}

// ------------------------------------------------------------------------------ the lock

/// A stream's recursive lock (`flockfile`): a futex-based mutex, its owner's TID and depth.
#[derive(Debug, Default)]
pub struct StreamLock {
    raw: RawMutex,
    owner: AtomicU32,
    depth: AtomicU32,
}

impl StreamLock {
    /// Unlocked.
    pub const fn new() -> StreamLock {
        StreamLock { raw: RawMutex::new(), owner: AtomicU32::new(0), depth: AtomicU32::new(0) }
    }

    /// Take the lock for thread `me` (recursively).
    ///
    /// `depth` is only ever written by the thread holding `raw` (the owner), so it is updated with
    /// a plain load and store, never a read-modify-write: on x86 a `fetch_add` is a LOCK-prefixed
    /// instruction, a full barrier costing tens of cycles per stdio call. Another
    /// thread reads `owner` only to compare it with its own TID, which a stale value never equals.
    pub fn lock<S: Sys>(&self, sys: &S, me: u32) {
        if !self.lock_fast(me) {
            self.lock_slow(sys, me);
        }
    }

    /// [`StreamLock::lock`] without waiting: taken (again) by `me`, or false when
    /// another thread holds it and nothing was taken. No call, so a caller's fast path needs no
    /// stack frame; on false it goes the full way ([`StreamLock::lock`]).
    #[inline(always)]
    // TIER(StreamLock::lock): inline non-blocking lock/re-enter keeping caller fast paths frameless.
    pub fn lock_fast(&self, me: u32) -> bool {
        if self.owner.load(Relaxed) == me {
            self.depth.store(self.depth.load(Relaxed).wrapping_add(1), Relaxed);
            return true;
        }
        if !self.raw.try_lock() {
            return false;
        }
        self.owner.store(me, Relaxed);
        self.depth.store(1, Relaxed);
        true
    }

    /// [`StreamLock::lock`] in thread mode `M`: alone, a free lock is taken without an atomic
    /// ([`RawMutex::try_lock_mode`]). Held already (by this thread, again), or shared:
    /// [`StreamLock::lock`].
    #[inline]
    pub fn lock_in<M: ThreadMode, S: Sys>(&self, m: M, sys: &S, me: u32) {
        if M::ALONE && self.raw.try_lock_mode(m) {
            self.owner.store(me, Relaxed);
            self.depth.store(1, Relaxed);
            return;
        }
        self.lock(sys, me);
    }

    /// [`StreamLock::unlock`] in thread mode `M` ([`RawMutex::release_mode`]). The caller reads
    /// the mode anew for the release: the holder may have created a thread since it took the lock.
    pub fn unlock_in<M: ThreadMode, S: Sys>(&self, m: M, sys: &S, me: u32) {
        if self.owner.load(Relaxed) != me {
            return;
        }
        let d = self.depth.load(Relaxed);
        if d > 1 {
            self.depth.store(d - 1, Relaxed);
            return;
        }
        self.depth.store(0, Relaxed);
        self.owner.store(0, Relaxed);
        if self.raw.release_mode(m) {
            self.wake(sys);
        }
    }

    /// [`StreamLock::lock`] when the lock is held by another thread: wait for it.
    #[cold]
    #[inline(never)]
    // TIER(StreamLock::lock): cold futex-wait path when another thread holds the stream lock.
    fn lock_slow<S: Sys>(&self, sys: &S, me: u32) {
        self.raw.lock_raw(sys, Scope::Private);
        self.owner.store(me, Relaxed);
        self.depth.store(1, Relaxed);
    }

    /// Take the lock if free or already held by `me`.
    #[inline]
    pub fn try_lock(&self, me: u32) -> bool {
        if self.owner.load(Relaxed) == me {
            self.depth.store(self.depth.load(Relaxed).wrapping_add(1), Relaxed);
            return true;
        }
        if !self.raw.try_lock() {
            return false;
        }
        self.owner.store(me, Relaxed);
        self.depth.store(1, Relaxed);
        true
    }

    /// Release one level held by `me`.
    pub fn unlock<S: Sys>(&self, sys: &S, me: u32) {
        if self.owner.load(Relaxed) != me {
            return;
        }
        if self.unlock_held() {
            self.wake(sys);
        }
    }

    /// Release one level of a lock the calling thread holds (it took it with
    /// [`StreamLock::lock_fast`] or [`StreamLock::lock`] and has not released it since, so the owner
    /// check of [`StreamLock::unlock`] is known to pass). True when the lock became free with a
    /// waiter to wake: the caller then calls [`StreamLock::wake`] (out of its fast path).
    #[inline(always)]
    pub fn unlock_held(&self) -> bool {
        // Owner-only (see `lock`): a plain load and store.
        let d = self.depth.load(Relaxed);
        if d <= 1 {
            self.depth.store(0, Relaxed);
            self.owner.store(0, Relaxed);
            self.raw.release()
        } else {
            self.depth.store(d - 1, Relaxed);
            false
        }
    }

    /// Wake one waiter after [`StreamLock::unlock_held`] returned true.
    #[cold]
    #[inline(never)]
    pub fn wake<S: Sys>(&self, sys: &S) {
        self.raw.wake_one(sys, Scope::Private);
    }

    /// In a `fork` child (only the forking thread survives, now with TID `child` where it had
    /// `parent`): keep a lock the forking thread held (remapped to `child`, vanished sleepers
    /// cleared) and free any lock another thread held.
    pub fn reset_in_child(&self, parent: u32, child: u32) {
        // Only write words that differ so unused stream pages stay copy-on-write (D-18.8).
        let owner = self.owner.load(Relaxed);
        if owner != 0 && owner == parent {
            if owner != child {
                self.owner.store(child, Relaxed);
            }
            if self.raw.is_contended() {
                self.raw.reset();
                let _ = self.raw.try_lock();
            }
        } else {
            if owner != 0 {
                self.owner.store(0, Relaxed);
            }
            if self.depth.load(Relaxed) != 0 {
                self.depth.store(0, Relaxed);
            }
            self.raw.reset();
        }
    }
}

// ------------------------------------------------------------------------------ the state

/// A fixed memory buffer (`fmemopen`, §12.3).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct MemStream {
    /// The buffer.
    pub addr: usize,
    /// Its size.
    pub size: usize,
    /// The end of the data.
    pub len: usize,
    /// The position.
    pub pos: usize,
    /// The library allocated the buffer (freed at close).
    pub owned: bool,
    /// The `GLIBC_2.2.5` contract (`fmemopen@GLIBC_2.2.5`): reads run to `size`, not to
    /// `len`, and `append` only places the first position.
    pub old: bool,
    /// Writes append.
    pub append: bool,
    /// Writes keep a NUL after the data (`w` and `a` modes, not `r+`): a write that would run
    /// to the end leaves room for it, unless the data itself ends with a NUL.
    pub nul: bool,
}

/// A growing buffer (`open_memstream`, `open_wmemstream`, §12.3).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct GrowStream {
    /// The caller's `char **` (or `wchar_t **`).
    pub ptr_var: usize,
    /// The caller's `size_t *`.
    pub size_var: usize,
    /// The buffer (`malloc`ed; the caller frees it).
    pub buf: usize,
    /// Its capacity in bytes, room for the terminator included.
    pub cap: usize,
    /// The end of the data, in bytes: where reads stop and what `SEEK_END` counts from. Writes
    /// extend it; a seek or a nonzero `ftell` from a nonzero position moves it to that position,
    /// one from position 0 keeps it (D-12.14). Never past `filled`.
    pub len: usize,
    /// The bytes ever written or reached by a seek (zeros fill a gap; the terminator follows
    /// them); what lies between `len` and this stays in the buffer, as in the reference library.
    pub filled: usize,
    /// The position, in bytes: where writes go (reads do not move it). Never past `filled`.
    pub pos: usize,
    /// The read cursor, in bytes: set by a seek, moved by reads.
    pub rd: usize,
    /// Units of 4 bytes (`open_wmemstream`).
    pub wide: bool,
}

/// Caller callbacks (`fopencookie`, §12.3): function addresses, 0 where absent.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct CookieStream {
    /// The cookie.
    pub cookie: usize,
    /// `ssize_t read(void *, char *, size_t)`.
    pub read: usize,
    /// `ssize_t write(void *, const char *, size_t)`.
    pub write: usize,
    /// `int seek(void *, off64_t *, int)`.
    pub seek: usize,
    /// `int close(void *)`.
    pub close: usize,
}

/// What a stream reads and writes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    /// Closed, or not yet set up.
    #[default]
    Closed,
    /// A file descriptor.
    Fd(i32),
    /// A fixed memory buffer.
    Mem(MemStream),
    /// A growing buffer.
    Grow(GrowStream),
    /// Caller callbacks.
    Cookie(CookieStream),
}

/// How a wide-oriented stream's characters become bytes (D-12.7, D-12.14).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Codec {
    /// Not wide-oriented.
    #[default]
    Unset,
    /// A multibyte encoding: the locale's when the stream became wide-oriented.
    Text(Encoding),
    /// `wchar_t` units as they are (`open_wmemstream`).
    Units,
    /// A charset named by `fopen`'s `,ccs=`: conversions to and from UCS-4; output
    /// transliterates what the charset lacks (as the reference library does).
    Charset {
        /// Charset to UCS-4 (little-endian).
        dec: iconv::Conv,
        /// UCS-4 (little-endian) to the charset.
        enc: iconv::Conv,
        /// How `dec` and `enc` run (`Codec::charset` sets it).
        convert: ConvertFn,
    },
}

/// [`iconv::Conv::convert`], which a `,ccs=` stream holds rather than the wide stream functions
/// calling it by name: only a program that opens such a stream (`Codec::charset`) links the
/// charset codecs (the built-in CJK tables among them), not every program that writes a wide
/// character to a stream (`perror` on a wide `stderr`, D-6.21). Every value is that one function,
/// so it takes no part in comparing codecs (a `,ccs=` codec is its two descriptors).
#[derive(Clone, Copy, Debug)]
pub struct ConvertFn(pub fn(&mut iconv::Conv, &[u8], &mut [u8], &Locale) -> iconv::Outcome);

impl PartialEq for ConvertFn {
    fn eq(&self, _: &ConvertFn) -> bool {
        true
    }
}

impl Eq for ConvertFn {}

impl Codec {
    /// The codec of a charset (`,ccs=`).
    pub fn charset(c: iconv::Codec) -> Codec {
        let ucs4 = iconv::Codec::Ucs4(iconv::Order::Le);
        let conv = |from, to, translit| iconv::Conv { from, to, translit, ignore: false, state: iconv::State::default() };
        // Output in UTF-16 or UTF-32 without a byte order is little-endian, without a BOM.
        let out = match c {
            iconv::Codec::Utf16(None) => iconv::Codec::Utf16(Some(iconv::Order::Le)),
            iconv::Codec::Utf32(None) => iconv::Codec::Utf32(Some(iconv::Order::Le)),
            other => other,
        };
        Codec::Charset { dec: conv(c, ucs4, false), enc: conv(ucs4, out, true), convert: ConvertFn(iconv::Conv::convert) }
    }
}

/// Wide characters a stream can give back (`ungetwc`); the reference library takes three.
pub const WIDE_BACK: usize = 4;

/// The wide layer of a stream (§12.10; D-12.14): the codec, the input conversion state, and the
/// wide characters given back, which are read before any byte.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Wide {
    /// The codec (fixed when the stream becomes wide-oriented).
    pub codec: Codec,
    /// The input conversion state: a character's leading bytes read so far.
    pub decode: MbState,
    /// Characters given back, the last one first out.
    back: [u32; WIDE_BACK],
    /// How many.
    back_len: usize,
    /// The last character read (`_IO_sungetwc`).
    last: Option<u32>,
    /// A charset character's leading bytes read so far (`Codec::Charset`); with `Codec::Text`,
    /// the partial character's bytes (`partial` of them; `pending_len` stays 0).
    pending: [u8; 8],
    /// How many.
    pending_len: usize,
    /// The bytes of a partial character (`Codec::Text`) read so far.
    partial: usize,
    /// The partial character's first byte was the first byte of the buffer's latest fill: the
    /// wide read had no buffered input left when it reached that character (D-12.29).
    fresh: bool,
}

/// libniji's state of one stream (D-12.11).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Ext {
    /// The engine's state.
    pub state: State,
    /// The backing.
    pub kind: Kind,
    /// The buffer (`RESERVE` bytes of pushback room, then the data), 0 until first use.
    pub buf: usize,
    /// Its length, the reserve included.
    pub buf_len: usize,
    /// The library allocated it (freed at close).
    pub buf_owned: bool,
    /// The data size `setvbuf` asked for (0: the default).
    pub want: usize,
    /// The caller's buffer from `setvbuf` (0: none).
    pub user_buf: usize,
    /// The wide layer (§12.10).
    pub wide: Wide,
    /// The stream was set up (as opposed to a standard stream not used yet).
    pub open: bool,
    /// Its `fprintf` plan cache (D-12.21; used under the lock), made once the stream is busy.
    pub printf_plans: PlanSlot,
    /// A descriptor backing's offset, learnt from its last successful seek and advanced by the
    /// reads since (D-12.22); meaningful only with [`Ext::pos_known`].
    pub pos: u64,
    /// [`Ext::pos`] is known: cleared by a write or a failed transfer, and at setup.
    pub pos_known: bool,
}

/// Where a stream's `fprintf` plan cache lives (D-12.21): a [`niji::printf::PlanCache`] made
/// on the [`PlanSlot::AFTER`]th formatted call and kept across `freopen`; at `fclose` it goes
/// to a pool for the next stream that makes one (D-12.31; a cache keyed on the format's bytes is
/// not state). Outside the record so a
/// one-shot printer pays neither its ~220 bytes in every stream's slot nor its fill: inline,
/// the slot crosses a heap size class and adds ~2.7k instructions and two page faults per
/// process.
#[derive(Clone, Copy, Debug, Default)]
pub struct PlanSlot {
    /// The cache's address; 0 until it is made.
    pub addr: usize,
    /// Formatted calls counted before it is made (at most [`PlanSlot::AFTER`]).
    pub calls: u8,
}

impl PlanSlot {
    /// The formatted call that makes the cache: earlier ones parse as before.
    pub const AFTER: u8 = 8;
}

impl PartialEq for PlanSlot {
    /// A cache is not state: it never makes two streams' records differ.
    fn eq(&self, _: &PlanSlot) -> bool {
        true
    }
}

impl Eq for PlanSlot {}

/// The size of a stream's spare buffer ([`Env::spare`]), the pushback reserve included.
pub const SPARE: usize = RESERVE + 120;

/// What the library provides to the stream operations (the POSIX layer).
pub trait Env {
    /// The kernel.
    type S: Sys;
    /// The kernel.
    fn sys(&self) -> &Self::S;
    /// The calling thread's TID.
    fn tid(&self) -> u32;
    /// Read-only view of the `len` bytes at `addr`: a buffer this module allocated, or memory
    /// a caller gave a stream. Used only while the stream's lock is held and never across a
    /// cookie callback.
    fn bytes(&self, addr: usize, len: usize) -> &[u8];
    /// Run `f` with exclusive writable access to the `len` bytes at `addr`: a buffer this
    /// module allocated, or memory a caller gave a stream, scoped strictly to `f`.
    fn with_bytes_mut<R>(&self, addr: usize, len: usize, f: impl FnOnce(&mut [u8]) -> R) -> R;
    /// Copy `data` into `[addr + at .. addr + at + data.len())` within the `len`-byte buffer at
    /// `addr` for the closure-free `put_front` / `put_front_short` leaves.
    #[inline(always)]
    fn write_front_bytes(&self, addr: usize, len: usize, at: usize, data: &[u8], short: bool) -> bool {
        self.with_bytes_mut(addr, len, |buf| match buf.get_mut(at..).and_then(|s| s.get_mut(..data.len())) {
            Some(dst) => {
                if short {
                    short_copy(dst, data);
                } else {
                    front_copy(dst, data);
                }
                true
            }
            None => false,
        })
    }
    /// The word at `addr` (a caller's variable).
    fn load_word(&self, addr: usize) -> usize;
    /// Store the word at `addr` (a caller's variable).
    fn store_word(&self, addr: usize, v: usize);
    /// `malloc` (0 when out of memory).
    fn malloc(&self, n: usize) -> usize;
    /// The spare buffer of the stream whose record is at `ext` (its address and size, at least
    /// [`SPARE`] bytes; `(0, 0)` for none): used under the stream's lock when a buffer cannot be
    /// allocated (T22).
    fn spare(&self, ext: usize) -> (usize, usize) {
        let _ = ext;
        (0, 0)
    }
    /// The index of the first `c` in `s` (`memchr`).
    fn find(&self, s: &[u8], c: u8) -> Option<usize>;
    /// The `getdelim` front path's scan and copy (D-12.19): for the first `c` in
    /// `s` at an index `i < d.len() - 1`, `s[..=i]` and a NUL go to `d[..=i + 1]` and the result
    /// is `i + 1`; nothing past that NUL is written. `None` when there is no such `c`; a prefix
    /// of the record may then be in `d` (the general path writes the same bytes there again).
    /// A library may fuse the two passes ([`find_copy`] is the two-pass form).
    #[inline(always)]
    fn find_copy(&self, s: &[u8], d: &mut [u8], c: u8) -> Option<usize> {
        find_copy(self, s, d, c)
    }
    /// After [`Env::find_copy`] returned `None` for a source of `n` bytes that fit `d`: how many
    /// leading bytes of `s` it has already stored in `d` (0 when it keeps no such promise).
    #[inline(always)]
    fn find_copy_done(&self, _n: usize) -> usize {
        0
    }
    /// `realloc` (0 when out of memory; the block is kept).
    fn realloc(&self, addr: usize, n: usize) -> usize;
    /// `free`.
    fn free(&self, addr: usize);
    /// Call the C function at `f` with three arguments.
    fn call3(&self, f: usize, a: usize, b: usize, c: usize) -> isize;
    /// The calling thread's `errno` (what a cookie hook left after returning -1).
    fn errno(&self) -> i32;
    /// Set the calling thread's `errno` (a partial record returned with the read error left in it).
    fn set_errno(&self, e: Errno);
    /// The head of the open-streams list (`_IO_list_all`).
    fn list_head(&self) -> &AtomicUsize;
    /// The words of the stream at `addr` (a `FILE *` from the list).
    fn file_at(&self, addr: usize) -> &[AtomicUsize];
    /// The lock of the stream whose `FILE` is at `fp` and whose `_codecvt` word is `ext`, when
    /// `ext` is the address of a record the library made for that very `FILE` (D-12.19: the
    /// check that keeps a crafted or corrupted `FILE` from steering the library's writes);
    /// `false` for anything else (0: a standard stream not set up yet).
    fn record(&self, fp: usize, ext: usize) -> bool;
    /// The lock of the stream whose record [`Env::record`] accepted at `ext`.
    fn lock_of(&self, ext: usize) -> &StreamLock;
    /// Run `f` with exclusive access to the record at `addr` (an `_codecvt` word), scoped to `f`.
    /// Used only while the stream's lock is held and never held across a cookie callback.
    fn with_ext<R>(&self, addr: usize, f: impl FnOnce(&mut Ext) -> R) -> R;
    /// Pin a slot across an active cookie operation so re-entrant `fclose` defers slot release.
    fn cookie_enter(&self, ext: usize) {
        let _ = ext;
    }
    /// Unpin a slot after a cookie operation, freeing it if `fclose` deferred release.
    fn cookie_leave(&self, fp: usize, ext: usize) {
        let _ = (fp, ext);
    }
}

// ------------------------------------------------------------------------------ backings

/// A stream's backing for one operation.
struct Live<'a, E: Env> {
    env: &'a E,
    kind: &'a mut Kind,
    /// [`Ext::pos`] and [`Ext::pos_known`], kept up to date by every descriptor transfer.
    pos: &'a mut u64,
    pos_known: &'a mut bool,
}

/// Track a descriptor read of `r` in the known offset (D-12.22).
#[inline(always)]
fn pos_after_read(pos: &mut u64, known: &mut bool, r: &KResult<usize>) {
    match r {
        // End of input forgets the offset, so `ftell` there asks the kernel, as the
        // reference library does after `fgetc` reaches the end (probe f21612fa).
        Ok(0) => *known = false,
        Ok(n) if *known => match u64::try_from(*n).ok().and_then(|n| pos.checked_add(n)) {
            Some(p) => *pos = p,
            None => *known = false,
        },
        Ok(_) => {}
        Err(_) => *known = false,
    }
}

fn fd_of(fd: i32) -> Fd {
    Fd::new(fd)
}

fn whence_code(w: Whence) -> u32 {
    match w {
        Whence::Set => niji_kernel::uapi::SEEK_SET,
        Whence::Cur => niji_kernel::uapi::SEEK_CUR,
        Whence::End => niji_kernel::uapi::SEEK_END,
    }
}

impl<E: Env> Backing for Live<'_, E> {
    fn read(&mut self, buf: &mut [u8]) -> KResult<usize> {
        match self.kind {
            Kind::Closed => Err(Errno::EBADF),
            Kind::Fd(fd) => {
                let r = self.env.sys().read(fd_of(*fd), buf);
                pos_after_read(self.pos, self.pos_known, &r);
                r
            }
            Kind::Mem(m) => {
                let end = if m.old { m.size } else { m.len };
                let avail = end.saturating_sub(m.pos);
                let n = avail.min(buf.len());
                let src = self.env.bytes(m.addr, m.size);
                if let (Some(d), Some(s)) = (buf.get_mut(..n), src.get(m.pos..m.pos + n)) {
                    niji::mem::copy(d, s);
                }
                m.pos += n;
                Ok(n)
            }
            Kind::Grow(g) => {
                let n = g.len.min(g.filled).saturating_sub(g.rd).min(buf.len());
                let src = self.env.bytes(g.buf, g.cap);
                if let (Some(d), Some(s)) = (buf.get_mut(..n), src.get(g.rd..g.rd + n)) {
                    niji::mem::copy(d, s);
                }
                g.rd += n;
                Ok(n)
            }
            // Cookie streams use the detached callback path and never enter `Live`.
            Kind::Cookie(_) => Err(Errno::EBADF),
        }
    }

    fn write(&mut self, buf: &[u8]) -> KResult<usize> {
        match self.kind {
            Kind::Closed => Err(Errno::EBADF),
            Kind::Fd(fd) => {
                // Not tracked (an `O_APPEND` descriptor writes at the end): unknown until the
                // next seek.
                *self.pos_known = false;
                self.env.sys().write(fd_of(*fd), buf)
            }
            Kind::Mem(m) => mem_write(self.env, m, buf),
            Kind::Grow(g) => grow_write(self.env, g, buf),
            Kind::Cookie(_) => Err(Errno::EBADF),
        }
    }

    fn seek(&mut self, offset: i64, whence: Whence) -> KResult<u64> {
        match self.kind {
            Kind::Closed => Err(Errno::EBADF),
            Kind::Fd(fd) => {
                let r = self.env.sys().lseek(fd_of(*fd), offset, whence_code(whence));
                *self.pos_known = r.is_ok();
                if let Ok(at) = r {
                    *self.pos = at;
                }
                r
            }
            Kind::Mem(m) => {
                let base = match whence {
                    Whence::Set => 0,
                    Whence::Cur => m.pos,
                    Whence::End => m.len,
                };
                let to = i64::try_from(base).ok().and_then(|b| b.checked_add(offset)).ok_or(Errno::EINVAL)?;
                let to = usize::try_from(to).map_err(|_| Errno::EINVAL)?;
                if to > m.size {
                    return Err(Errno::EINVAL);
                }
                m.pos = to;
                u64::try_from(to).map_err(|_| Errno::EOVERFLOW)
            }
            Kind::Grow(g) => {
                let unit = if g.wide { 4 } else { 1 };
                if whence == Whence::Cur {
                    // Only the engine giving back read-ahead (in bytes) seeks from here: a
                    // caller's relative seek is made absolute first (`seek`).
                    let by = isize::try_from(offset).map_err(|_| Errno::EINVAL)?;
                    g.rd = g.rd.checked_add_signed(by).ok_or(Errno::EINVAL)?;
                    return u64::try_from(g.rd).map_err(|_| Errno::EOVERFLOW);
                }
                // From a nonzero position the data ends there; from position 0 it keeps its end.
                let end = if g.pos > 0 { g.pos } else { g.len };
                let base = if whence == Whence::End { end / unit } else { 0 };
                let to = i64::try_from(base).ok().and_then(|b| b.checked_add(offset)).ok_or(Errno::EINVAL)?;
                let to = usize::try_from(to).map_err(|_| Errno::EINVAL)?;
                let at = to.checked_mul(unit).ok_or(Errno::EINVAL)?;
                // A target past the data is reached now (zeros), or the seek fails, nothing moved.
                grow_fill(self.env, g, at)?;
                g.len = end;
                g.pos = at;
                g.rd = at;
                u64::try_from(to).map_err(|_| Errno::EOVERFLOW)
            }
            Kind::Cookie(_) => Err(Errno::ESPIPE),
        }
    }

    fn ends_input(&self) -> bool {
        !matches!(self.kind, Kind::Grow(_))
    }

    fn position(&self) -> Option<u64> {
        match self.kind {
            Kind::Fd(_) if *self.pos_known => Some(*self.pos),
            _ => None,
        }
    }
}

// ------------------------------------------------------------------------------ the window

/// Read the window and the indicators back from the `FILE` words (C code may have moved them).
fn load(file: &[AtomicUsize], ext: &mut Ext) {
    // Every `FILE` slice holds FILE_WORDS words; with that length known the word
    // accesses below need no bounds checks (a shorter slice, never made, keeps the checked way).
    match file.get(..FILE_WORDS) {
        Some(words) => load_words(words, ext),
        None => load_words(file, ext),
    }
}

#[inline(always)]
fn load_words(file: &[AtomicUsize], ext: &mut Ext) {
    let flags = get(file, word::FLAGS);
    ext.state.eof = flags & EOF_SEEN != 0;
    ext.state.err = flags & ERR_SEEN != 0;
    if ext.buf == 0 {
        return;
    }
    let off = |p: usize| p.wrapping_sub(ext.buf);
    match ext.state.role() {
        Role::Reading => ext.state.rpos = off(get(file, word::READ_PTR)).min(ext.state.rend),
        Role::Writing => ext.state.wpos = off(get(file, word::WRITE_PTR)).clamp(RESERVE, ext.buf_len),
        Role::Idle => {}
    }
}

/// Write the window and the indicators to the `FILE` words. The published write window is
/// open only on a byte-oriented stream that is writing (D-12.19, the window-closed invariant:
/// on any other stream `_IO_write_ptr == _IO_write_end`), so the front path's one test
/// `ptr < end` also says "set up, byte-oriented, writing, fully buffered".
fn store(file: &[AtomicUsize], ext: &Ext) {
    // As in [`load`], the known length removes the per-word bounds checks.
    match file.get(..FILE_WORDS) {
        Some(words) => store_words(words, ext),
        None => store_words(file, ext),
    }
}

#[inline(always)]
fn store_words(file: &[AtomicUsize], ext: &Ext) {
    let s = &ext.state;
    let b = ext.buf;
    // No buffer (before first use, after `setvbuf`, at close): every window word is 0,
    // written without the per-word "is there a buffer" test of the general case below.
    if b == 0 {
        for i in word::READ_PTR..=word::BUF_END {
            set(file, i, 0);
        }
        store_flags(file, s);
        return;
    }
    let at = |o: usize| b + o;
    let (rp, re) = published_read_window(file, ext);
    let (wp, we) = match s.role() {
        Role::Writing if low_int(get(file, word::MODE)) < 0 => (at(s.wpos.min(ext.buf_len)), at(s.wend.min(ext.buf_len))),
        Role::Writing => (at(s.wpos), at(s.wpos)),
        _ => (at(RESERVE), at(RESERVE)),
    };
    set(file, word::READ_PTR, rp);
    set(file, word::READ_END, re);
    set(file, word::READ_BASE, at(RESERVE));
    set(file, word::WRITE_BASE, at(RESERVE));
    set(file, word::WRITE_PTR, wp);
    set(file, word::WRITE_END, we);
    set(file, word::BUF_BASE, at(RESERVE));
    set(file, word::BUF_END, b + ext.buf_len);
    store_flags(file, s);
}

/// The read window to publish (D-12.19): the engine's `rpos..rend`,
/// bounded by the buffer, on a byte-oriented stream that is reading; on any other stream (wide
/// or undecided orientation included) closed at `rpos` (`_IO_read_ptr == _IO_read_end`), so the
/// trusted getc fast path (`ptr < end`, one load) never applies there. [`load`] reads only
/// `_IO_read_ptr` back, so the wide layer's position survives. `ext.buf` is not 0.
#[inline(always)]
fn published_read_window(file: &[AtomicUsize], ext: &Ext) -> (usize, usize) {
    let (s, b) = (&ext.state, ext.buf);
    if s.role() != Role::Reading {
        return (b + RESERVE, b + RESERVE);
    }
    let end = s.rend.min(ext.buf_len);
    let at = s.rpos.min(end);
    if low_int(get(file, word::MODE)) < 0 { (b + at, b + end) } else { (b + at, b + at) }
}

/// The end-of-file and error indicators into `_flags`.
#[inline(always)]
fn store_flags(file: &[AtomicUsize], s: &State) {
    let flags = get(file, word::FLAGS) & !(EOF_SEEN | ERR_SEEN);
    let eof = if s.eof { EOF_SEEN } else { 0 };
    let err = if s.err { ERR_SEEN } else { 0 };
    set(file, word::FLAGS, flags | eof | err);
}

/// [`store`] for an operation that kept the buffer and neither started nor ended in the write
/// role (a seek, a refill, a read): only the read window and the indicators can differ
/// from what the last [`store`] published. The base, write and buffer words then still hold
/// what that store wrote for this buffer and a non-writing role (every `FILE` word in this
/// module is written by [`store`], except `_IO_read_ptr` by the front paths and the write
/// window by the write paths, which run only in the write role), so they are left alone.
fn store_read(file: &[AtomicUsize], ext: &Ext) {
    match file.get(..FILE_WORDS) {
        Some(words) => store_read_words(words, ext),
        None => store_read_words(file, ext),
    }
}

#[inline(always)]
fn store_read_words(file: &[AtomicUsize], ext: &Ext) {
    let s = &ext.state;
    let (rp, re) = published_read_window(file, ext);
    set(file, word::READ_PTR, rp);
    set(file, word::READ_END, re);
    store_flags(file, s);
}

/// The data size of the default buffer: the backing's block size for a descriptor.
fn default_size<E: Env>(env: &E, kind: &Kind) -> usize {
    match kind {
        Kind::Fd(fd) => env.sys().fstat(fd_of(*fd)).ok().and_then(|st| usize::try_from(st.blksize).ok()).filter(|&b| b > 0).unwrap_or(BUFSIZ),
        _ => BUFSIZ,
    }
}

/// Allocate the buffer on first use.
fn ensure_buffer<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<()> {
    if ext.buf != 0 {
        return Ok(());
    }
    if ext.user_buf != 0 && ext.want > RESERVE {
        ext.buf = ext.user_buf;
        ext.buf_len = ext.want;
        ext.buf_owned = false;
        return Ok(());
    }
    let data = if ext.state.policy == Policy::Unbuffered {
        1
    } else if ext.want > 0 {
        ext.want
    } else {
        default_size(env, &ext.kind)
    };
    let len = data + RESERVE;
    let addr = env.malloc(len);
    if addr == 0 {
        return ensure_spare_buffer(env, file, ext, len);
    }
    ext.buf = addr;
    ext.buf_len = len;
    ext.buf_owned = true;
    Ok(())
}

/// Out-of-memory fallback of [`ensure_buffer`]: use the slot's built-in spare buffer (T22).
#[cold]
#[inline(never)]
fn ensure_spare_buffer<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, len: usize) -> KResult<()> {
    let slot_ext = ext_word(file);
    let (spare, room) = env.spare(if slot_ext != 0 { slot_ext } else { core::ptr::from_ref(&*ext).addr() });
    if spare == 0 || room <= RESERVE {
        return Err(Errno::ENOMEM);
    }
    ext.buf = spare;
    ext.buf_len = len.min(room);
    ext.buf_owned = false;
    Ok(())
}

/// Run `f` on the stream's engine state, buffer and backing, with the window synchronised
/// with the `FILE` words on both sides.
fn run<E: Env, T>(env: &E, file: &[AtomicUsize], ext: &mut Ext, f: impl FnOnce(&mut State, &mut [u8], &mut dyn Backing) -> T) -> KResult<T> {
    if ext.kind == Kind::Closed {
        return Err(Errno::EBADF);
    }
    // A buffer already in place and no write role on either side: only the read
    // window and the indicators can have changed ([`store_read`]).
    let kept = ext.buf != 0 && ext.state.role() != Role::Writing;
    ensure_buffer(env, file, ext)?;
    load(file, ext);
    let r = env.with_bytes_mut(ext.buf, ext.buf_len, |buf| {
        let mut live = Live { env, kind: &mut ext.kind, pos: &mut ext.pos, pos_known: &mut ext.pos_known };
        f(&mut ext.state, buf, &mut live)
    });
    if kept && ext.state.role() != Role::Writing {
        store_read(file, ext);
    } else {
        store(file, ext);
    }
    Ok(r)
}

// ------------------------------------------------------------------------------ open streams

niji_kernel::phase! { startup(stdio), zeroed;
    static LIST: RawMutex = RawMutex::new();
}

niji_kernel::phase! { startup(stdio), zeroed;
    /// Set while a thread holds `LIST` and waits for stream locks under it (`flush_all`,
    /// `_flushlbf`). Input on a stream holds that stream's lock, so it must not wait for `LIST` then.
    static FLUSHING: AtomicBool = AtomicBool::new(false);
}

/// The calling thread holds the open-streams list lock while `f` runs. Atomic take and release
/// (D-12.35): `f` may run user code (a cookie stream's function, which may create a thread), so
/// the single-thread form would read the thread mode twice, which costs every `exit` more
/// instructions than the one locked instruction it saves (+5 measured in startup_instr_c).
fn with_list<E: Env, T>(env: &E, f: impl FnOnce() -> T) -> T {
    LIST.lock_raw(env.sys(), Scope::Private);
    let r = f();
    LIST.unlock(env.sys(), Scope::Private);
    r
}

/// [`with_list`] for an `f` that calls nothing outside this module (no user function, so no
/// thread can be created while it runs): the thread mode is read once, and the only thread takes
/// and releases the lock without atomics. `link` and `unlink` (one each per `fopen`/`fclose`)
/// pass here.
#[inline(always)]
fn with_list_inner<E: Env, T>(env: &E, f: impl FnOnce() -> T) -> T {
    niji_rt::with_mode!(m => with_list_in(m, env.sys(), f))
}

/// [`with_list_inner`] in thread mode `M`.
#[inline(always)]
fn with_list_in<M: ThreadMode, S: Sys, T>(m: M, sys: &S, f: impl FnOnce() -> T) -> T {
    LIST.lock_raw_mode(m, sys, Scope::Private);
    let r = f();
    LIST.unlock_mode(m, sys, Scope::Private);
    r
}

/// Add the stream at `fp` to the open-streams list (the head, as the reference library does).
pub fn link<E: Env>(env: &E, fp: usize, file: &[AtomicUsize]) {
    with_list_inner(env, || {
        let head = env.list_head();
        set(file, word::CHAIN, head.load(Acquire));
        head.store(fp, Release);
    });
}

/// Remove the stream at `fp` from the open-streams list.
pub fn unlink<E: Env>(env: &E, fp: usize) {
    with_list_inner(env, || {
        let head = env.list_head();
        let next_of = |a: usize| get(env.file_at(a), word::CHAIN);
        if head.load(Acquire) == fp {
            head.store(next_of(fp), Release);
            return;
        }
        let mut at = head.load(Acquire);
        while at != 0 {
            let next = next_of(at);
            if next == fp {
                set(env.file_at(at), word::CHAIN, next_of(fp));
                return;
            }
            at = next;
        }
    });
}

/// Every open stream's address, with the list lock held.
// Fixed boundary for its start-up/fork hot-text key (off the hot paths, so the call is free).
#[inline(never)]
fn each_stream<E: Env>(env: &E, mut f: impl FnMut(usize)) {
    let mut at = env.list_head().load(Acquire);
    while at != 0 {
        let next = get(env.file_at(at), word::CHAIN);
        f(at);
        at = next;
    }
}

/// `fcloseall`: `close_one` is called on the head of the open-streams list until the list is
/// empty; it must remove the stream it is given (as `fclose` does). The list lock is not held
/// during the call.
pub fn close_every<E: Env>(env: &E, close_one: &mut dyn FnMut(usize)) {
    loop {
        let head = with_list(env, || env.list_head().load(Acquire));
        if head == 0 {
            return;
        }
        close_one(head);
    }
}

/// The lock and record of the stream whose words are `file` (`None`: not set up, or not a
/// record the library made for this `FILE`, [`Env::record`]).
#[inline(always)]
pub fn parts<'a, E: Env>(env: &'a E, file: &[AtomicUsize]) -> Option<(&'a StreamLock, usize)> {
    let ext = get(file, word::EXT);
    env.record(file.as_ptr().addr(), ext).then(|| (env.lock_of(ext), ext))
}

/// The `_codecvt` word (the record's address, unchecked: see [`Env::record`]).
#[inline(always)]
pub fn ext_word(file: &[AtomicUsize]) -> usize {
    get(file, word::EXT)
}

/// Flush every stream with pending output (`fflush(NULL)`, `exit`): 0, or the last error.
pub fn flush_all<E: Env>(env: &E) -> KResult<()> {
    let mut result = Ok(());
    with_list(env, || {
        FLUSHING.store(true, Release);
        let me = env.tid();
        each_stream(env, |fp| {
            let file = env.file_at(fp);
            let Some((lock, ext_addr)) = parts(env, file) else { return };
            lock.lock(env.sys(), me);
            let r = if env.with_ext(ext_addr, |e| matches!(e.kind, Kind::Cookie(_))) {
                flush_cookie_in_list(env, fp, ext_addr, me)
            } else {
                let r = env.with_ext(ext_addr, |e| flush_if_writing(env, file, e));
                lock.unlock(env.sys(), me);
                r
            };
            if let Err(e) = r {
                result = Err(e);
            }
        });
        FLUSHING.store(false, Release);
    });
    result
}

/// Flush `ext` when it is writing or a growing memory stream.
#[inline(always)]
fn flush_if_writing<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<()> {
    if ext.state.role() == Role::Writing || matches!(ext.kind, Kind::Grow(_)) {
        flush(env, file, ext)
    } else {
        Ok(())
    }
}

/// Flush a `Kind::Cookie` stream visited by [`flush_all`], pinning the slot across callbacks.
#[cold]
#[inline(never)]
fn flush_cookie_in_list<E: Env>(env: &E, fp: usize, ext_addr: usize, me: u32) -> KResult<()> {
    with_cookie_locked(env, fp, ext_addr, me, |file, e| {
        if e.state.role() == Role::Writing { flush(env, file, e) } else { Ok(()) }
    })
}

/// `__libc_freeres` (§29.4): every stream gives back the buffer the library allocated for it
/// when the buffer holds nothing. Pending output is written first; a stream with bytes read
/// ahead or pushed back, or whose output cannot be written, keeps its buffer. A stream that gave
/// its buffer back is as before its first use (the next operation allocates again), so a call
/// while streams are still in use loses no data, and a second call finds nothing to release.
#[cold]
#[inline(never)]
pub fn release_buffers<E: Env>(env: &E) {
    with_list(env, || {
        FLUSHING.store(true, Release);
        let me = env.tid();
        each_stream(env, |fp| {
            let file = env.file_at(fp);
            if let Some((lock, ext_addr)) = parts(env, file) {
                lock.lock(env.sys(), me);
                let is_cookie = env.with_ext(ext_addr, |e| matches!(e.kind, Kind::Cookie(_)));
                if is_cookie {
                    with_cookie_locked(env, fp, ext_addr, me, |file, e| release_buffer(env, file, e));
                } else {
                    env.with_ext(ext_addr, |e| release_buffer(env, file, e));
                    lock.unlock(env.sys(), me);
                }
            }
        });
        FLUSHING.store(false, Release);
    });
}

/// [`release_buffers`] for one stream, under its lock.
fn release_buffer<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) {
    if ext.kind == Kind::Closed || ext.buf == 0 || !ext.buf_owned {
        return;
    }
    load(file, ext);
    match ext.state.role() {
        Role::Writing => {
            if flush(env, file, ext).is_err() {
                return;
            }
        }
        // Nothing read ahead: going idle without a seek loses nothing (EOF and error stay).
        Role::Reading if ext.state.unread() == 0 => ext.state.purge(),
        _ => {}
    }
    if ext.kind == Kind::Closed || ext.buf == 0 || !ext.buf_owned || ext.state.role() != Role::Idle {
        return;
    }
    env.free(ext.buf);
    ext.buf = 0;
    ext.buf_len = 0;
    ext.buf_owned = false;
    store(file, ext);
}

/// Flush the line-buffered streams with pending output (`_flushlbf`; ISO C: before input
/// from a line-buffered or unbuffered stream). With `try_only` (input, which holds its own
/// stream's lock), a stream's lock is never waited for while another is held: streams busy in
/// another thread are skipped, and so is the whole flush while another thread is flushing every
/// stream (it may be waiting for the caller's stream). A list held only to open or close a stream
/// is waited for.
pub fn flush_line_buffered<E: Env>(env: &E, try_only: bool) {
    let me = env.tid();
    if try_only {
        while !LIST.try_lock() {
            if FLUSHING.load(Acquire) {
                return;
            }
            env.sys().sched_yield();
        }
    } else {
        LIST.lock_raw(env.sys(), Scope::Private);
        FLUSHING.store(true, Release);
    }
    each_stream(env, |fp| flush_lbf_one(env, fp, me, try_only));
    if !try_only {
        FLUSHING.store(false, Release);
    }
    LIST.unlock(env.sys(), Scope::Private);
}

/// Flush one line-buffered writing stream visited by [`flush_line_buffered`].
fn flush_lbf_one<E: Env>(env: &E, fp: usize, me: u32, try_only: bool) {
    let file = env.file_at(fp);
    let Some((lock, ext_addr)) = parts(env, file) else { return };
    if try_only {
        if !lock.try_lock(me) {
            return;
        }
    } else {
        lock.lock(env.sys(), me);
    }
    let (is_cookie, should_flush) = env.with_ext(ext_addr, |e| {
        let lbf = e.state.role() == Role::Writing && e.state.policy == Policy::Line;
        (matches!(e.kind, Kind::Cookie(_)), lbf)
    });
    if !should_flush {
        lock.unlock(env.sys(), me);
        return;
    }
    if is_cookie {
        with_cookie_locked(env, fp, ext_addr, me, |file, e| {
            let _ = cookie_flush(env, file, e);
        });
    } else {
        env.with_ext(ext_addr, |e| {
            let _ = run(env, file, e, |s, b, back| s.flush(b, back));
        });
        lock.unlock(env.sys(), me);
    }
}

/// Take (`true`) or release the open-streams list lock around `fork`, so that the child sees a
/// consistent list (D-18.6).
pub fn hold_list<S: Sys>(sys: &S, take: bool) {
    if take {
        LIST.lock_raw(sys, Scope::Private);
    } else {
        LIST.unlock(sys, Scope::Private);
    }
}

/// `_IO_list_resetlock`: the open-streams list lock becomes free, whoever held it.
pub fn reset_list_lock() {
    LIST.reset();
}

/// After `fork`, in the child: free the list lock, flush flag, and vanished threads' stream locks,
/// and remap locks held by the forking thread (`parent_tid`) to the child's TID (D-18.6).
pub fn reset_locks_in_child<E: Env>(env: &E, parent_tid: u32) {
    LIST.reset();
    if FLUSHING.load(Relaxed) {
        FLUSHING.store(false, Release);
    }
    let child_tid = env.tid();
    each_stream(env, |fp| {
        if let Some((lock, _)) = parts(env, env.file_at(fp)) {
            lock.reset_in_child(parent_tid, child_tid);
        }
    });
}

/// True while a flush across all streams is in progress.
pub fn is_flushing() -> bool {
    FLUSHING.load(Acquire)
}

// ------------------------------------------------------------------------------ opening

/// A parsed `fopen` mode (D-12.3).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Mode {
    /// The stream reads.
    pub read: bool,
    /// The stream writes.
    pub write: bool,
    /// Writes append (`a`).
    pub append: bool,
    /// Create the file (`w`, `a`).
    pub create: bool,
    /// Truncate it (`w`).
    pub truncate: bool,
    /// `x`: fail if it exists.
    pub exclusive: bool,
    /// `e`: close on exec.
    pub cloexec: bool,
    /// The first letter (`r`, `w` or `a`).
    pub first: u8,
}

/// Parse a mode: `r`, `w` or `a`, then any of `+ b c e m x` (`c`: no cancellation points,
/// which stdio has none of; `m`: read through a mapping, served by reading), up to a comma
/// (`,ccs=` is handled by the caller). `EINVAL` for anything else first.
pub fn parse_mode(mode: &[u8]) -> KResult<Mode> {
    let mut m = Mode { first: *mode.first().ok_or(Errno::EINVAL)?, ..Mode::default() };
    match m.first {
        b'r' => m.read = true,
        b'w' => {
            m.write = true;
            m.create = true;
            m.truncate = true;
        }
        b'a' => {
            m.write = true;
            m.create = true;
            m.append = true;
        }
        _ => return Err(Errno::EINVAL),
    }
    for &c in mode.iter().skip(1).take_while(|&&c| c != b',') {
        match c {
            b'+' => {
                m.read = true;
                m.write = true;
            }
            b'x' => m.exclusive = true,
            b'e' => m.cloexec = true,
            _ => {}
        }
    }
    Ok(m)
}

/// Translate a parsed `fopen` specification into Linux `O_*` bits.
pub fn open_flags(m: &Mode) -> u32 {
    use niji_kernel::uapi::{O_APPEND, O_CLOEXEC, O_CREAT, O_EXCL, O_RDONLY, O_RDWR, O_TRUNC, O_WRONLY};
    let mut f = match (m.read, m.write) {
        (true, true) => O_RDWR,
        (false, true) => O_WRONLY,
        _ => O_RDONLY,
    };
    if m.create {
        f |= O_CREAT;
    }
    if m.truncate {
        f |= O_TRUNC;
    }
    if m.append {
        f |= O_APPEND;
    }
    if m.exclusive {
        f |= O_EXCL;
    }
    if m.cloexec {
        f |= O_CLOEXEC;
    }
    f
}

/// Set up a stream on `kind` in a fresh record and `FILE` (fully buffered; a descriptor that
/// is a terminal is line-buffered).
pub fn setup<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, kind: Kind, m: &Mode, fd: i32) {
    let policy = match kind {
        Kind::Fd(f) if env.sys().tcgets(fd_of(f)).is_ok() => Policy::Line,
        _ => Policy::Full,
    };
    *ext = Ext { state: State::new(m.read, m.write, m.append, policy), kind, open: true, printf_plans: ext.printf_plans, ..Ext::default() };
    set(file, word::FLAGS, 0);
    set(file, word::FILENO, usize::try_from(u32::from_ne_bytes(fd.to_ne_bytes())).unwrap_or(0));
    set(file, word::MODE, 0);
    store(file, ext);
}

/// Set up a standard stream (`fd` 0, 1, 2) at first use: `stdin` reads, the others write;
/// `stderr` is unbuffered.
// Always inlined so its code stays inside the keyed caller across profiles.
#[inline(always)]
pub fn setup_standard<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, fd: i32) {
    let m = if fd == 0 { Mode { read: true, first: b'r', ..Mode::default() } } else { Mode { write: true, first: b'w', ..Mode::default() } };
    let flags = get(file, word::FLAGS);
    setup(env, file, ext, Kind::Fd(fd), &m, fd);
    // A program may have set the indicators or the locking mode before first use.
    set(file, word::FLAGS, flags);
    load(file, ext);
    if fd == 2 {
        ext.state.policy = Policy::Unbuffered;
    }
}

// ------------------------------------------------------------------------------ closing

/// `fclose` after the stream left the open-streams list: flush, release the backing and the
/// buffer. The stream is gone either way; the first error is reported.
pub fn close<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<()> {
    let flushed = match ext.kind {
        Kind::Closed => Ok(()),
        // A cookie stream that is reading drops its read-ahead: no give-back seek through the
        // caller's hook, so a hook that cannot seek does not fail the close (GitHub #20; probe:
        // the reference calls no seek hook at close). A descriptor still gets the give-back
        // (POSIX `fclose`).
        Kind::Cookie(_) if ext.state.role() == Role::Reading => Ok(()),
        _ => flush(env, file, ext),
    };
    let closed = match ext.kind {
        Kind::Closed => Ok(()),
        Kind::Fd(fd) => env.sys().close(fd_of(fd)),
        Kind::Mem(m) => {
            if m.owned {
                env.free(m.addr);
            }
            Ok(())
        }
        Kind::Grow(g) => {
            // Closing terminates the data at the published size (a flush does not), as the
            // reference library does.
            let unit = if g.wide { 4 } else { 1 };
            let at = g.pos.min(g.len);
            env.with_bytes_mut(g.buf, g.cap, |buf| {
                if let Some(t) = buf.get_mut(at..at + unit) {
                    niji::mem::fill(t, 0);
                }
            });
            Ok(())
        }
        Kind::Cookie(c) => cookie_close(env, file, ext, c),
    };
    if ext.buf_owned && ext.buf != 0 {
        env.free(ext.buf);
    }
    *ext = Ext { printf_plans: ext.printf_plans, ..Ext::default() };
    store(file, ext);
    set(file, word::FILENO, usize::try_from(u32::from_ne_bytes((-1i32).to_ne_bytes())).unwrap_or(0));
    flushed.and(closed)
}

// ------------------------------------------------------------------------------ operations

/// A byte operation makes an undecided stream byte-oriented (§12.1). On a wide-oriented stream
/// it fails (D-12.14): `false`.
fn byte_oriented(file: &[AtomicUsize]) -> bool {
    let Some(w) = file.get(word::MODE) else { return true };
    let v = w.load(Relaxed);
    match low_int(v) {
        0 => {
            w.store(with_low_int(v, -1), Relaxed);
            true
        }
        m => m < 0,
    }
}

/// A byte read (`fgetc`, `fread`, `fgets`, `getdelim`), `ungetc` or `fputc` makes an undecided
/// stream byte-oriented (§12.1); on a wide-oriented stream it works on the stream's bytes in
/// order (D-12.27): the wide layer decodes one character at a time from the same buffer, so
/// the next byte is the one after the last character delivered (after an invalid sequence,
/// its first byte), with the indicators a byte operation sets. The orientation stays wide.
fn byte_access(file: &[AtomicUsize]) {
    byte_oriented(file);
}


/// `fwrite`, `fputs`: bytes from `data`.
#[inline(never)]
pub fn write<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, data: &[u8]) -> Transfer {
    if !byte_oriented(file) {
        return Transfer { done: 0, error: Some(Errno::EINVAL) };
    }
    write_raw(env, file, ext, data)
}

/// Bytes from `data`, whatever the orientation (the wide layer's output).
fn write_raw<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, data: &[u8]) -> Transfer {
    if window_put(env, file, ext, data) {
        return Transfer { done: data.len(), error: None };
    }
    if let Some(t) = write_direct(env, file, ext, data) {
        return t;
    }
    if matches!(ext.kind, Kind::Cookie(_)) {
        return cookie_write(env, file, ext, data);
    }
    run(env, file, ext, |s, b, back| s.write(b, back, data)).unwrap_or_else(|e| Transfer { done: 0, error: Some(e) })
}

/// The output straddle path: a fully buffered, byte-oriented descriptor stream
/// that is writing, given a block smaller than its buffer that does not fit the room left, fills the
/// buffer with the head, writes the whole buffer, and keeps the tail at the front: the same
/// `write` calls, results, state and `FILE` words as [`State::write`]'s head copy, drain and tail
/// copy, without [`run`]'s set-up ([`load`], [`store`]) and the engine's loop. Only the write
/// pointer and end change on success (the read words, base words and indicators are what the last
/// [`store`] of a writing stream published). An error (or a zero write) is the engine's ([`State::write_failed`]): the
/// head is counted, the rest dropped, the stream idle with its error indicator set. `None`: it does
/// not apply, nothing changed.
#[cold]
#[inline(never)]
fn write_straddle<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, data: &[u8]) -> Option<Transfer> {
    let Kind::Fd(fd) = ext.kind else { return None };
    let (len, s) = (ext.buf_len, &ext.state);
    if ext.buf == 0 || s.role() != Role::Writing || s.policy != Policy::Full || s.wend != len || data.len() >= len.saturating_sub(RESERVE) || low_int(get(file, word::MODE)) >= 0 {
        return None;
    }
    let at = get(file, word::WRITE_PTR).wrapping_sub(ext.buf);
    if at < RESERVE || at > len {
        return None;
    }
    let head = len - at;
    if head >= data.len() {
        return None;
    }
    env.with_bytes_mut(ext.buf, len, |buf| {
        let (Some(hd), Some(src)) = (buf.get_mut(at..len), data.get(..head)) else { return None };
        niji::mem::copy(hd, src);
        ext.pos_known = false;
        let mut from = RESERVE;
        while from < len {
            let e = match buf.get(from..len).map(|r| env.sys().write(fd_of(fd), r)) {
                Some(Ok(n)) if n > 0 => {
                    from += n;
                    continue;
                }
                Some(Ok(_)) => Errno::EIO,
                Some(Err(e)) => e,
                None => Errno::EINVAL,
            };
            load(file, ext);
            ext.state.write_failed(e);
            store(file, ext);
            return Some(Transfer { done: head, error: Some(e) });
        }
        let tail = data.len() - head;
        if let (Some(dst), Some(src)) = (buf.get_mut(RESERVE..RESERVE + tail), data.get(head..)) {
            niji::mem::copy(dst, src);
        }
        let s = &mut ext.state;
        (s.rpos, s.rend, s.wpos, s.wend, s.win_known) = (RESERVE, RESERVE, RESERVE + tail, len, false);
        set(file, word::WRITE_PTR, ext.buf + RESERVE + tail);
        set(file, word::WRITE_END, ext.buf + len);
        Some(Transfer { done: data.len(), error: None })
    })
}

/// The output direct path: an unbuffered stream, or a line-buffered one given a text
/// shorter than its buffer that ends in a newline, already writing with nothing pending, on a
/// descriptor, writes `data` with `write(2)` straight from the caller's bytes, without the
/// engine's set-up ([`load`], [`State::write`]'s drain, the window [`store`]). The same `write`
/// calls, results, state and `FILE` words as [`State::write`] (stderr pays this per line):
/// - unbuffered (and a line-buffered text at least as large as the buffer, which the engine
///   writes through the same way): the bytes written before an error are the count;
/// - line-buffered: the engine copies `data` into the empty buffer and writes it through its last
///   newline (the last byte), so the same bytes in the same calls; an error drops them and
///   reports all of them accepted, as the engine's buffered copy does.
///
/// After an error the stream is as the engine leaves it ([`State::write_failed`]), else writing with an empty
/// window: the window's `FILE` words are the same closed window at the reserve either way, so
/// only an error writes the state back. `None`: it does not apply, nothing changed.
#[inline(always)]
fn write_direct<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, data: &[u8]) -> Option<Transfer> {
    let Kind::Fd(fd) = ext.kind else { return None };
    let s = &ext.state;
    let line = match s.policy {
        Policy::Unbuffered => false,
        Policy::Line if data.last() == Some(&b'\n') => true,
        // The size test is here, not in the callee: a block the buffer cannot hold (written through)
        // pays no call for a path that cannot apply to it. A tail call: nothing is live after it.
        // (a block of the buffer's size or more is written through; the callee makes the exact test)
        Policy::Full if data.len() < ext.buf_len => return write_straddle(env, file, ext, data),
        _ => return None,
    };
    // Writing with nothing pending, and the published write pointer at the reserve (what
    // [`load`] would read back): no byte waits in the buffer.
    if ext.buf == 0 || s.role() != Role::Writing || s.wpos != RESERVE || s.wend != RESERVE || get(file, word::WRITE_PTR) != ext.buf.wrapping_add(RESERVE) {
        return None;
    }
    let line = line && data.len() < ext.buf_len.saturating_sub(RESERVE);
    ext.pos_known = false;
    let mut done = 0usize;
    while let Some(rest) = data.get(done..).filter(|r| !r.is_empty()) {
        let e = match env.sys().write(fd_of(fd), rest) {
            Ok(n) if n > 0 => {
                done += n;
                continue;
            }
            Ok(_) => Errno::EIO,
            Err(e) => e,
        };
        load(file, ext);
        ext.state.write_failed(e);
        store(file, ext);
        return Some(Transfer { done: if line { data.len() } else { done }, error: Some(e) });
    }
    ext.state.win_known = false;
    Some(Transfer { done, error: None })
}

/// The fast path of byte output inside the operations, whatever the orientation (the wide
/// layer's bytes too): when `data` fits in the engine's write window, copy it there and advance
/// `_IO_write_ptr`, exactly as header-inline `putc` does (D-12.11); the next operation's `load`
/// sees the bytes. The window is the engine's (`wend`), not the published one, which a
/// wide-oriented stream keeps closed ([`store`]; there both words move together). The window is
/// open only on a fully buffered stream that is writing (a line-buffered or unbuffered one keeps
/// it empty), so the policy's flushes are unchanged. Whether it applied.
#[inline(always)]
fn window_put<E: Env>(env: &E, file: &[AtomicUsize], ext: &Ext, data: &[u8]) -> bool {
    // The offset of the write pointer in the buffer and where the block would end: a pointer
    // before the buffer wraps to a huge offset, so the end test covers "outside" on both sides
    // (zero bytes outside the window are left to the engine, which accepts them). The mode word
    // is read only once the copy is known to happen, so the write-through case does not pay for it.
    // (A `FILE` image too short to hold the pointer has none: the engine's.)
    let Some(wp) = file.get(word::WRITE_PTR) else { return false };
    if ext.state.role() != Role::Writing {
        return false;
    }
    let p = wp.load(Relaxed);
    let at = p.wrapping_sub(ext.buf);
    let Some(stop) = at.checked_add(data.len()) else { return false };
    // (No buffer yet is tested last: the block that does not fit says no first.)
    if stop > ext.state.wend.min(ext.buf_len) || ext.buf == 0 {
        return false;
    }
    env.with_bytes_mut(ext.buf, ext.buf_len, |buf| match buf.get_mut(at..stop) {
        Some(dst) => {
            let shut = low_int(get(file, word::MODE)) >= 0;
            niji::mem::copy(dst, data);
            wp.store(p + data.len(), Relaxed);
            if shut {
                set(file, word::WRITE_END, p + data.len());
            }
            true
        }
        None => false,
    })
}

/// The engine's write window held across one operation that writes many pieces (`vfprintf`,
/// D-12.19): the conditions and the bounds are exactly [`window_put`]'s, checked once
/// when it is opened, and `_IO_write_ptr` is published once ([`Window::publish`]) instead of per
/// piece. Offsets into the stream's buffer: `at` is where the next byte goes, `end` the window's
/// end (`at == end`: closed). Valid only while the caller holds the stream's lock (or needs
/// none) and makes no other call on the stream: before any other operation on it, publish,
/// and open a new window after.
pub struct Window {
    buf: usize,
    len: usize,
    at: usize,
    end: usize,
}

impl Window {
    /// The open window of a byte-oriented, fully buffered stream that is writing, else a
    /// closed one (the conditions of [`window_put`]; an undecided stream stays closed until an
    /// operation orients it).
    #[inline]
    pub fn open(file: &[AtomicUsize], ext: &Ext) -> Window {
        let closed = Window::closed();
        if ext.buf == 0 || ext.state.role() != Role::Writing || low_int(get(file, word::MODE)) >= 0 {
            return closed;
        }
        let p = get(file, word::WRITE_PTR);
        let end = ext.state.wend.min(ext.buf_len);
        match p.checked_sub(ext.buf) {
            Some(at) if at <= end => Window { buf: ext.buf, len: ext.buf_len, at, end },
            _ => closed,
        }
    }

    /// A closed window (every piece goes the general way).
    #[inline]
    pub const fn closed() -> Window {
        Window { buf: 0, len: 0, at: 0, end: 0 }
    }

    /// Copy `data` into the window when it fits; whether it did.
    #[inline(always)]
    pub fn put<E: Env>(&mut self, env: &E, data: &[u8]) -> bool {
        if self.end - self.at < data.len() {
            return false;
        }
        let to = self.at + data.len();
        env.with_bytes_mut(self.buf, self.len, |buf| match buf.get_mut(self.at..to) {
            Some(dst) => {
                niji::mem::copy(dst, data);
                self.at = to;
                true
            }
            None => false,
        })
    }

    /// Publish the bytes put so far: `_IO_write_ptr` moves to the window's position (nothing
    /// for a closed window).
    #[inline]
    pub fn publish(&self, file: &[AtomicUsize]) {
        if self.buf != 0 {
            set(file, word::WRITE_PTR, self.buf + self.at);
        }
    }
}

/// `fputc` and `__overflow`.
pub fn putc<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, c: u8) -> KResult<()> {
    byte_access(file);
    if window_put(env, file, ext, &[c]) {
        return Ok(());
    }
    if matches!(ext.kind, Kind::Cookie(_)) {
        return cookie_write(env, file, ext, &[c]).error.map_or(Ok(()), Err);
    }
    run(env, file, ext, |s, b, back| s.putc(b, back, c))?
}

/// `fflush` of one stream. A growing buffer's variables are updated.
#[inline(never)]
pub fn flush<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<()> {
    if ext.kind == Kind::Closed {
        return Err(Errno::EBADF);
    }
    if matches!(ext.kind, Kind::Cookie(_)) {
        return cookie_flush(env, file, ext);
    }
    // Without a buffer nothing is pending or read ahead (the read and write roles need one),
    // so there is nothing to flush - and no buffer to allocate for it (avoiding a block-size
    // query and malloc/free pair on `fclose` of an unused stream).
    if ext.buf != 0 {
        let gave_back = ext.state.role() == Role::Reading;
        run(env, file, ext, |s, b, back| s.flush(b, back))??;
        // After giving read-ahead back (D-12.22), the descriptor is handed over
        // (POSIX 2.5.1), so the next `ftell` asks the kernel again, as the reference library
        // does (probe f21612fa).
        if gave_back {
            ext.pos_known = false;
        }
    }
    if let Kind::Grow(g) = &mut ext.kind {
        grow_flush(env, g)?;
    }
    Ok(())
}
