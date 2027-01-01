//! Thread bookkeeping (spec §22.1–§22.3, §22.6; D-22.1–D-22.11): the per-thread *descriptor*,
//! the layout of a thread's mapping, the join and cancellation state machines, and the
//! process-wide key table. The boundary creates threads (`niji_boundary::thread`); every
//! decision is here.
//!
//! **A thread's mapping** (D-22.9), from low to high addresses: the guard (no access), the
//! stack, the static TLS block, the thread block (the thread pointer), the descriptor, and the
//! key area. A caller-supplied stack (`pthread_attr_setstack`) gets only the part from the TLS
//! block up, in a mapping of its own.
//!
//! **The descriptor** is all atomics, so the creating thread, the thread itself, a joiner and
//! the internal signal's handler can share it. The thread block names it (word 0xa0); a thread
//! the host C library created (D-22.10) gets an *adopted* descriptor on first need, without
//! the join and stack parts.

#![allow(clippy::arithmetic_side_effects)] // offsets inside one mapping, key indexes below KEYS

use core::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering::{AcqRel, Acquire, Relaxed, Release}};

use niji_kernel::uapi::Rseq;

use crate::tls::{TlsImage, BLOCK_SIZE};

pub mod mode;

/// The page size.
pub const PAGE: usize = 4096;
/// Keys a thread can hold values for (`PTHREAD_KEYS_MAX` stays 1024 in the ABI; more are
/// allowed, D-22.5).
pub const KEYS: usize = 4096;
/// Destructor rounds at thread exit (`PTHREAD_DESTRUCTOR_ITERATIONS`).
pub const DESTRUCTOR_ROUNDS: usize = 4;
/// Bytes of a thread's key area: a value and a sequence number per key.
pub const KEY_AREA: usize = KEYS * 16;
/// Bytes of a thread's result slots (D-H3), right after its key area: one per entry point that
/// returns a library-owned text per thread.
pub const SLOT_AREA: usize = SLOTS * SLOT_SIZE;
/// Result slots per thread.
pub const SLOTS: usize = 17;
/// Bytes of one result slot.
pub const SLOT_SIZE: usize = 32;
/// The result slot of `strerror` (§2.2).
pub const SLOT_STRERROR: usize = 0;
/// The result slot of `strsignal` (§20.8).
pub const SLOT_STRSIGNAL: usize = 1;
/// The `struct tm` that `gmtime` and `localtime` share (§23.5): two slots (56 bytes).
pub const SLOT_TM: usize = 2;
/// The text that `asctime` and `ctime` share (§23.5): 26 bytes.
pub const SLOT_ASCTIME: usize = 4;
/// The `struct tm` `getdate` returns (§23.7): two slots (56 bytes).
pub const SLOT_GETDATE: usize = 5;
/// The text `inet_ntoa` returns (§15.3): 16 bytes.
pub const SLOT_INET_NTOA: usize = 7;
/// The text `ether_ntoa` returns (§15.7): 18 bytes.
pub const SLOT_ETHER_NTOA: usize = 8;
/// The `struct ether_addr` `ether_aton` returns (§15.7): 6 bytes.
pub const SLOT_ETHER_ATON: usize = 9;
/// Per-thread result table slot (D-C0.2, D-13.15, D-16.2, D-17.3): word 0 points to a lazily
/// allocated table backing non-`_r` database, mount, and formatting buffers (freed on thread exit).
/// Byte 8 holds the `regexec` scratch busy flag preventing signal-handler aliasing (D-14.12).
pub const SLOT_RECORDS: usize = 10;
/// The bytes of [`SLOT_RECORDS`] the result table uses: the table's address (word 0).
pub const RECORDS_AREA: usize = 8;

// ------------------------------------------------------------------------------ cancellation

/// Cancellation word: cancellation disabled (`PTHREAD_CANCEL_DISABLE`).
pub const CANCEL_DISABLED: u32 = 1;
/// Cancellation word: asynchronous type (`PTHREAD_CANCEL_ASYNCHRONOUS`).
pub const CANCEL_ASYNC: u32 = 2;
/// Cancellation word: a request arrived (`pthread_cancel`).
pub const CANCEL_REQUESTED: u32 = 4;
/// Cancellation word: the thread is acting on a request or exiting; no further action.
pub const CANCEL_ACTING: u32 = 8;
/// Cancellation word: a cancellation point's system call found the request due (the window
/// returned `-ECANCELED`, or the call was interrupted while it was due); the export acts on it
/// once its C result is formed (D-22.2). Not a bit the window tests.
pub const CANCEL_HIT: u32 = 16;
/// The bits the C layer's cancellation window tests: `(word & MASK) == REQUESTED` means
/// "act now" (machine/thread_start.S).
pub const CANCEL_WINDOW_MASK: u32 = CANCEL_DISABLED | CANCEL_REQUESTED | CANCEL_ACTING;

/// True if a thread with cancellation word `w` must act on a request at a cancellation point.
pub fn cancel_due(w: u32) -> bool {
    w & CANCEL_WINDOW_MASK == CANCEL_REQUESTED
}

// ------------------------------------------------------------------------------ joining

/// Join state: joinable, running or exited, not yet joined.
pub const JOINABLE: u32 = 0;
/// Join state: detached; its exit releases it.
pub const DETACHED: u32 = 1;
/// Join state: a joiner has claimed it (a second join or a detach is refused).
pub const JOINING: u32 = 2;

