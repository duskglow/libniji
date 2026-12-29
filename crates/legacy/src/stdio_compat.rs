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
use niji::stream::{Backing, Policy, Role, State, Transfer, Whence, RESERVE};
use niji::iconv;
use niji::locale::Locale;
use niji::text::{self, Decoded, Encoding, MbState};
use niji_kernel::fd::Fd;
use niji_kernel::sys::Sys;
use niji_rt::futex::Scope;
use niji_rt::sync::RawMutex;
use niji_rt::thread::mode::Mode as ThreadMode;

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


/// A cookie hook's result: a negative count fails with the `errno` the hook left (`EIO` when it
/// left none that the kernel defines), as the reference library keeps it.
fn hook_result<E: Env>(env: &E, r: isize) -> KResult<usize> {
    usize::try_from(r).map_err(|_| Errno::new(env.errno()).unwrap_or(Errno::EIO))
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

/// A write to a fixed buffer (the reference library's observed rules, §12.3): as much as fits;
/// in the modes that keep a NUL after the data, a write that would run past the end stops one
/// byte short, and a NUL follows the data whenever it ends before the buffer does.
#[inline(never)]
fn mem_write<E: Env>(env: &E, m: &mut MemStream, data: &[u8]) -> KResult<usize> {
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
fn grow_fill<E: Env>(env: &E, g: &mut GrowStream, at: usize) -> KResult<()> {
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
fn grow_write<E: Env>(env: &E, g: &mut GrowStream, data: &[u8]) -> KResult<usize> {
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

// ------------------------------------------------------------------------------ cookie streams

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
fn cookie_flush<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<()> {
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
fn cookie_write<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, data: &[u8]) -> Transfer {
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
fn cookie_getc<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<Option<u8>> {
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
fn cookie_window<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<usize> {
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
fn cookie_read<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, out: &mut [u8]) -> Transfer {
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
fn cookie_ungetc<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, c: u8) -> KResult<()> {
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
fn cookie_read_line_into<E: Env>(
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
fn cookie_read_until<E: Env>(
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
fn cookie_tell<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<u64> {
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
fn cookie_seek<E: Env>(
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
fn cookie_close<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, c: CookieStream) -> KResult<()> {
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
fn maybe_flush_lbf<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) {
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
fn with_cookie_locked<E: Env, R>(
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

/// Whether reading from this stream first flushes the line-buffered streams (ISO C).
fn input_flushes(ext: &Ext) -> bool {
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
/// Exactly what the engine does for that stream ([`State::getc`]: enter reading, fill, take one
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
    // As [`Live`] and [`State::fill`] would: track the offset, note where the window ends.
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
fn getc_raw<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<Option<u8>> {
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
    /// ([`State::read`]) takes over, exactly where its own loop would.
    Part(usize),
    /// The whole transfer.
    Done(Transfer),
}

/// The `fread` direct path: a request at least as large as the buffer on a fully
/// buffered stream that is already set up, with nothing read ahead, goes from the backing
/// straight into `out` without the engine's set-up (`ensure_buffer`, a second [`load`], the
/// window store). It makes the backing calls, and leaves the state, that [`State::read`] would:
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
    // window's end (D-12.22, [`State::win_known`]).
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

/// The front path of byte output (P5, P5b; D-12.19): when `data` fits in the published write
/// window, copy it there and advance `_IO_write_ptr`; whether it applied. By the window-closed
/// invariant ([`store`]) an open window means a set-up, byte-oriented, fully buffered stream
/// that is writing, so no other state is consulted; the one bound is that the bytes land inside
/// the stream's own buffer (`ptr - buf < len`), whatever the window words say. Anything else (a
/// closed or full window) is left to [`putc`] and [`write`], so the answers and side effects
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

/// `ungetc`.
pub fn ungetc<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, c: u8) -> KResult<()> {
    byte_access(file);
    ungetc_raw(env, file, ext, c)
}

fn ungetc_raw<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext, c: u8) -> KResult<()> {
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

/// Flush tail for a growing memory stream: zero-extend past a forward seek and publish pointer/size.
#[cold]
#[inline(never)]
fn grow_flush<E: Env>(env: &E, g: &mut GrowStream) -> KResult<()> {
    if g.pos > g.len {
        grow_write(env, g, &[])?;
    }
    grow_publish(env, g);
    Ok(())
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
/// run: the same answer as [`State::tell`] through [`run`] (the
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

/// [`tell`] of a growing buffer (D-12.14): the write position; while that is 0, a byte
/// stream answers its read cursor instead. A nonzero answer also ends the data there and
/// restarts reading there, as a seek to it does.
fn grow_tell<E: Env>(env: &E, file: &[AtomicUsize], ext: &mut Ext) -> KResult<u64> {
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

// ------------------------------------------------------------------------------ the wide layer

impl Wide {
    /// Forget the characters given back and a partial character (a seek, a purge).
    fn forget_input(&mut self) {
        self.back_len = 0;
        self.decode = MbState::INITIAL;
        self.last = None;
        self.pending_len = 0;
        self.partial = 0;
    }

    /// The bytes read but not yet delivered: the characters given back (by their encoded
    /// length) and a partial character.
    #[inline(always)]
    fn back_bytes(&self) -> usize {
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
/// [`State::getc`] hands out, a byte in the window never refills or flushes the line-buffered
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

/// `ungetwc`: give `c` back (up to [`WIDE_BACK`] characters); clears the end-of-file indicator.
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