/// `pthread_detach`: `Some(true)` if the thread had exited already (the caller releases it
/// now), `Some(false)` if its exit will; `None` if it is not joinable.
pub fn detach(state: &AtomicU32, exited: bool) -> Option<bool> {
    state.compare_exchange(JOINABLE, DETACHED, AcqRel, Acquire).ok().map(|_| exited)
}

/// Claim a thread for joining: `false` if it is detached or already being joined.
pub fn claim_join(state: &AtomicU32) -> bool {
    state.compare_exchange(JOINABLE, JOINING, AcqRel, Acquire).is_ok()
}

// ------------------------------------------------------------------------------ the descriptor

/// The descriptor. Everything the thread runtime keeps per thread, beyond the thread block.
#[repr(C, align(64))]
pub struct Thread {
    /// The kernel's robust-list head (`set_robust_list`): the list (a self-pointing link when
    /// empty), the futex word's offset from a list entry, the entry being changed.
    pub robust: [AtomicUsize; 3],
    /// `DESC_*` flags.
    pub flags: AtomicU32,
    /// The join state (`JOINABLE`, `DETACHED`, `JOINING`).
    pub join: AtomicU32,
    /// The cancellation word (`CANCEL_*`).
    pub cancel: AtomicU32,
    /// The setxid request word (D-17.7): the request's generation this thread has served.
    pub setxid: AtomicU32,
    /// The start routine (a C function pointer).
    pub start: AtomicUsize,
    /// Its argument.
    pub arg: AtomicUsize,
    /// The thread's result (`pthread_exit`'s value, or the start routine's).
    pub result: AtomicUsize,
    /// The newest registered cleanup buffer (`__pthread_register_cancel`), 0 for none.
    pub cleanup_jmp: AtomicUsize,
    /// The newest old-style cleanup record (`_pthread_cleanup_push`), 0 for none.
    pub cleanup_old: AtomicUsize,
    /// The thread this one is joining (deadlock detection), 0 for none.
    pub joining: AtomicUsize,
    /// The whole mapping: base (0 for the initial and adopted threads).
    pub map_base: AtomicUsize,
    /// Total byte span of the thread allocation including guard and TLS.
    pub map_len: AtomicUsize,
    /// The stack: lowest usable address.
    pub stack_lo: AtomicUsize,
    /// Usable call-stack byte capacity excluding the guard region.
    pub stack_size: AtomicUsize,
    /// Guard bytes below the stack.
    pub guard: AtomicUsize,
    /// The signal mask the thread starts with.
    pub sigmask: AtomicU64,
    /// The thread list's links (descriptor addresses).
    pub next: AtomicUsize,
    /// Previous in the thread list.
    pub prev: AtomicUsize,
    /// The scheduling policy libniji keeps for the thread (D-22.35): the one it was created with
    /// (`DESC_SCHED_EXPLICIT`), its creator's record, or the last a `pthread_setschedparam` set,
    /// as passed (`SCHED_RESET_ON_FORK` included). Learned from the kernel only by
    /// `pthread_getschedparam`, while `DESC_POLICY_KNOWN` is clear; `pthread_getattr_np`
    /// reports it as it is.
    pub sched_policy: AtomicI32,
    /// The priority kept the same way (`DESC_PRIO_KNOWN`; `pthread_setschedprio` sets it too).
    pub sched_prio: AtomicI32,
    /// The key area's address.
    pub keys: AtomicUsize,
    /// A start handshake word (the creator waits for the new thread's verdict when attributes
    /// ask for scheduling or affinity it must apply itself).
    pub started: AtomicU32,
    /// The verdict: 0 or an error number.
    pub start_error: AtomicU32,
    /// The per-thread result slots of D-H3 (`strsignal` and friends): an address, 0 until used.
    pub slots: AtomicUsize,
    /// The CPU affinity the creator asked for: address of a mask copied into the mapping (0:
    /// inherit).
    pub affinity: AtomicUsize,
    /// Size of the affinity mask.
    pub affinity_len: AtomicUsize,
    /// The thread pointer (`pthread_t`).
    pub tp: AtomicUsize,
    /// The reclaim token: whoever moves it from 0 to 1 recycles the mapping (the exiting
    /// thread of a detached thread, a detacher of an exited one, or the joiner).
    pub reclaim: AtomicU32,
    /// The restartable-sequences area (`struct rseq`, 32 bytes, 32-aligned; D-22.7).
    pub rseq: Rseq,
    /// The forced unwind of an exiting or cancelled thread (D-22.19): the exception object it
    /// hands the program's unwinder, which must outlive every frame the unwind leaves.
    pub unwind: UnwindArea,
}

/// The exception object of a thread's forced unwind (Itanium C++ ABI §1.2, `struct
/// _Unwind_Exception`: class, cleanup function, two words private to the unwinder; 16-aligned),
/// then the canonical frame address of the last frame the unwind passed (the stop function's).
/// Written in full when an unwind starts; nothing reads it before that.
#[repr(C, align(16))]
#[derive(Default)]
pub struct UnwindArea {
    /// The words: `[UNWIND_CLASS..=UNWIND_PRIVATE2]` the exception, then [`UNWIND_LAST_CFA`].
    pub words: [AtomicUsize; 6],
}

/// [`UnwindArea`] word: `exception_class`.
pub const UNWIND_CLASS: usize = 0;
/// [`UnwindArea`] word: `exception_cleanup`.
pub const UNWIND_CLEANUP: usize = 1;
/// [`UnwindArea`] word: the unwinder's first private word.
pub const UNWIND_PRIVATE1: usize = 2;
/// [`UnwindArea`] word: the unwinder's second private word.
pub const UNWIND_PRIVATE2: usize = 3;
/// [`UnwindArea`] word: the canonical frame address of the frame the stop function last passed.
pub const UNWIND_LAST_CFA: usize = 4;

/// Descriptor flag: the runtime created this thread (it can be joined and its stack freed).
pub const DESC_CREATED: u32 = 1;
/// Descriptor flag: adopted for a thread the host C library created (D-22.10).
pub const DESC_ADOPTED: u32 = 2;
/// Descriptor flag: the stack was the caller's (`pthread_attr_setstack`).
pub const DESC_USER_STACK: u32 = 4;
/// Descriptor flag: the thread is a C11 thread (`thrd_create`: an `int` result).
pub const DESC_C11: u32 = 8;
/// Descriptor flag: the rseq area is registered with the kernel.
pub const DESC_RSEQ: u32 = 16;
/// Descriptor flag: the thread has exited (its exit sequence ran).
pub const DESC_EXITED: u32 = 32;
/// Descriptor flag: created with explicit scheduling (`PTHREAD_EXPLICIT_SCHED`): the thread
/// applies `sched_policy` and `sched_prio` itself before its start routine.
pub const DESC_SCHED_EXPLICIT: u32 = 64;
/// Descriptor flag: `sched_policy` holds the thread's policy as libniji set or learned it.
pub const DESC_POLICY_KNOWN: u32 = 128;
/// Descriptor flag: `sched_prio` holds the thread's priority as libniji set or learned it.
pub const DESC_PRIO_KNOWN: u32 = 256;

// ------------------------------------------------------------------------------ the debugger's view

/// [`Debug::magic`]: the bytes `nijitdb1` read as a little-endian word.
pub const DEBUG_MAGIC: u64 = u64::from_le_bytes(*b"nijitdb1");
/// [`Debug::version`]: bumped when a word's meaning changes (new words go at the end, with
/// [`Debug::words`] saying how many there are). Words are `u64` or `usize`: one 64-bit word each.
pub const DEBUG_VERSION: u64 = 1;
/// The dtv words before the first module slot (generation, slot count): the loader's layout
/// (`niji_ld::tls::DTV_HEADER`; the boundary checks the two agree).
pub const DEBUG_DTV_HEADER: u64 = 2;
/// Byte offset of the 32-bit TLS module ID inside `ld.so`'s `link_map` / `Node` (immediately
/// after the five-word public `struct link_map` prefix).
pub const DEBUG_LM_MODID: usize = 40;

/// The thread-list descriptor a debugger's `libthread_db.so.1` reads through its memory
/// callbacks (spec §22.10, D-22.17): `libc` exports one, named
/// `__niji_thread_db`, so the library finds libniji's own thread list and layout without
/// any private symbol of another C library. Every word is 64 bits, in this order; the C reader
/// (`crates/libc-so/placeholders/libthread_db.c`) indexes the same words.
#[repr(C)]
pub struct Debug<'a> {
    /// [`DEBUG_MAGIC`].
    pub magic: u64,
    /// [`DEBUG_VERSION`].
    pub version: u64,
    /// The number of words in the descriptor.
    pub words: usize,
    /// The thread list's head: the newest listed descriptor's address (0: none).
    pub list: &'a AtomicUsize,
    /// The number of threads running.
    pub live: &'a AtomicUsize,
    /// The executable's TLS segment as the startup recorded it: address, file size, memory size,
    /// alignment (memory size 0: none, or the loader's dtv describes the blocks).
    pub tls_image: &'a [AtomicUsize; 4],
    /// The kernel thread ID's offset in the thread block (32 bits).
    pub tb_tid: usize,
    /// The dtv pointer's offset in the thread block (0 in the word: no dtv).
    pub tb_dtv: usize,
    /// The next-descriptor link's offset in a descriptor.
    pub desc_next: usize,
    /// The thread pointer's offset in a descriptor (`pthread_t`).
    pub desc_tp: usize,
    /// The flag word's offset in a descriptor (32 bits).
    pub desc_flags: usize,
    /// The start routine's offset in a descriptor.
    pub desc_start: usize,
    /// The stack's lowest address's offset in a descriptor.
    pub desc_stack_lo: usize,
    /// Byte displacement of `stack_size` inside `Thread` for `libthread_db`.
    pub desc_stack_size: usize,
    /// The scheduling priority's offset in a descriptor (32 bits).
    pub desc_prio: usize,
    /// The flag meaning the thread has exited ([`DESC_EXITED`]).
    pub exited_flag: u64,
    /// [`DEBUG_DTV_HEADER`].
    pub dtv_header: u64,
    /// Byte offset of the 32-bit TLS module ID in `ld.so`'s `link_map` ([`DEBUG_LM_MODID`]).
    pub lm_tls_modid: usize,
    /// The descriptor's own address: relocated identically to `list`, `live`, and `tls_image`, so
    /// `libthread_db.so.1` recovers the load bias (`at - self_addr`) when read before `ld.so`
    /// applies relocations (0 once relocated).
    pub self_addr: &'a Debug<'a>,
}

/// [`DESC_EXITED`] widened to the descriptor's 64-bit word (`From` is not callable in a const fn).
const DEBUG_EXITED: u64 = {
    let [a, b, c, d] = DESC_EXITED.to_le_bytes();
    u64::from_le_bytes([a, b, c, d, 0, 0, 0, 0])
};

/// The number of 64-bit words in [`Debug`].
pub const DEBUG_WORDS: usize = size_of::<Debug<'static>>() / 8;
const _: () = assert!(size_of::<Debug<'static>>() == 19 * 8 && size_of::<&AtomicUsize>() == 8);

impl<'a> Debug<'a> {
    /// The descriptor of this build's layout over the given process-wide words.
    pub const fn new(
        list: &'a AtomicUsize,
        live: &'a AtomicUsize,
        tls_image: &'a [AtomicUsize; 4],
        self_addr: &'a Debug<'a>,
    ) -> Debug<'a> {
        use core::mem::offset_of;
        use crate::tls::ThreadBlock;
        Debug {
            magic: DEBUG_MAGIC,
            version: DEBUG_VERSION,
            words: DEBUG_WORDS,
            list,
            live,
            tls_image,
            tb_tid: offset_of!(ThreadBlock, tid),
            tb_dtv: offset_of!(ThreadBlock, dtv),
            desc_next: offset_of!(Thread, next),
            desc_tp: offset_of!(Thread, tp),
            desc_flags: offset_of!(Thread, flags),
            desc_start: offset_of!(Thread, start),
            desc_stack_lo: offset_of!(Thread, stack_lo),
            desc_stack_size: offset_of!(Thread, stack_size),
            desc_prio: offset_of!(Thread, sched_prio),
            exited_flag: DEBUG_EXITED,
            dtv_header: DEBUG_DTV_HEADER,
            lm_tls_modid: DEBUG_LM_MODID,
            self_addr,
        }
    }
}

/// Byte footprint of a per-thread `Thread` control block.
pub const DESC_SIZE: usize = size_of::<Thread>();
/// `__rseq_size`: the registered size (the original 32-byte area).
pub const RSEQ_SIZE: u32 = 32;
/// Byte displacement of the kernel restartable-sequence struct in `Thread`.
pub const RSEQ_IN_DESC: usize = core::mem::offset_of!(Thread, rseq);

// The direct cancellation points (csys/src/machine/points.S) read the word at this offset from
// the descriptor.
const _: () = assert!(core::mem::offset_of!(Thread, cancel) == 32);
/// The robust head's offset of the futex word from a list entry: `__lock` (0) minus
/// `__list.__next` (32) in `pthread_mutex_t`.
pub const ROBUST_FUTEX_OFFSET: isize = -32;

const _: () = assert!(KEYS > 1024, "keys beyond PTHREAD_KEYS_MAX are allowed (D-22.5)");
const _: () = assert!(DESC_SIZE <= 512 && DESC_SIZE.is_multiple_of(64) && RSEQ_IN_DESC.is_multiple_of(32));

impl Thread {
    /// Prepare a fresh (zeroed) descriptor at `addr`: the robust list empty (its head points to
    /// itself) and the futex offset set.
    pub fn init_robust(&self, addr: usize) {
        self.robust[0].store(addr, Relaxed);
        self.robust[1].store(usize::from_ne_bytes(ROBUST_FUTEX_OFFSET.to_ne_bytes()), Relaxed);
        self.robust[2].store(0, Relaxed);
    }

    /// True if flag `f` is set.
    pub fn has(&self, f: u32) -> bool {
        self.flags.load(Acquire) & f != 0
    }

    /// Take the reclaim token: true for exactly one caller.
    pub fn take_reclaim(&self) -> bool {
        self.reclaim.compare_exchange(0, 1, AcqRel, Acquire).is_ok()
    }
}

// ------------------------------------------------------------------------------ layout

/// Where a new thread's parts go inside its mapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Bytes to map (a multiple of the page size).
    pub len: usize,
    /// The guard: bytes from the mapping's base (made inaccessible).
    pub guard: usize,
    /// The thread pointer, as an offset from the base.
    pub tp: usize,
    /// The TLS block's start, as an offset (it ends at `tp`).
    pub tls: usize,
    /// The descriptor's offset.
    pub desc: usize,
    /// The key area's offset.
    pub keys: usize,
    /// The initial stack pointer's offset: 16-aligned, below the TLS block.
    pub sp: usize,
    /// The stack `pthread_getattr_np` reports (D-22.32): its lowest byte, as an offset, and its
    /// size. It ends where the stack ends (the page-rounded stack above the guard, `sp + 16`), so
    /// it never holds the guard or the TLS block; its size is the requested one rounded down to
    /// the TLS block's alignment (at least 64).
    pub stack_lo: usize,
    /// See [`Layout::stack_lo`].
    pub stack_size: usize,
}

impl Layout {
    /// A mapping with `requested` usable stack bytes above a `guard`-byte guard (both rounded up
    /// to pages), then TLS for `image`, the thread block, the descriptor and the key area.
    /// `None` on overflow or an invalid TLS segment.
    pub fn new(requested: usize, guard: usize, image: Option<&TlsImage>) -> Option<Layout> {
        let guard = guard.checked_next_multiple_of(PAGE)?;
        let stack = requested.max(PAGE).checked_next_multiple_of(PAGE)?;
        let (tls_size, align) = match image {
            Some(t) if t.align.max(1).is_power_of_two() && t.filesz <= t.memsz => (t.block_size()?, t.align.max(64)),
            Some(_) => return None,
            None => (0, 64),
        };
        // The thread pointer: above the stack and the TLS block, aligned for both.
        let tp = guard.checked_add(stack)?.checked_add(tls_size)?.checked_next_multiple_of(align)?;
        let desc = tp.checked_add(BLOCK_SIZE)?.checked_next_multiple_of(64)?;
        let keys = desc.checked_add(DESC_SIZE)?.checked_next_multiple_of(64)?;
        let len = keys.checked_add(KEY_AREA)?.checked_add(SLOT_AREA)?.checked_next_multiple_of(PAGE)?;
        let tls = tp.checked_sub(tls_size)?;
        // The stack is the page-rounded size above the guard; the TLS block starts at or above
        // its end (its alignment may leave a gap, which no part uses). The two start words are
        // the stack's top 16 bytes.
        let top = guard.checked_add(stack)?;
        let sp = top.checked_sub(16)?;
        // The reported size (D-22.32): the requested size rounded down to `align`, never more
        // than the stack; 0 (no size requested) reports the whole stack.
        let stack_size = match requested & align.wrapping_neg() {
            0 => stack,
            s => s.min(stack),
        };
        Some(Layout { len, guard, tp, tls, desc, keys, sp, stack_lo: top.checked_sub(stack_size)?, stack_size })
    }

    /// The parts for a caller-supplied stack `[lo, lo + size)`: TLS, block, descriptor and keys
    /// come from a separate mapping (offsets as for [`Layout::new`] with a minimal stack and no
    /// guard). Also returns the stack pointer: the stack's top, 16-aligned, less the two start
    /// words.
    pub fn for_user_stack(lo: usize, size: usize, image: Option<&TlsImage>) -> Option<(Layout, usize)> {
        let l = Layout::new(0, 0, image)?;
        let top = lo.checked_add(size)? & !15;
        Some((l, top.checked_sub(16)?))
    }
}

// ------------------------------------------------------------------------------ keys

/// The process-wide key table (§22.6): per key a sequence number (odd while the key exists)
/// and a destructor. Deleting a key makes the number even, so values set under the old key are
/// ignored if the slot is reused (each thread's entry records the number it was set under).
pub struct KeyTable {
    seq: [AtomicU32; KEYS],
    dtor: [AtomicUsize; KEYS],
    /// One past the highest slot a `create` ever tried to claim (never lower than one past the
    /// highest slot whose number is not 0): the exit-time scan's bound, read in O(1) instead of
    /// a scan of all `KEYS` numbers on every thread exit.
    hi: AtomicUsize,
}

impl Default for KeyTable {
    fn default() -> KeyTable {
        KeyTable::new()
    }
}

impl KeyTable {
    /// No keys (all zero).
    pub const fn new() -> KeyTable {
        KeyTable { seq: [const { AtomicU32::new(0) }; KEYS], dtor: [const { AtomicUsize::new(0) }; KEYS], hi: AtomicUsize::new(0) }
    }

    /// `pthread_key_create`: a free key with destructor `dtor` (0 for none), or `None` when all
    /// are in use (`EAGAIN`).
    pub fn create(&self, dtor: usize) -> Option<usize> {
        for (k, (s, d)) in self.seq.iter().zip(&self.dtor).enumerate() {
            let v = s.load(Relaxed);
            if v % 2 == 0 {
                // The bound first: whoever sees the slot live (its number, released by the
                // exchange) also sees a bound that covers it.
                self.hi.fetch_max(k + 1, AcqRel);
                if s.compare_exchange(v, v.wrapping_add(1), AcqRel, Relaxed).is_ok() {
                    d.store(dtor, Release);
                    return Some(k);
                }
            }
        }
        None
    }

    /// `pthread_key_delete`: false if `k` is not a live key (`EINVAL`).
    pub fn delete(&self, k: usize) -> bool {
        let Some(s) = self.seq.get(k) else { return false };
        let v = s.load(Acquire);
        v % 2 == 1 && s.compare_exchange(v, v.wrapping_add(1), AcqRel, Relaxed).is_ok()
    }

    /// The live key `k`'s sequence number, or `None`.
    pub fn live(&self, k: usize) -> Option<u32> {
        self.seq.get(k).map(|s| s.load(Acquire)).filter(|v| v % 2 == 1)
    }

    /// The live key `k`'s destructor (0 for none).
    pub fn dtor(&self, k: usize) -> usize {
        self.dtor.get(k).map_or(0, |d| d.load(Acquire))
    }

    /// One past the highest key ever created (bounds the exit-time scan; at most `KEYS`). A
    /// `create` racing with this call may be counted early, never late for a key the caller
    /// can already see live.
    pub fn span(&self) -> usize {
        self.hi.load(Acquire).min(KEYS)
    }
}

/// A thread's key area: per key the value and the sequence number it was set under.
pub struct Specific<'a> {
    words: &'a [AtomicUsize],
}

impl<'a> Specific<'a> {
    /// The area over `words` (`2 * KEYS` words).
    pub fn new(words: &'a [AtomicUsize]) -> Specific<'a> {
        Specific { words }
    }

    /// `pthread_getspecific`: the value set under the key's current life, else 0.
    pub fn get(&self, table: &KeyTable, k: usize) -> usize {
        match (table.live(k), self.words.get(2 * k), self.words.get(2 * k + 1)) {
            (Some(seq), Some(v), Some(s)) if s.load(Relaxed) == usize::try_from(seq).unwrap_or(0) => v.load(Relaxed),
            _ => 0,
        }
    }

    /// `pthread_setspecific`: false if `k` is not a live key (`EINVAL`).
    pub fn set(&self, table: &KeyTable, k: usize, value: usize) -> bool {
        match (table.live(k), self.words.get(2 * k), self.words.get(2 * k + 1)) {
            (Some(seq), Some(v), Some(s)) => {
                v.store(value, Relaxed);
                s.store(usize::try_from(seq).unwrap_or(0), Relaxed);
                true
            }
            _ => false,
        }
    }

    /// Thread exit (§22.6): up to `DESTRUCTOR_ROUNDS` rounds, each calling `call(dtor, value)`
    /// for every live key whose value is non-NULL and has a destructor, after clearing the
    /// value; stops early when a round finds nothing.
    pub fn run_destructors(&self, table: &KeyTable, mut call: impl FnMut(usize, usize)) {
        for _ in 0..DESTRUCTOR_ROUNDS {
            let mut any = false;
            for k in 0..table.span() {
                let v = self.get(table, k);
                let d = table.dtor(k);
                if v != 0 && d != 0 {
                    let _ = self.set(table, k, 0);
                    any = true;
                    call(d, v);
                }
            }
            if !any {
                return;
            }
        }
    }
}

// ------------------------------------------------------------------------------ attributes

/// A new thread's attributes, decoded from a `pthread_attr_t`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Attr {
    /// Start detached.
    pub detached: bool,
    /// Stack bytes (0: the default).
    pub stack_size: usize,
    /// Guard bytes (`None`: the default).
    pub guard: Option<usize>,
    /// A caller-supplied stack: lowest address and size.
    pub stack: Option<(usize, usize)>,
    /// Explicit scheduling: policy and priority.
    pub sched: Option<(i32, i32)>,
    /// The initial signal mask (`None`: the creator's).
    pub sigmask: Option<u64>,
    /// The CPU affinity: address and size of the caller's mask (`None`: inherit).
    pub affinity: Option<(usize, usize)>,
}


/// `PTHREAD_STACK_MIN` as `sysconf(_SC_THREAD_STACK_MIN)` answers on x86-64 (16 KiB).
pub const STACK_MIN: usize = 16384;

/// The default stack size (§22.2): the `RLIMIT_STACK` soft limit at startup, 2 MiB if that is
/// unlimited (or unknown), at least the minimum.
pub fn default_stack(rlimit_cur: Option<u64>) -> usize {
    const TWO_MIB: usize = 2 << 20;
    match rlimit_cur.and_then(|v| usize::try_from(v).ok()) {
        Some(v) if v < (1 << 40) => v.max(STACK_MIN).next_multiple_of(PAGE),
        _ => TWO_MIB,
    }
}

/// Whether a thread's mapping is marked `MADV_NOHUGEPAGE` (D-22.9), from `uname`'s release
/// (`"5.15.167.4-microsoft-standard-WSL2"`). Before 6.7 the kernel lets a `MAP_STACK` mapping
/// take transparent huge pages, and one that merged with an adjacent mapping can then make
/// that mapping's untouched pages resident; 6.7 made `MAP_STACK` imply `VM_NOHUGEPAGE`. A
/// release that does not parse counts as old.
pub fn stack_needs_nohugepage(release: &[u8]) -> bool {
    fn leading(s: &[u8]) -> Option<u32> {
        let mut digits = s.iter().take_while(|b| b.is_ascii_digit()).peekable();
        digits.peek()?;
        digits.try_fold(0u32, |n, &d| n.checked_mul(10)?.checked_add(char::from(d).to_digit(10)?))
    }
    let mut parts = release.split(|&b| b == b'.');
    match (parts.next().and_then(leading), parts.next().and_then(leading)) {
        (Some(major), Some(minor)) => (major, minor) < (6, 7),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::arithmetic_side_effects, clippy::indexing_slicing)]
    use super::*;

    fn zeroed() -> Thread {
        Thread {
            robust: Default::default(),
            flags: AtomicU32::new(0),
            join: AtomicU32::new(0),
            cancel: AtomicU32::new(0),
            setxid: AtomicU32::new(0),
            start: AtomicUsize::new(0),
            arg: AtomicUsize::new(0),
            result: AtomicUsize::new(0),
            cleanup_jmp: AtomicUsize::new(0),
            cleanup_old: AtomicUsize::new(0),
            joining: AtomicUsize::new(0),
            map_base: AtomicUsize::new(0),
            map_len: AtomicUsize::new(0),
            stack_lo: AtomicUsize::new(0),
            stack_size: AtomicUsize::new(0),
            guard: AtomicUsize::new(0),
            sigmask: AtomicU64::new(0),
            next: AtomicUsize::new(0),
            prev: AtomicUsize::new(0),
            sched_policy: AtomicI32::new(0),
            sched_prio: AtomicI32::new(0),
            keys: AtomicUsize::new(0),
            started: AtomicU32::new(0),
            start_error: AtomicU32::new(0),
            slots: AtomicUsize::new(0),
            affinity: AtomicUsize::new(0),
            affinity_len: AtomicUsize::new(0),
            tp: AtomicUsize::new(0),
            reclaim: AtomicU32::new(0),
            rseq: Rseq::new(),
            unwind: UnwindArea::default(),
        }
    }

    #[test]
    fn the_layout_stacks_guard_stack_tls_block_descriptor_and_keys() {
        let img = TlsImage { addr: 0, filesz: 8, memsz: 200, align: 32 };
        let l = Layout::new(64 << 10, PAGE, Some(&img)).unwrap();
        assert_eq!(l.guard, PAGE);
        assert_eq!(l.tp % 64, 0);
        assert_eq!(l.tp - l.tls, 224, "variant II: round_up(memsz, align) below the thread pointer");
        assert!(l.sp < l.tls && l.sp.is_multiple_of(16) && l.sp + 16 <= l.tls);
        assert_eq!(l.sp + 16, l.guard + (64 << 10), "the stack starts at its page-rounded top");
        assert_eq!((l.stack_lo, l.stack_size), (l.guard, 64 << 10), "a page multiple is reported whole");
        assert!(l.desc >= l.tp + BLOCK_SIZE && l.desc.is_multiple_of(64));
        assert!(l.keys >= l.desc + DESC_SIZE);
        assert!(l.len >= l.keys + KEY_AREA + SLOT_AREA && l.len.is_multiple_of(PAGE));
        let none = Layout::new(0, 0, None).unwrap();
        assert_eq!(none.guard, 0);
        assert!(none.sp > 0 && none.sp % 16 == 0, "a minimum stack of a page");
        assert_eq!(Layout::new(usize::MAX - 10, PAGE, None), None);
        assert_eq!(Layout::new(PAGE, 0, Some(&TlsImage { addr: 0, filesz: 0, memsz: 1, align: 3 })), None);
        let (u, sp) = Layout::for_user_stack(0x10_0000, 0x8008, None).unwrap();
        assert_eq!(sp, 0x10_8000 - 16);
        assert_eq!(u.guard, 0);
    }

    /// §22.2 Contract (`pthread_getattr_np` returns the actual attributes, including the stack
    /// bounds), D-22.32. The sizes are the reference's, probed black-box per case in a fresh
    /// process (static and dynamic agree): (requested, TLS size, TLS alignment, reported).
    #[test]
    fn the_reported_stack_is_the_requested_size_below_the_tls_block() {
        let rows: &[(usize, usize, usize, usize)] = &[
            (8 << 20, 0, 1, 8 << 20),
            (8 << 20, 4, 4, 8 << 20),
            (8 << 20, 100_000, 16, 8 << 20),
            (8 << 20, 8, 4096, 8 << 20),
            (16384, 4, 4, 16384),
            (16447, 4, 4, 16384),
            (16448, 100, 8, 16448),
            (100_000, 0, 1, 99_968),
            (100_000, 4096, 64, 99_968),
            (100_033, 24, 128, 99_968),
            (3_000_000, 24, 128, 2_999_936),
            (100_000, 8, 4096, 98_304),
            (20_479, 8, 4096, 16384),
            (3_000_000, 8, 4096, 2_998_272),
            (1_048_577, 100_000, 16, 1 << 20),
        ];
        for &(requested, size, align, reported) in rows {
            let img = (size > 0).then_some(TlsImage { addr: 0x1000, filesz: 0, memsz: size, align });
            for guard in [0, PAGE, 3 * PAGE] {
                let l = Layout::new(requested, guard, img.as_ref()).unwrap();
                let what = format!("requested {requested}, TLS {size}/{align}, guard {guard}");
                assert_eq!(l.stack_size, reported, "{what}");
                assert!(l.stack_lo >= l.guard, "{what}: the guard is not reported");
                assert_eq!(l.stack_lo + l.stack_size, l.sp + 16, "{what}: the range ends where the stack starts");
                assert!(l.sp + 16 <= l.tls, "{what}: the TLS block is not reported");
            }
        }
        // No size requested (the caller-supplied stack's layout): the whole minimal stack.
        let none = Layout::new(0, 0, None).unwrap();
        assert_eq!((none.stack_lo, none.stack_size), (0, PAGE));
    }

    #[test]
    fn robust_heads_point_to_themselves() {
        let t = zeroed();
        t.init_robust(0x1000);
        assert_eq!(t.robust[0].load(Relaxed), 0x1000);
        assert_eq!(isize::from_ne_bytes(t.robust[1].load(Relaxed).to_ne_bytes()), -32);
        assert_eq!(RSEQ_IN_DESC % 32, 0);
        assert!(t.take_reclaim());
        assert!(!t.take_reclaim(), "one reclaimer");
    }

    #[test]
    fn cancellation_is_due_only_when_requested_enabled_and_not_acting() {
        assert!(cancel_due(CANCEL_REQUESTED));
        assert!(cancel_due(CANCEL_REQUESTED | CANCEL_ASYNC));
        assert!(!cancel_due(CANCEL_REQUESTED | CANCEL_DISABLED));
        assert!(!cancel_due(CANCEL_REQUESTED | CANCEL_ACTING));
        assert!(!cancel_due(0));
        assert_eq!(CANCEL_WINDOW_MASK, 13, "the constant machine/thread_start.S tests");
    }

    #[test]
    fn joins_and_detaches_claim_once() {
        let s = AtomicU32::new(JOINABLE);
        assert!(claim_join(&s));
        assert!(!claim_join(&s), "a second join is refused");
        assert_eq!(detach(&s, false), None, "so is a detach of a joined thread");
        let d = AtomicU32::new(JOINABLE);
        assert_eq!(detach(&d, true), Some(true));
        assert!(!claim_join(&d));
    }

    #[test]
    fn keys_hold_values_per_life_and_run_destructors_in_rounds() {
        let t = KeyTable::new();
        let a = t.create(0x111).unwrap();
        let b = t.create(0).unwrap();
        assert_ne!(a, b);
        let words: Vec<AtomicUsize> = (0..2 * KEYS).map(|_| AtomicUsize::new(0)).collect();
        let sp = Specific::new(&words);
        assert_eq!(sp.get(&t, a), 0, "initially NULL");
        assert!(sp.set(&t, a, 7));
        assert!(sp.set(&t, b, 9));
        assert_eq!((sp.get(&t, a), sp.get(&t, b)), (7, 9));
        assert!(t.delete(b));
        assert!(!t.delete(b), "deleting twice is EINVAL");
        assert_eq!(sp.get(&t, b), 0);
        assert!(!sp.set(&t, b, 1));
        let b2 = t.create(0).unwrap();
        assert_eq!(b2, b, "the slot is reused");
        assert_eq!(sp.get(&t, b2), 0, "a value set under the deleted key is not visible");
        // A destructor that sets the value again runs in further rounds, at most four.
        let mut calls = 0;
        sp.run_destructors(&t, |d, v| {
            assert_eq!((d, v), (0x111, 7));
            calls += 1;
            let _ = sp.set(&t, a, 7);
        });
        assert_eq!(calls, DESTRUCTOR_ROUNDS);
        assert_eq!(sp.get(&t, a), 7, "the last round's value stays");
        let mut more = 0;
        let _ = sp.set(&t, a, 0);
        sp.run_destructors(&t, |_, _| more += 1);
        assert_eq!(more, 0, "NULL values get no call");

    }

    // s22_6_c_2: destructors run at exit for every non-NULL value, the highest key's included,
    // whatever the scan bound (the bound is kept, not scanned for).
    #[test]
    fn the_exit_scan_reaches_the_highest_key_ever_created() {
        let t = KeyTable::new();
        assert_eq!(t.span(), 0, "no key: nothing to scan");
        let keys: Vec<usize> = (0..300).map(|_| t.create(0x222).unwrap()).collect();
        let top = *keys.last().unwrap();
        assert_eq!(t.span(), top + 1);
        for &k in &keys[..keys.len() - 1] {
            assert!(t.delete(k));
        }
        assert_eq!(t.span(), top + 1, "deleting lower keys keeps the bound");
        let words: Vec<AtomicUsize> = (0..2 * KEYS).map(|_| AtomicUsize::new(0)).collect();
        let sp = Specific::new(&words);
        assert!(sp.set(&t, top, 5));
        let mut seen = Vec::new();
        sp.run_destructors(&t, |d, v| seen.push((d, v)));
        assert_eq!(seen, [(0x222, 5)], "the highest key's destructor runs");
        assert!(t.delete(top));
        assert_eq!(t.create(0).unwrap(), 0, "the lowest free slot is taken again");
        assert_eq!(t.span(), top + 1, "the bound never shrinks");
    }

    #[test]
    fn the_default_stack_follows_rlimit_stack() {
        assert_eq!(default_stack(Some(8 << 20)), 8 << 20);
        assert_eq!(default_stack(None), 2 << 20);
        assert_eq!(default_stack(Some(u64::MAX)), 2 << 20, "unlimited");
        assert_eq!(default_stack(Some(100)), STACK_MIN);
    }

    #[test]
    fn stacks_avoid_huge_pages_before_6_7() {
        assert!(stack_needs_nohugepage(b"5.15.167.4-microsoft-standard-WSL2"));
        assert!(stack_needs_nohugepage(b"6.6.30"));
        assert!(!stack_needs_nohugepage(b"6.7.0-rc1"), "6.7 marks MAP_STACK itself");
        assert!(!stack_needs_nohugepage(b"6.12.1-arch1-1"));
        assert!(!stack_needs_nohugepage(b"10.0"));
        assert!(stack_needs_nohugepage(b""), "unknown: old");
        assert!(stack_needs_nohugepage(b"x.y"));
    }

    // no spec clause (libniji internal __niji_thread_db layout, D-22.17): self_addr records the
    // descriptor's own address and DEBUG_WORDS equals its 19-word size.
    #[test]
    fn debug_descriptor_records_its_own_address() {
        static HEAD: AtomicUsize = AtomicUsize::new(0);
        static LIVE: AtomicUsize = AtomicUsize::new(0);
        static TLS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
        static DBG: Debug<'static> = Debug::new(&HEAD, &LIVE, &TLS, &DBG);
        assert_eq!(DBG.words, 19);
        assert_eq!(DEBUG_WORDS, 19);
        assert!(core::ptr::eq(DBG.self_addr, &DBG));
    }
}
