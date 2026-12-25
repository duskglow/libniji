//! The allocator algorithm (spec §3.1; D-3.2, D-3.3, D-3.7, D-3.10–D-3.13). It manages
//! *addresses* of memory obtained through [`Pages`] (backed by `Sys::mmap`, never `brk`) and
//! keeps every piece of its state in atomic words: in this struct, or in metadata pages the
//! boundary views as `&[AtomicU64]`. It never reads or writes the blocks it hands out;
//! zero-filling and copying are callbacks the boundary supplies.
//!
//! **Shards (D-3.10).** The heap is split into [`SHARDS`] shards, one per NUMA node. Each has
//! its own lock, its free slabs, its current segment and its pool of parked caches, on its own
//! cache lines. A shard's segments are mapped with its node preferred.
//!
//! **Small blocks** (up to [`MAX_SMALL`] bytes) come from 256 KiB slabs, each serving one of
//! 56 size classes, inside 16 MiB segments aligned to 16 MiB. A segment starts with a header
//! (its shard) and the slab records; the slabs follow. There is no per-block header (D-3.3).
//! `free` finds the segment from the address through a lock-free, insert-only registry
//! (segments are never unmapped, only their pages discarded), the slab by offset, and the block
//! by its bit.
//!
//! **Caches (D-3.11).** Every thread allocates through its *cache*, found through
//! [`Pages::cache_slot`] (the thread block's word 0x90). A cache owns slabs: per class a
//! current slab and a list of partial ones. The owner allocates and frees in its own slabs
//! with `Relaxed` loads and stores of words only it writes (the *local* bitmap, the use count,
//! the lists): no lock and no atomic read-modify-write. Any other thread frees into a slab it
//! does not own through the slab's *remote* bitmap and remote word, and the free that finds
//! the slab not queued pushes it onto the owner's pending list, which the owner takes whole.
//! The owner collects pending slabs when its current slab runs out. A slab emptied while not
//! current goes back to its shard. Caches are never unmapped: a thread's cache is parked in
//! its shard's pool when the thread exits and taken over whole by a later thread, so a cache
//! identifier always names a live cache.
//!
//! **Large blocks** get a mapping each, recorded in an open-addressing table. Lookup is
//! lock-free (insert-only probing: a live block's probe chain never holds an empty slot);
//! inserting and removing take the large lock, and the `mmap`/`munmap` calls happen outside it.
//! A freed large block is kept in its thread's cache (D-3.13), marked cached in the table,
//! within a process-wide bound and until it goes unused for a while (`large`).
//!
//! **Secure blocks** ([`Heap::alloc_secure`], D-X.11) are large blocks marked secure in the
//! large table: each has a mapping of its own, whatever its size. Releasing one (by
//! [`Heap::free`], or by [`Heap::resize`] moving it) zeroes its whole mapping through
//! [`Pages::wipe`] while the releasing call alone owns it, and then unmaps it: a secure block
//! is never kept in a cache, never handed to another block, never moved by `remap`, so no other
//! path (thread exit, `trim`, a `fork` child's parking) ever holds its memory. Small blocks are
//! never secure, so their paths carry no test at all.
//!
//! Lock order: a shard's lock, then the segment-registry lock (`grow`). The large-block lock
//! is never held together with another.

#![allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)] // bounded index arithmetic on fixed tables

use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering, Ordering::{AcqRel, Acquire, Relaxed, Release}};

use niji_kernel::sys::Sys;

use crate::sync::RawMutex;
use crate::thread::mode::{self, Mode, Shared};
use crate::cap::Alloc;

mod large;
pub use large::LARGE_AGE;

/// Memory for the heap: page-granular mappings, never `brk` (D-3.7), and the calling thread's
/// identity as the heap needs it.
pub trait Pages {
    /// A new zero-filled mapping of `len` bytes at an address that is a multiple of `align` (a
    /// power of two, at least [`PAGE`]), its pages preferably on NUMA node `node` (`None`: the
    /// kernel's default policy, first touch). `None` without memory.
    fn map(&self, len: usize, align: usize, node: Option<u32>) -> Option<usize>;
    /// Unmap a whole mapping returned by [`Pages::map`] or [`Pages::remap`].
    fn unmap(&self, addr: usize, len: usize);
    /// Give the pages of `[addr, addr + len)` (inside one mapping) back to the kernel; they read
    /// as zero afterwards.
    fn discard(&self, addr: usize, len: usize);
    /// Resize a whole mapping, possibly moving it; `None` if it cannot (the mapping is then
    /// unchanged). The node preference moves with it.
    fn remap(&self, addr: usize, old_len: usize, new_len: usize) -> Option<usize>;
    /// A new zero-filled mapping of `head + len` bytes whose address plus `head` is a multiple
    /// of `align`, placed where the `room` bytes from that aligned address (`room >= len`) were
    /// free when it was made, so that [`Pages::grow`] can usually extend it in place up to
    /// `room`. Returns the aligned address (the mapping starts `head` bytes before it). A
    /// segment is mapped only as far as it is used.
    fn map_room(&self, head: usize, len: usize, room: usize, align: usize, node: Option<u32>) -> Option<usize>;
    /// Map `[addr, addr + len)`, just past the end of a mapping the heap made, without replacing
    /// any mapping: false (nothing mapped) when any part of the range is taken.
    fn grow(&self, addr: usize, len: usize, node: Option<u32>) -> bool;
    /// Zero `[addr, addr + len)`, the whole mapping of a secure block being released, so that
    /// the stores cannot be elided (D-X.11: the boundary passes the bytes through the
    /// explicit-zeroing barrier). The mapping is still in place and owned by the releasing
    /// call alone; it is unmapped right after. Required: a memory source that cannot zero must
    /// say so here, not by default.
    fn wipe(&self, addr: usize, len: usize);
    /// Keep the pages of `[addr, addr + len)` (a new secure block's mapping) out of core dumps
    /// (`MADV_DONTDUMP`); best effort, nothing changes if the kernel refuses.
    fn exclude_from_dumps(&self, _addr: usize, _len: usize) {}
    /// Keep transparent huge pages out of `[addr, addr + len)` (`MADV_NOHUGEPAGE`): a whole
    /// mapping the heap has just made for a segment, or the part a segment just grew by
    /// (D-3.36: slab ranges are touched a page at a time, so a huge page there is mostly
    /// zeros). Advice, best effort: a kernel without transparent huge pages refuses it and
    /// nothing changes. Required, so a wrapping source cannot drop it silently.
    fn no_huge(&self, addr: usize, len: usize);
    /// The metadata words at `addr` (inside a mapping the heap made and never hands out).
    fn words(&self, addr: usize, n: usize) -> &[AtomicU64];
    /// The shard serving the calling thread: its NUMA node when that is known cheaply (D-3.12).
    /// Asked only on slow paths (a cache or a slab is being chosen), and only when
    /// [`Pages::allowed_nodes`] reported more than one node (D-3.20).
    fn shard(&self) -> usize {
        0
    }
    /// The memory source the heap's slow paths take (`alloc_slow`, `free_slow`, `resize_slow`).
    /// A source whose fast-path reads skip a test the general paths keep names the general source
    /// here, so each slow path exists once in the products (D-X.60); otherwise `Self`.
    type General: Pages;
    /// The [`Self::General`] source.
    fn general(&self) -> &Self::General;
    /// How many NUMA nodes the process may allocate on (`get_mempolicy(MPOL_F_MEMS_ALLOWED)`);
    /// 1 when that cannot be asked. The heap asks only whether it is above 1, so a source may
    /// stop counting at 2. Asked once per heap, on its first slow path (D-3.20), by
    /// whichever source that path took: a source that wraps another (an `OwnPages`-style fast
    /// source) must pass the question on, or that one answer would turn NUMA placement off for
    /// the whole process. Required, so a wrapper cannot inherit a silent 1.
    fn allowed_nodes(&self) -> usize;
    /// The calling thread's cache word (the address of its cache, 0 for none yet). Each
    /// thread has its own; the heap is the only writer. `None`: the thread has no word of its
    /// own (D-X.60: a thread another library made whose words could not be placed), so it runs
    /// with no cache: a cache is never shared by two threads.
    fn cache_slot(&self) -> Option<&AtomicUsize>;
    /// `cache_slot()`'s value, 0 for none: the fast paths' read of the cache word. An
    /// implementation may read it more directly (the boundary uses one thread-pointer-relative
    /// load).
    #[inline(always)]
    fn cache_word(&self) -> usize {
        self.cache_slot().map_or(0, |s| s.load(Relaxed))
    }
    /// The process's address-space limit in bytes (`RLIMIT_AS`), `None` for none. Asked once,
    /// before the heap's first reservation: its registries are sized to fit (T14).
    fn address_limit(&self) -> Option<usize> {
        None
    }
    /// Called by the heap at `at`, an interleaving point of a cross-thread protocol, so that
    /// a test can run another "thread's" heap calls there and force the interleaving
    /// deterministically. The boundary keeps this no-op default (inlined away).
    #[inline(always)]
    fn race_point(&self, _at: RacePoint) {}
}

/// Interleaving points of the heap's cross-thread protocols ([`Pages::race_point`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RacePoint {
    /// A remote free has pinned its slab (in-flight count raised) and not yet set its remote bit.
    RemotePinned,
    /// A remote free has found its block's local bit set and not yet pinned its slab.
    RemoteChecked,
    /// A parking cache has cooled its slabs and is not yet in its shard's pool.
    Parking,
    /// A trim has taken a shard's pool out and not yet put its caches back.
    PoolDetached,
    /// A lock-free segment lookup has loaded the generation count and not yet read the capacity.
    FindSeg,
}

/// The fundamental alignment (`alignof(max_align_t)`).
pub const ALIGN: usize = 16;
/// The page size.
pub const PAGE: usize = 4096;
/// The largest size served from slabs.
pub const MAX_SMALL: usize = 65536;
/// Largest request (2.29+: requests above `PTRDIFF_MAX` fail).
pub const MAX_REQUEST: usize = isize::MAX.unsigned_abs();
/// Shards: one per NUMA node; node `n` uses shard `n % SHARDS`.
pub const SHARDS: usize = 64;
/// Segment size and alignment.
pub const SEG: usize = 1 << SEG_SHIFT;
/// Segments the registry can hold at most: 16 TiB of small-block memory (fewer under an
/// address-space limit, [`Pages::address_limit`]).
pub const MAX_SEGS: usize = 1 << 20;
/// Large-block table slots of generation 0 at most (the table grows by generations, T14).
pub const LARGE_CAP: usize = 1 << 20;
/// Caches (threads alive at once, plus parked caches) the heap can hold.
pub const MAX_CACHES: usize = 1 << 20;
/// Large blocks a thread keeps for reuse (D-3.13).
pub const LARGE_KEEP: usize = 4;
/// Bytes of large blocks a thread keeps for reuse (D-3.13).
pub const LARGE_KEEP_BYTES: usize = 64 << 20;
/// Bytes of large blocks the process keeps for reuse (D-3.13): this, or a quarter of it per live
/// thread, whichever is more. [`Heap::set_keep_large`] changes it (the tunable
/// `niji.malloc.keep_large_bytes`).
pub const KEEP_LARGE_BYTES: usize = 16 << 20;
/// The most [`Heap::set_keep_large`] accepts.
pub const KEEP_LARGE_MAX: usize = 1 << 40;
/// Bytes of an exiting thread's kept large blocks handed over to the next large allocation of
/// any thread (D-3.13), within the bound above. [`Heap::set_handover_large`] changes it (the
/// tunable `niji.malloc.handover_large_bytes`, at most [`KEEP_LARGE_MAX`]).
pub const HANDOVER_LARGE_BYTES: usize = 2 << 20;
/// Blocks the hand-over pool holds at most.
const HANDOVER_SLOTS: usize = 4;
/// Empty slabs a shard keeps resident (D-3.33): past this many, releasing a slab gives the
/// pages of the oldest resident one back to the kernel. [`Heap::set_keep_empty`] changes it
/// (the tunable `niji.malloc.keep_empty_slabs`).
pub const KEEP_EMPTY: usize = 4;
/// The most [`Heap::set_keep_empty`] accepts: the walk to the slab to discard is this long at
/// most (64 MiB of empty slabs per shard).
pub const KEEP_EMPTY_MAX: usize = 256;

const SEG_SHIFT: u32 = 24;
const SLAB_SHIFT: u32 = 18;
const SLAB: usize = 1 << SLAB_SHIFT;
const SLAB64: u64 = 1 << SLAB_SHIFT;
const BITMAP_WORDS: usize = SLAB / ALIGN / 64;
// Slab head (one cache line per slab): word 0 class + 1 (bits 0..8), home shard (8..24),
// shard-list link (32..64, slab id + 1); word 1 the owner cache (0: its shard holds it); word 2
// blocks in use (owning thread only; kept for slabs that are not current, since a current slab's bitmap
// says it already); word 3 the remote word (bits 0..63 remote frees in flight, bit 63 QUEUED: the
// slab is on its owner's pending list or about to be; non-zero pins the slab); word 4 the pending-list link (slab id + 1); word 5
// the owner's partial-list links (next 0..31, prev 31..62, listed 63); word 6 the descriptor (0
// while no cache owns the slab): class + 1 (bits 0..8), the class's division magic (8..45), its
// size (45..62). `free` learns all three from one load. Word 7 (R_BITS) the slab's bitmap slot
// (D-3.32; 0 before its first adoption): bits 0..32 the local bitmap's offset from the segment
// base, bits 32..40 the slot's length in [`UNIT`]s. Written only while no cache owns the slab,
// under its home shard's lock (`place_bits`), before the descriptor; read after it. Bits 40..64
// the slab's touched frontier ([`FRONT_SHIFT`]), which steers allocation only: written by the
// slab's owner (the slot bits unchanged) and by `place_bits` and `malloc_trim` under the home
// shard's lock while no cache owns it, so its writers never overlap; every reader of the slot
// masks it out (`bits_off`, `slot_len`).
const R_HEAD: usize = 0;
const R_OWNER: usize = 1;
const R_USED: usize = 2;
const R_REMOTE: usize = 3;
const R_PENDING: usize = 4;
const R_LINKS: usize = 5;
const R_DESC: usize = 6;
const R_BITS: usize = 7;
/// R_BITS bits 40..64: the slab's touched frontier (D-3.31), the bytes
/// from the slab's base that its owners have opened to allocation since its pages were last
/// discarded (0 for a slab never used). Blocks below it have been written, so their pages are
/// resident; blocks above it are not searched (the current slab's `K_END` stops at it) until
/// [`Heap::refill`] opens them. No check of a pointer reads it.
const FRONT_SHIFT: u32 = 40;
const _: () = assert!(SLAB < 1 << (64 - FRONT_SHIFT));
const HEAD_WORDS: usize = 8;
/// R_REMOTE bit 63: the slab is queued for its owner's collection (D-3.15 amendment).
const QUEUED: u64 = 1 << 63;
const SLABS: usize = 63;
/// Slabs mapped with a new segment: a segment's 16 MiB window is mapped
/// only as far as its shard hands slabs out, growing in place by doubling ([`Pages::grow`]);
/// a window whose next part is taken simply ends there. Mapping whole windows cost every
/// process 16 MiB of address space at its first `malloc` and 16 MiB per segment after it.
/// 16 slabs (4 MiB, address space only: untouched until used) because the start-up probes of
/// `page_faults.c` use up to 16 classes: with 2 the locale, tool, strings, mktime, localtime
/// and rebind modes grew 1 to 3 times (one `mmap` each, strace on the Zen 1 build host), so the
/// growth joined the start-up trace and its text; with 16 no start-up mode grows.
const SEG_FIRST: usize = 16;
/// The bytes the first reservation's segment maps: its metadata and [`SEG_FIRST`] slabs.
const SEG_MIN: usize = META + SEG_FIRST * SLAB;
/// Slabs a segment grows by at most (2 MiB), and the slabs every later segment maps first:
/// a second node's segment, or a node's next one once its current one
/// is spent, then grows by the same step as the first node's segment would have. Start-up
/// (the [`SEG_FIRST`] reason) runs in the first reservation's segment only.
const SEG_STEP: usize = 8;
/// Generation 0 of the large-block table at most: 256 slots, one page (later generations
/// double, T14). Was the maximum, 16 MiB of address space at the first large block.
const FIRST_LARGE: usize = 256;
// Segment metadata, dense (D-3.15): line 0 the shard + 1 (word 0); line 1 + i slab i's head; from
// LOCALS the local bitmap region, then the remote one (REMOTE_OFF after it: a slab's remote
// bitmap sits at its local one's offset there); slab data from META. Each region is 63 chunks of
// 2 KiB (the bitmap of a 16-byte class). A slab's bitmap is a slot sized by its class's need
// (D-3.32): a power of two of 64-byte units, 64 B (512 blocks) to 2 KiB, aligned to its length,
// so it never crosses a chunk; slots are handed out upward from the region's start, so the
// couple of dozen slabs of a short program share two or three bitmap pages (a fixed 2 KiB per
// slab put two slabs on each page, whatever their class needed). The heads of all slabs share
// one page and a bitmap is written only as far as its class uses it. The bitmaps stay out of
// band: an overflow of a block never reaches them.
// Line 0 word 1 (SEG_REMOTE): non-zero once any block of the segment was freed remotely, set
// before the remote bit. While it reads zero every remote bitmap of the segment is all zero, so
// the double-free and liveness checks skip the remote word: a process that never frees across
// threads never reads (and faults in) the remote bitmap pages.
const SEG_REMOTE: usize = 8;
/// Line 0 word 2: the bitmap units handed out upward from the region's start (`place_bits`);
/// no slot reaches past it.
const SEG_BITS_TOP: usize = 16;
/// A bitmap slot's granule: one cache line, eight words, 512 blocks.
const UNIT: usize = 64;
/// Units per chunk: the longest slot (a 16-byte class's 2 KiB bitmap).
const CHUNK_UNITS: usize = BITMAP_BYTES / UNIT;
const HEADS: usize = 64;
const LOCALS: usize = PAGE;
const BITMAP_BYTES: usize = BITMAP_WORDS * 8;
const REMOTE_OFF: usize = SLABS * BITMAP_BYTES;
const META: usize = LOCALS + 2 * REMOTE_OFF;
const _: () = assert!(HEADS + SLABS * HEAD_WORDS * 8 <= LOCALS && META.is_multiple_of(PAGE));
const _: () = assert!(META == SLAB && META + SLABS * SLAB <= SEG);
const _: () = assert!(CHUNK_UNITS.is_power_of_two() && CHUNK_UNITS <= 32 && BITMAP_BYTES.is_multiple_of(UNIT));
const IDX_BITS: u32 = 21;
const IDX_MASK: u64 = (1 << IDX_BITS) - 1;
const _: () = assert!(MAX_SEGS.is_power_of_two() && MAX_SEGS < (1 << IDX_BITS) && LARGE_CAP.is_power_of_two() && MAX_CACHES.is_power_of_two());
const TOMBSTONE: u64 = 1;
/// Generations a registry can grow by (T14): generation 0 holds the capacity chosen at the first
/// reservation, generation g ≥ 1 twice the one before it; never moved, never unmapped.
const GENS: usize = 24;

/// The generation and offset of entry `i` of an index registry whose generation 0 holds `c0`
/// entries and generation `g >= 1` holds `c1 << (g - 1)` entries.
fn gen_of_with(i: usize, c0: usize, c1: usize) -> (usize, usize) {
    if i < c0 {
        return (0, i);
    }
    let q = (i - c0) / c1 + 1;
    let g = usize::try_from(usize::BITS - 1 - q.leading_zeros()).unwrap_or(0) + 1;
    if g >= GENS {
        return (GENS, 0);
    }
    let start = c0 + c1 * ((1usize << (g - 1)) - 1);
    (g, i - start)
}

/// The entries of generation `g` of an index registry whose generation 0 holds `c0` entries and
/// generation `g >= 1` holds `c1 << (g - 1)` entries.
fn gen_len_with(g: usize, c0: usize, c1: usize) -> usize {
    if g == 0 { c0 } else { c1 << (g - 1) }
}
/// Length-word flag: the large block sits in a thread's cache (D-3.13).
const CACHED: u64 = 1 << 63;
/// Length-word flag: the large block is secure (D-X.11): wiped and unmapped when released,
/// never cached or remapped. Lengths stay below `2^47`, so the bit is free.
const SECURE: u64 = 1 << 62;
/// The length in a length word.
fn len_of(lw: u64) -> usize {
    uz(lw & !(CACHED | SECURE))
}
const LINK_MASK: u64 = (1 << 31) - 1;
const LISTED: u64 = 1 << 63;
/// Partial-list head flag: a class one or two above has gone from no partial slab to one since
/// this class last found none to spill into (D-3.34). Cleared lazily by [`Heap::alloc_small_failed`].
const SPILL_HINT: u64 = 1 << 63;

// Cache words: identifier, pending-list head (slab id + 1), the remote flag, home shard, pool link (cache identifier), kept
// large blocks and the large-operation clock (`large`), parked flag; then per class eight words (current
// slab id + 1, its record address, its first block address, the bitmap word to take from,
// the partial-list head with the spill hint, the bitmap groups that may have a free block, the bitmap length, one
// unused), then the
// large-block entries (address, length), then the slab hints.
const C_ID: usize = 0;
const C_PENDING: usize = 1;
/// Non-zero once a block of a slab this cache owns may have been freed remotely (D-3.16): set
/// by `free_remote` for the slab's owner after the remote counter pins the slab and before the
/// remote bit, and by `adopt` when the slab's segment has had a remote free. Never cleared.
/// While it reads zero no slab of the cache has a remote bit, so the free fast paths skip the
/// remote check with one compare against the cache.
const C_REMOTE: usize = 2;
const C_SHARD: usize = 3;
const C_POOL: usize = 4;
const C_LARGE_N: usize = 5;
const C_PARKED: usize = 6;
/// [`C_PARKED`] values: parked, and parked keeping warm empty slabs (D-3.33).
const PARKED: u64 = 1;
const PARKED_WARM: u64 = 2;
/// The segment of the cache's latest slab: base | (registry index + 1). A free into it skips
/// the registry lookup.
const C_SEG: usize = 7;
const C_CLASS: usize = 8;
const K_CUR: usize = 0;
const K_REC: usize = 1;
const K_BASE: usize = 2;
const K_HINT: usize = 3;
const K_PARTIAL: usize = 4;
/// The groups of the current slab's bitmap that may have a free block (D-3.16): bit
/// `g` covers words `4g..4g+4`; a clear bit means every word of its group is full. `K_HINT` is
/// where the fast path takes from (the word of the latest free, or of the latest search); when
/// that word is full, both paths take the lowest free block of the lowest set group.
const K_FREE: usize = 5;
/// Low 16 bits of `R_USED`: live block count (at most `SLAB / ALIGN` = 16384).
/// Upper 32 bits hold the slab's `K_FREE` group mask (1:1 for classes 1..; adjacent pairs
/// folded for class 0).
const USED_MASK: u64 = 0xffff;
const _: () = assert!(SLAB / ALIGN <= 0xffff);
/// The current slab's searched bitmap word count: its touched frontier ([`FRONT_SHIFT`]) in
/// words, at least one, at most the words that hold blocks. The words past it hold no live block
/// and are never read; [`Heap::refill`] moves it up one word at a time.
const K_END: usize = 6;
/// A freed block of a non-current slab owned by this cache, ready for direct reuse without
/// switching current slabs (0 for none).
const K_REUSE: usize = 7;
/// Bitmap words per `K_FREE` bit: 64 bits cover a whole bitmap.
const GROUP_SHIFT: u32 = 2;
const _: () = assert!(BITMAP_WORDS >> GROUP_SHIFT <= 64);
/// Eight words (one cache line) per class: the index is a shift, and a class's words never
/// straddle two lines.
const CLASS_WORDS: usize = 8;
const C_LARGE: usize = C_CLASS + NCLASSES * CLASS_WORDS;
const CACHE_WORDS: usize = 496;
/// The free fast path's slab hints: a small table, indexed by the slab's address
/// bits above `SLAB_SHIFT`, of slabs that are the current slab of their class: base | class, 0
/// for none. `make_current_at` records a slab on adoption, `free_seg`/`free_slow_cached` refresh
/// a colliding slot on a current-slab miss, and `retire_slab` removes a class's entry before its
/// slab stops being current, so an entry always names a current slab and a free inside it needs
/// no lookup (and `alloc_hint` avoids a per-allocation store-to-load stall on the slot).
/// 32 entries (D-3.26): with eight classes per doubling to 1024 a mixed-size batch keeps more
/// current slabs than 16 entries hold apart (`lifo_batch64`: 17 classes before, 20 after; 8937
/// instructions per batch with 16, 8214 with 32, Zen 1 build host).
const C_SLABS: usize = C_LARGE + 2 * LARGE_KEEP;
const SLAB_HINTS: usize = 32;
/// The largest size `resize`'s fused path and growth forecast serve.
pub const FORECAST_CAP: usize = 1024;
/// The smallest block whose growth by `realloc` the general path forecasts up to [`MAX_SMALL`].
pub const MID_FORECAST: usize = 2048;
/// How much larger than the request [`Heap::forecast_mid`] makes a mid-size block that grows.
pub const MID_GROWTH: usize = 4;
// The fused path reads `SMALL_CLASS` up to the cap and masks the class with 31.
const _: () = assert!(FORECAST_CAP >> 4 == SMALL_CLASS.len() - 1 && CLASSES[31] >= FORECAST_CAP);
const _: () = assert!(C_SLABS + SLAB_HINTS <= CACHE_WORDS && SLAB_HINTS.is_power_of_two());
const CACHE_BYTES: usize = CACHE_WORDS * 8;
const CACHE_CHUNK: usize = 64 << 10;
/// Generation 0 of the segment registry and of the cache table at most (D-3.19): 4 segments
/// (64 MiB of slabs) and 4 caches (128 bytes total), so the three generation-0 tables share
/// page 0 of the first cache chunk with the initial thread's cache (`128 + 3968 == 4096`).
const FIRST_SEGS: usize = 4;
const FIRST_CACHES: usize = 4;
/// Generation 1 capacities once a process outgrows generation 0: 128 segments (2 GiB of slabs;
/// bases and hash fit one page together) and 512 caches (one page), doubling per generation
/// thereafter.
const SEG_GEN1: usize = 128;
const CACHE_GEN1: usize = 512;
const FIRST_TABLES: usize = ((FIRST_CACHES + 3 * FIRST_SEGS) * 8).next_multiple_of(64);
const _: () = assert!(
    FIRST_TABLES + CACHE_BYTES <= PAGE
        && FIRST_TABLES.is_multiple_of(64)
        && FIRST_SEGS.is_power_of_two()
        && FIRST_CACHES.is_power_of_two()
        && SEG_GEN1.is_power_of_two()
        && CACHE_GEN1.is_power_of_two()
        && SEG_GEN1 * 3 * 8 <= PAGE
        && CACHE_GEN1 * 8 <= PAGE
        && CACHE_BYTES <= PAGE
        && CACHE_CHUNK.is_multiple_of(PAGE)
);

/// The size classes: 16-byte steps to 128, eight per doubling to 1024 (a step of at most an
/// eighth of the class below), then four per doubling up to 64 KiB (D-3.26). Eight per
/// doubling up to 1024 keeps every class of the fused paths' table below 32 (their `& 31`).
/// With four (steps of a quarter) a common record size just over a boundary paid up to a fifth
/// of its block: `find`'s 264-byte directory entries took 320 bytes each, 4.7 MiB of address
/// space over 100000 live entries (GitHub issue #21).
pub const CLASSES: [usize; NCLASSES] = [
    16, 32, 48, 64, 80, 96, 112, 128,
    144, 160, 176, 192, 208, 224, 240, 256,
    288, 320, 352, 384, 416, 448, 480, 512,
    576, 640, 704, 768, 832, 896, 960, 1024,
    1280, 1536, 1792, 2048, 2560, 3072, 3584, 4096, 5120, 6144, 7168, 8192,
    10240, 12288, 14336, 16384, 20480, 24576, 28672, 32768, 40960, 49152, 57344, 65536,
];
/// The number of size classes.
const NCLASSES: usize = 56;

/// `floor(2^40 / size) + 1` per class: `(rel * m) >> 40` is `rel / size` exactly for every
/// offset in a slab (`rel < 2^18`, `size <= 2^16`: the error stays below `2^34 / 2^40`).
const MAGIC: [u64; NCLASSES] = {
    let mut m = [0u64; NCLASSES];
    let mut i = 0;
    while i < NCLASSES {
        // A const context: `as` is the only conversion there; every class fits in 17 bits.
        #[allow(clippy::as_conversions)]
        let size = CLASSES[i] as u64;
        m[i] = (1u64 << 40) / size + 1;
        i += 1;
    }
    m
};

/// The free fast path's view of a class: its block size, `MAGIC` and blocks per
/// slab side by side, padded to 64 classes so that a class index taken from a cache word is
/// reduced by a mask instead of a division and needs no bounds check. A padding entry is all
/// zero: no offset passes `q * size == off && q < blocks` with it, so a corrupt index can only
/// send the free to the slow path.
/// Half the size of the class below class `c`: a request at or under it belongs to a smaller
/// class, so `fits_in_place` keeps the block only above it. Class 0 (and any index past the
/// classes, which never reaches it) has no lower bound.
const HALF_BELOW: [u64; 64] = {
    let mut t = [0u64; 64];
    let mut i = 1;
    while i < NCLASSES {
        // A const context: CLASSES fits in 64 bits.
        #[allow(clippy::as_conversions)]
        {
            t[i] = (CLASSES[i - 1] / 2) as u64;
        }
        i += 1;
    }
    t
};

const FREE_VIEW: [(u64, u32, u32); 64] = {
    let mut t = [(0u64, 0u32, 0u32); 64];
    let mut i = 0;
    while i < NCLASSES {
        // A const context: `as` is the only conversion there; classes and block counts fit in u32.
        #[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
        {
            t[i] = (MAGIC[i], CLASSES[i] as u32, (SLAB / CLASSES[i]) as u32);
        }
        i += 1;
    }
    t
};
const _: () = assert!(CLASSES.len() <= 64 && size_of::<(u64, u32, u32)>() == 16);

/// A block handed out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Block {
    /// Its address.
    pub addr: usize,
    /// Usable bytes (at least the request).
    pub usable: usize,
    /// True if the memory is known to read as zero (a fresh mapping).
    pub zeroed: bool,
}

/// What the first test of a resize found ([`Heap::fit`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fit {
    /// The block stays where it is; its usable size.
    Same(usize),
    /// A live block of the calling thread's current slab that moves ([`Heap::resize_held`]).
    Held(Held),
    /// Anything else: the general path decides.
    Other,
}

/// A block [`Heap::fit`] found and [`Heap::resize_held`] moves: its class and its index in
/// the slab. Only `fit` makes one (the fields are private).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Held {
    c: usize,
    q: usize,
}

/// A misuse the caller made, which C leaves undefined and the boundary turns into an abort.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Misuse {
    /// Not the address of a block this heap handed out.
    InvalidPointer,
    /// The block is already free.
    DoubleFree,
}

/// Statistics in implementation-neutral terms (D-3.4).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Stats {
    /// Bytes in live blocks (usable sizes).
    pub in_use: usize,
    /// Bytes mapped for small blocks (segments).
    pub small_mapped: usize,
    /// Bytes mapped for large blocks.
    pub large_mapped: usize,
    /// Live large blocks.
    pub large_blocks: usize,
    /// Bytes in empty slabs that [`Heap::trim`] could release (or released already: an empty
    /// slab keeps its address range).
    pub releasable: usize,
    /// Those empty slabs.
    pub empty_slabs: usize,
    /// Bytes in live small blocks (part of `in_use`).
    pub small_in_use: usize,
    /// The most bytes mapped at once (small and large blocks together).
    pub peak_mapped: usize,
    /// The most large blocks mapped at once.
    pub peak_large_blocks: usize,
    /// The most bytes mapped for large blocks at once.
    pub peak_large_mapped: usize,
}

/// The segment registry's lookup state: read by every `free` (`find_seg`) and written only
/// when a segment or a generation is added, so it has cache lines of its own (128 bytes, the
/// adjacent-line prefetch pair): nothing written per operation shares them.
#[repr(align(128))]
struct SegRegistry {
    /// Generation 0's capacity (0 until chosen; T14).
    cap: AtomicUsize,
    /// Published generations.
    ngens: AtomicUsize,
    /// Segment index → base address, by generation ([`gen_of_with`]).
    bases: [AtomicUsize; GENS],
    /// Base >> 24 → index (open addressing, insert-only), one table per generation of `bases`
    /// (twice its entries) holding that generation's segments.
    hash: [AtomicUsize; GENS],
}

/// One shard's state, alone on its cache lines.
#[repr(align(64))]
struct Shard {
    lock: RawMutex,
    /// Empty slabs this shard holds (slab id + 1; linked through record word 0).
    empty: AtomicU64,
    /// How many.
    empties: AtomicUsize,
    /// The segment new slabs come from (registry index + 1; 0 = none).
    seg: AtomicUsize,
    /// The next never-used slab of `seg`.
    next_slab: AtomicUsize,
    /// Slabs of `seg` mapped so far.
    mapped: AtomicUsize,
    /// Parked caches (cache identifier; linked through the cache's pool word).
    pool: AtomicU64,
}

impl Shard {
    const fn new() -> Shard {
        Shard {
            lock: RawMutex::new(),
            empty: AtomicU64::new(0),
            empties: AtomicUsize::new(0),
            seg: AtomicUsize::new(0),
            next_slab: AtomicUsize::new(0),
            mapped: AtomicUsize::new(0),
            pool: AtomicU64::new(0),
        }
    }
}

/// The heap. All state is atomic; [`Heap::new`] is `const`, so it can be a `static`.
pub struct Heap {
    shards: [Shard; SHARDS],
    /// Whether segments are placed on their shard's node (more than one node exists).
    numa: AtomicBool,
    /// Whether the allowed-node set has been asked (or [`Heap::set_numa`] decided it; D-3.20).
    topology: AtomicBool,
    /// Serialises segment and cache creation (the registries are read without it).
    grow: RawMutex,
    nsegs: AtomicUsize,
    /// Bytes of segment mappings (they grow with use).
    seg_mapped: AtomicUsize,
    /// The segment registry (its generation 0's capacity is `seg.cap`).
    seg: SegRegistry,
    /// Caches: identifier - 1 → address, by generation as `seg_bases`.
    cache_tab: [AtomicUsize; GENS],
    cache_ngens: AtomicUsize,
    /// The other registries' generation-0 capacities (powers of two; 0 until chosen, then
    /// fixed; T14): caches, large blocks. The registries grow by generations when an
    /// allocation needs more and the address-space limit (asked again then) allows it.
    caches: AtomicUsize,
    large_cap: AtomicUsize,
    /// No segments at all: the address-space limit is below four segments, so a segment would
    /// take most of it; every block then gets a mapping of its own (T14).
    no_segments: AtomicBool,
    ncaches: AtomicUsize,
    /// Unused room for caches in the current chunk: (address, bytes left).
    cache_room: AtomicUsize,
    cache_left: AtomicUsize,
    /// The first segment, mapped by [`Heap::first_reservation`] and not yet registered (its
    /// base, 0 for none), and the shard it was mapped for.
    spare_seg: AtomicUsize,
    spare_shard: AtomicUsize,
    large: mode::Lock,
    /// (address, length) pairs, one hash table per generation (generation g has
    /// `large_cap << g` slots); a block is entered in the newest; lookups search all.
    large_table: [AtomicUsize; GENS],
    /// Slots of each generation ever filled (tombstones included).
    large_used: [AtomicUsize; GENS],
    large_ngens: AtomicUsize,
    large_count: AtomicUsize,
    large_mapped: AtomicUsize,
    /// Bytes of large blocks kept in caches (mapped, not in use).
    large_kept: AtomicUsize,
    /// The bound on `large_kept` ([`Heap::reset_large_bound`]); 0 until the first cache.
    large_bound: AtomicUsize,
    /// The bytes setting of that bound, plus one; 0 is [`KEEP_LARGE_BYTES`].
    keep_large: AtomicUsize,
    /// The hand-over pool (D-3.13): exited threads' kept large blocks for any thread's next large
    /// allocation, entries (address, length, stamp), oldest first, under the large lock. Its
    /// bytes count in `large_kept`.
    handover: [AtomicUsize; 3 * HANDOVER_SLOTS],
    handover_n: AtomicUsize,
    /// Bytes in the hand-over pool: nonzero exactly while it holds a block, read without a lock.
    handover_bytes: AtomicUsize,
    /// Process-wide large operations made while the pool holds a block: the clock its stamps read.
    handover_clock: AtomicUsize,
    /// The pool's allowance, plus one; 0 is [`HANDOVER_LARGE_BYTES`].
    handover_large: AtomicUsize,
    /// Caches in use by a thread (not parked).
    live_caches: AtomicUsize,
    /// Empty slabs a shard keeps resident, plus one; 0 is [`KEEP_EMPTY`] (the heap stays all
    /// zero until [`Heap::set_keep_empty`]).
    keep_empty: AtomicUsize,
    /// High-water marks for the statistics, raised where memory is mapped (slow paths only).
    peak_mapped: AtomicUsize,
    peak_large_blocks: AtomicUsize,
    peak_large_mapped: AtomicUsize,
}

impl Default for Heap {
    fn default() -> Heap {
        Heap::new()
    }
}

/// The class of every size up to 1024 bytes at the heap's own alignment, by `(size + 15) / 16`:
/// every class boundary up to there is a multiple of 16, so the smallest class
/// holding the rounded-up size holds the size. A table read instead of the arithmetic below.
const SMALL_CLASS: [u8; 65] = {
    let mut t = [0u8; 65];
    let mut i = 0;
    while i < 65 {
        let size = if i == 0 { 1 } else { i * 16 };
        let mut c = 0;
        while CLASSES[c] < size {
            c += 1;
        }
        // A const context: `as` is the only conversion there; a class index fits in a byte.
        #[allow(clippy::as_conversions, clippy::cast_possible_truncation)]
        {
            t[i] = c as u8;
        }
        i += 1;
    }
    t
};

/// The class serving `size` bytes at `align` (a power of two), or `None` for the large path.
#[inline]
pub fn class_for(size: usize, align: usize) -> Option<usize> {
    if align <= ALIGN && size <= 1024 {
        // `size <= 1024`: the index is at most 64.
        return SMALL_CLASS.get((size + 15) >> 4).map(|&c| usize::from(c));
    }
    let size = size.max(1);
    if size > MAX_SMALL || align > PAGE {
        return None;
    }
    let first = if size <= 128 {
        size.div_ceil(16) - 1
    } else {
        // (size - 1) in [2^e, 2^(e+1)) picks one of eight steps up to 1024 (e 7..9), one of
        // four above it.
        let s = size - 1;
        let e = uz(u64::from(s.ilog2()));
        if e < 10 { 8 + (e - 7) * 8 + ((s >> (e - 3)) - 8) } else { 32 + (e - 10) * 4 + ((s >> (e - 2)) - 4) }
    };
    // A power of two: a mask, not a division.
    let mask = align.max(ALIGN) - 1;
    (first..CLASSES.len()).find(|&c| CLASSES[c] & mask == 0)
}

/// Blocks per slab, per class (a table: a division here would cost more than the rest of the
/// fast path).
const BLOCKS: [usize; NCLASSES] = {
    let mut b = [0usize; NCLASSES];
    let mut i = 0;
    while i < NCLASSES {
        b[i] = SLAB / CLASSES[i];
        i += 1;
    }
    b
};

fn blocks(class: usize) -> usize {
    BLOCKS[class]
}

fn rec(class: usize, shard: usize, next: u64) -> u64 {
    (w64(class) + 1) | (w64(shard) << 8) | (next << 32)
}
/// The local bitmap's offset from its segment's base, from a slab head's R_BITS word.
#[inline(always)]
fn bits_off(w: u64) -> usize {
    uz(w & 0xffff_ffff)
}
/// The bitmap slot's length in [`UNIT`]s, from a slab head's R_BITS word.
#[inline(always)]
fn slot_len(w: u64) -> usize {
    uz((w >> 32) & 0xff)
}
/// A slab head's R_BITS word with its touched frontier ([`FRONT_SHIFT`]) set to `bytes`.
#[inline(always)]
fn with_front(w: u64, bytes: usize) -> u64 {
    (w & ((1 << FRONT_SHIFT) - 1)) | (w64(bytes) << FRONT_SHIFT)
}
fn rec_class(w: u64) -> Option<usize> {
    usize::try_from(w & 0xff).ok().and_then(|c| c.checked_sub(1))
}
fn rec_shard(w: u64) -> usize {
    uz((w >> 8) & 0xffff)
}
fn rec_next(w: u64) -> u64 {
    w >> 32
}
/// Record word 0 of an empty slab: its pages went back to the kernel ([`Heap::trim`], or a
/// release past the shard's kept empty slabs, D-3.33) since it became empty. `release_slab` writes the word afresh, which clears it.
const DISCARDED: u64 = 1 << 24;
/// A `usize` as a metadata word (lossless on the 64-bit targets).
fn w64(x: usize) -> u64 {
    u64::try_from(x).unwrap_or(u64::MAX)
}
/// A metadata word as a `usize` (lossless on the 64-bit targets).
fn uz(x: u64) -> usize {
    usize::try_from(x).unwrap_or(usize::MAX)
}
fn seg_slot(key: u64, len: usize) -> usize {
    uz(key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - IDX_BITS)) & (len - 1)
}
/// Bit `i % 64` of word `i / 64`.
fn bit(i: usize) -> (usize, u64) {
    (i / 64, 1u64 << (i % 64))
}

/// The cache word of the slab hint for the slab holding `addr` (`C_SLABS`).
#[inline(always)]
fn slab_hint(addr: usize) -> usize {
    C_SLABS + ((addr >> SLAB_SHIFT) & (SLAB_HINTS - 1))
}

/// Where a live block sits.
enum Loc {
    /// In a slab: (its local bitmap's address, class, index in the slab, the slab's index in
    /// its segment).
    Small(usize, usize, usize, usize),
    /// Not in a segment: a large block, if any.
    Large,
}

/// A thread's cache: its words. Its identifier is read when needed, not on every fast-path call.
/// The words are a fixed-size array, so an index known to be in range needs no bounds check.
/// A slab record (D-3.15): its head line and its local and remote bitmaps, apart in the segment.
#[derive(Clone, Copy)]
struct Rec<'p> {
    head: &'p [AtomicU64],
    local: &'p [AtomicU64],
    remote: &'p [AtomicU64],
    /// The segment's SEG_REMOTE word.
    any: &'p AtomicU64,
}

impl Rec<'_> {
    /// Whether block bit `b` of word `j` is set in the remote bitmap (not read while the
    /// segment has had no remote free).
    #[inline(always)]
    fn remote_has(&self, j: usize, b: u64, o: Ordering) -> bool {
        self.any.load(o) != 0 && self.remote[j].load(o) & b != 0
    }
}

/// The bitmaps of a slab record as fixed-size arrays, for the fast paths (no bounds checks).
struct Bits<'p> {
    local: &'p [AtomicU64; BITMAP_WORDS],
    remote: &'p [AtomicU64; BITMAP_WORDS],
    any: &'p AtomicU64,
}

impl Bits<'_> {
    /// [`Rec::remote_has`] for the fast paths (relaxed: the owner's own check).
    #[inline(always)]
    fn remote_has(&self, j: usize, b: u64) -> bool {
        self.any.load(Relaxed) != 0 && self.remote[j].load(Relaxed) & b != 0
    }
}

struct Cache<'p> {
    w: &'p [AtomicU64; CACHE_WORDS],
}

impl Cache<'_> {
    /// The cache's identifier (constant from its creation on).
    fn id(&self) -> u64 {
        self.get(C_ID)
    }
    fn get(&self, i: usize) -> u64 {
        self.w[i].load(Relaxed)
    }
    fn set(&self, i: usize, v: u64) {
        self.w[i].store(v, Relaxed);
    }
    fn class(&self, c: usize, k: usize) -> u64 {
        self.get(C_CLASS + c * CLASS_WORDS + k)
    }
    fn set_class(&self, c: usize, k: usize, v: u64) {
        self.set(C_CLASS + c * CLASS_WORDS + k, v);
    }
    /// A block of class `c` was freed into bitmap word `j` of the current slab (D-3.16): the
    /// next allocation takes from that word (it has a free block now, and the block is likely
    /// still in cache), and its group may have a free block again. Moving only a search start
    /// made free/malloc/malloc patterns leave the fast path: frees into three words, then
    /// mallocs (gawk's regex sets, two slow mallocs per input line), found the hint word and the
    /// lowest word full while a higher one had the freed blocks.
    #[inline(always)]
    fn freed_into(&self, c: usize, j: usize, was_full: bool) {
        let j64 = w64(j);
        if self.class(c, K_HINT) != j64 { self.set_class(c, K_HINT, j64); }
        if was_full { self.set_class(c, K_FREE, self.class(c, K_FREE) | 1u64 << ((j >> GROUP_SHIFT) & 63)); }
        debug_assert!(self.class(c, K_FREE) & (1u64 << ((j >> GROUP_SHIFT) & 63)) != 0);
    }
    /// Every group of the current slab of class `c` may have a free block again (a new current
    /// slab, or collected remote frees): the search restarts at word 0, so the lowest free block
    /// wins and the slab stays compact.
    fn all_free(&self, c: usize) {
        self.set_class(c, K_HINT, 0);
        self.set_class(c, K_FREE, Heap::all_groups(c));
    }
    /// The lowest bitmap word with a free block (and its value) of the current slab of class
    /// `c`, whose local bitmap is `local`: the lowest set `K_FREE` group first. Groups found full
    /// are cleared, so each set bit costs at most one scan of its words. `None`: the slab is full.
    /// The owner alone writes the local bitmap and `K_FREE`, so the scan needs no ordering.
    #[inline(always)]
    fn free_word(&self, c: usize, mut m: u64, local: &[AtomicU64]) -> Option<(usize, u64)> {
        let end = uz(self.class(c, K_END));
        while m != 0 {
            let mut j = uz(u64::from(m.trailing_zeros())) << GROUP_SHIFT;
            let stop = (j + (1 << GROUP_SHIFT)).min(end);
            while j < stop {
                let Some(w) = local.get(j) else { break };
                let v = w.load(Relaxed);
                if v != u64::MAX {
                    self.set_class(c, K_FREE, m);
                    return Some((j, v));
                }
                j += 1;
            }
            m &= m - 1;
        }
        self.set_class(c, K_FREE, 0);
        None
    }
    /// Whether a slab of this cache may have a remote bit ([`C_REMOTE`]).
    #[inline(always)]
    fn remote_any(&self) -> bool {
        self.get(C_REMOTE) != 0
    }
}

impl Heap {
    /// An empty heap (all zero).
    pub const fn new() -> Heap {
        Heap {
            shards: [const { Shard::new() }; SHARDS],
            numa: AtomicBool::new(false),
            topology: AtomicBool::new(false),
            grow: RawMutex::new(),
            nsegs: AtomicUsize::new(0),
            seg_mapped: AtomicUsize::new(0),
            seg: SegRegistry {
                cap: AtomicUsize::new(0),
                ngens: AtomicUsize::new(0),
                bases: [const { AtomicUsize::new(0) }; GENS],
                hash: [const { AtomicUsize::new(0) }; GENS],
            },
            cache_tab: [const { AtomicUsize::new(0) }; GENS],
            cache_ngens: AtomicUsize::new(0),
            caches: AtomicUsize::new(0),
            large_cap: AtomicUsize::new(0),
            no_segments: AtomicBool::new(false),
            ncaches: AtomicUsize::new(0),
            cache_room: AtomicUsize::new(0),
            cache_left: AtomicUsize::new(0),
            spare_seg: AtomicUsize::new(0),
            spare_shard: AtomicUsize::new(0),
            large: mode::Lock::new(),
            large_table: [const { AtomicUsize::new(0) }; GENS],
            large_used: [const { AtomicUsize::new(0) }; GENS],
            large_ngens: AtomicUsize::new(0),
            large_count: AtomicUsize::new(0),
            large_mapped: AtomicUsize::new(0),
            large_kept: AtomicUsize::new(0),
            large_bound: AtomicUsize::new(0),
            keep_large: AtomicUsize::new(0),
            handover: [const { AtomicUsize::new(0) }; 3 * HANDOVER_SLOTS],
            handover_n: AtomicUsize::new(0),
            handover_bytes: AtomicUsize::new(0),
            handover_clock: AtomicUsize::new(0),
            handover_large: AtomicUsize::new(0),
            live_caches: AtomicUsize::new(0),
            keep_empty: AtomicUsize::new(0),
            peak_mapped: AtomicUsize::new(0),
            peak_large_blocks: AtomicUsize::new(0),
            peak_large_mapped: AtomicUsize::new(0),
        }
    }

    /// Take every lock of the heap in the lock order: the shards, the registries', the
    /// large-block table's. For `fork` (the child must not inherit a lock some other thread
    /// held) and the AS-safety harness (an allocation attempted meanwhile blocks).
    pub fn lock_all<S: Sys>(&self, sys: &S) {
        for sh in &self.shards {
            sh.lock.lock_raw(sys, crate::futex::Scope::Private);
        }
        self.grow.lock_raw(sys, crate::futex::Scope::Private);
        self.large.lock_raw(Shared, sys);
    }

    /// Release what [`Heap::lock_all`] took, in reverse order.
    pub fn unlock_all<S: Sys>(&self, sys: &S) {
        self.large.unlock(Shared, sys);
        self.grow.unlock(sys, crate::futex::Scope::Private);
        for sh in self.shards.iter().rev() {
            sh.lock.unlock(sys, crate::futex::Scope::Private);
        }
    }

    /// Place each shard's new memory on its own node and choose shards by the calling thread's
    /// node (`on`), or use shard 0 with the kernel's default placement without reading the node.
    /// The heap decides this itself on its first slow path ([`Heap::shard_of`]); a call made
    /// before that takes the decision instead.
    pub fn set_numa(&self, on: bool) {
        self.numa.store(on, Relaxed);
        self.topology.store(true, Relaxed);
    }

    /// Keep at most `n` empty slabs resident per shard (D-3.33; default [`KEEP_EMPTY`]; above
    /// [`KEEP_EMPTY_MAX`] is that). Meant for start-up, before the first free; a later call
    /// applies from the next slab released.
    pub fn set_keep_empty(&self, n: usize) {
        self.keep_empty.store(n.min(KEEP_EMPTY_MAX) + 1, Relaxed);
    }

    /// Keep at most `bytes` of freed large blocks for reuse process-wide, or a quarter of that per
    /// live thread when more (D-3.13; default [`KEEP_LARGE_BYTES`]; above [`KEEP_LARGE_MAX`] is
    /// that; 0 keeps none). Meant for start-up; a later call applies from the next free.
    pub fn set_keep_large(&self, bytes: usize) {
        self.keep_large.store(bytes.min(KEEP_LARGE_MAX) + 1, Relaxed);
        self.reset_large_bound();
    }

    /// Hand at most `bytes` of an exiting thread's kept large blocks over to the next large
    /// allocations of any thread (D-3.13; default [`HANDOVER_LARGE_BYTES`]; above
    /// [`KEEP_LARGE_MAX`] is that; 0 hands none over). Meant for start-up; a later call applies
    /// from the next thread exit.
    pub fn set_handover_large(&self, bytes: usize) {
        self.handover_large.store(bytes.min(KEEP_LARGE_MAX) + 1, Relaxed);
    }

    /// Empty slabs a shard keeps resident (D-3.33).
    fn keep_empty(&self) -> usize {
        self.keep_empty.load(Relaxed).checked_sub(1).unwrap_or(KEEP_EMPTY)
    }

    /// The shard for a cache or slab being chosen (slow paths only; D-3.12 as amended by
    /// D-3.20). The first call asks [`Pages::allowed_nodes`] once: more than one allowed node
    /// turns NUMA placement on and the thread's node ([`Pages::shard`]) is read from then on;
    /// one node keeps shard 0 and never reads the node (first touch is optimal there). Racing
    /// first calls ask the same set and store the same answer.
    #[inline]
    fn shard_of<P: Pages>(&self, pages: &P) -> usize {
        if !self.topology.load(Relaxed) {
            self.decide_topology(pages);
        }
        if self.numa.load(Relaxed) { pages.shard() % SHARDS } else { 0 }
    }

    /// [`Heap::shard_of`]'s one-time question, out of line and cold: it runs once per process,
    /// so its code stays out of the slow paths' hot text and start-up fault-around windows.
    #[cold]
    #[inline(never)]
    fn decide_topology<P: Pages>(&self, pages: &P) {
        self.numa.store(pages.allowed_nodes() > 1, Relaxed);
        self.topology.store(true, Relaxed);
    }

    fn node_for(&self, shard: usize) -> Option<u32> {
        if self.numa.load(Relaxed) { u32::try_from(shard).ok() } else { None }
    }

    /// Choose the registries' capacities once (T14): the maxima, or under an address-space limit
    /// `L` registries sized to it (segments for `L`, a cache per MiB of `L`, a large block per
    /// page of `L`), so that their reservations, which count against `L`, stay small. The
    /// segment registry and the cache table start at most at [`FIRST_SEGS`] and
    /// [`FIRST_CACHES`] either way (D-3.19).
    #[inline(always)]
    fn choose_capacities<P: Pages>(&self, pages: &P) {
        if self.seg.cap.load(Acquire) == 0 {
            self.init_capacities(pages);
        }
    }

    /// Out-of-line one-time body of [`Heap::choose_capacities`], shared across its callers.
    #[cold]
    #[inline(never)]
    fn init_capacities<P: Pages>(&self, pages: &P) {
        let limit = pages.address_limit();
        if limit.is_some_and(|l| l < 4 * SEG_MIN) {
            self.no_segments.store(true, Relaxed);
        }
        let (segs, caches, large) = match limit {
            Some(l) if l < (64 << 30) => (
                (l / SEG).max(1).next_power_of_two().clamp(2, MAX_SEGS),
                (l >> 20).max(1).next_power_of_two().clamp(64, MAX_CACHES),
                (l / PAGE).max(1).next_power_of_two().clamp(256, LARGE_CAP),
            ),
            _ => (MAX_SEGS, MAX_CACHES, LARGE_CAP),
        };
        // Generation 0 of the segments and caches shares page 0 with the initial cache (D-3.19).
        let (segs, caches) = (segs.min(FIRST_SEGS), caches.min(FIRST_CACHES));
        let _ = self.caches.compare_exchange(0, caches, AcqRel, Acquire);
        let _ = self.large_cap.compare_exchange(0, large.min(FIRST_LARGE), AcqRel, Acquire);
        let _ = self.seg.cap.compare_exchange(0, segs, AcqRel, Acquire);
    }

    /// The heap's first reservation (D-3.19), under `grow` after [`Heap::choose_capacities`]:
    /// one mapping holds the first cache chunk (whose page 0 packs the generation-0 cache table,
    /// segment bases, segment hash and the initial thread's cache together), followed by the
    /// first segment (at its 16 MiB boundary, mapped as far as [`SEG_MIN`], with room to grow).
    /// Does nothing once any of them exists, without segments, or when the mapping fails (each
    /// part is then mapped on its own). The test is inlined into its two cold callers; the
    /// mapping, run once per process, is one out-of-line copy (start-up text stays in its window
    /// bins).
    #[inline(always)]
    fn first_reservation<P: Pages>(&self, pages: &P, shard: usize) {
        if self.no_segments.load(Relaxed)
            || self.nsegs.load(Relaxed) != 0
            || self.seg.ngens.load(Relaxed) != 0
            || self.cache_ngens.load(Relaxed) != 0
            || self.cache_left.load(Relaxed) != 0
        {
            return;
        }
        self.map_first_reservation(pages, shard);
    }

    /// The mapping and table set-up of [`Heap::first_reservation`], once its test has passed.
    #[cold]
    #[inline(never)]
    fn map_first_reservation<P: Pages>(&self, pages: &P, shard: usize) {
        let (caches, segs) = (self.caches.load(Relaxed), self.seg.cap.load(Relaxed));
        let tables = ((caches + 3 * segs) * 8).next_multiple_of(64);
        let Some(base) = pages.map_room(CACHE_CHUNK, SEG_MIN, SEG, SEG, self.node_for(shard)) else { return };
        let tab = base - CACHE_CHUNK;
        // The whole mapping (one VMA): its first 2 MiB-aligned range holds the slabs start-up
        // touches (D-3.36).
        pages.no_huge(tab, CACHE_CHUNK + SEG_MIN);
        self.cache_tab[0].store(tab, Release);
        self.cache_ngens.store(1, Release);
        self.seg.bases[0].store(tab + caches * 8, Release);
        self.seg.hash[0].store(tab + (caches + segs) * 8, Release);
        self.seg.ngens.store(1, Release);
        self.cache_room.store(tab + tables, Relaxed);
        self.cache_left.store(CACHE_CHUNK - tables, Relaxed);
        self.spare_shard.store(shard, Relaxed);
        self.spare_seg.store(base, Relaxed);
    }

    #[inline]
    fn seg_base<P: Pages>(&self, pages: &P, idx: usize) -> usize {
        let c = self.seg.cap.load(Relaxed);
        if idx < c {
            return pages.words(self.seg.bases[0].load(Acquire), c).get(idx).map_or(0, |w| uz(w.load(Acquire)));
        }
        self.seg_base_more(pages, idx, c)
    }

    #[cold]
    #[inline(never)]
    fn seg_base_more<P: Pages>(&self, pages: &P, idx: usize, c: usize) -> usize {
        let (g, o) = gen_of_with(idx, c, SEG_GEN1);
        uz(pages.words(self.seg.bases[g].load(Acquire), gen_len_with(g, c, SEG_GEN1))[o].load(Acquire))
    }

    /// Slab `slab`'s head line without reading `R_BITS` or forming bitmap views.
    // TIER(Heap::record): head-only lookup avoiding R_BITS and bitmap slice construction on churn paths.
    #[inline]
    fn head_of<'p, P: Pages>(&self, pages: &'p P, slab: u64) -> &'p [AtomicU64] {
        let (seg, i) = (uz(slab / w64(SLABS)), uz(slab % w64(SLABS)));
        let base = self.seg_base(pages, seg);
        pages.words(base + HEADS + i * HEAD_WORDS * 8, HEAD_WORDS)
    }

    /// All `K_FREE` group bits covering class `c`'s bitmap words.
    #[inline(always)]
    fn all_groups(c: usize) -> u64 {
        let groups = blocks(c).div_ceil(64).div_ceil(1 << GROUP_SHIFT);
        if groups >= 64 { u64::MAX } else { (1u64 << groups) - 1 }
    }

    /// Fold 64 group bits of class 0 into 32 pair bits for `R_USED`.
    #[cold]
    #[inline(never)]
    fn pack_class0(free_groups: u64) -> u64 {
        let mut out = 0u64;
        let mut x = free_groups;
        while x != 0 {
            let k = x.trailing_zeros() >> 1;
            out |= 1u64 << k;
            x &= !(3u64 << (k * 2));
        }
        out
    }

    /// Expand 32 pair bits of class 0 from `R_USED` into 64 `K_FREE` group bits.
    #[cold]
    #[inline(never)]
    fn unpack_class0(m: u64) -> u64 {
        let mut out = 0u64;
        let mut x = m;
        while x != 0 {
            let k = x.trailing_zeros();
            out |= 3u64 << (k * 2);
            x &= x - 1;
        }
        out
    }

    /// Pack a non-current slab's live block count and free-group mask into `R_USED`.
    #[inline(always)]
    fn pack_used(used: u64, free_groups: u64, c: usize) -> u64 {
        let m = if c != 0 || free_groups == 0 {
            free_groups
        } else if free_groups == u64::MAX {
            0xffff_ffff
        } else {
            Self::pack_class0(free_groups)
        };
        (used & USED_MASK) | (m << 32)
    }

    /// Unpack the `K_FREE` group mask of a non-current slab from `R_USED`.
    #[inline(always)]
    fn unpack_free(used_word: u64, c: usize) -> u64 {
        let m = used_word >> 32;
        if c != 0 || m == 0 {
            m
        } else if m == 0xffff_ffff {
            u64::MAX
        } else {
            Self::unpack_class0(m)
        }
    }

    /// Group bit in `R_USED` corresponding to bitmap word `j` of class `c`.
    #[inline(always)]
    fn used_group_bit(j: usize, c: usize) -> u64 {
        let shift = GROUP_SHIFT + u32::from(c == 0);
        1u64 << (32 + ((j >> shift) & 31))
    }

    /// After the address-space limit may have been raised (T14): segments again when it allows
    /// four. Asked when a registry needs a new generation (rare).
    fn recheck_limit<P: Pages>(&self, pages: &P) {
        if self.no_segments.load(Relaxed) && pages.address_limit().is_none_or(|l| l >= 4 * SEG_MIN) {
            self.no_segments.store(false, Relaxed);
        }
    }

    /// Slab `slab`'s record. A slab never placed (`place_bits`) has no bitmap yet: its bitmaps
    /// are empty, so a stray access panics instead of reaching another slab's.
    fn record<'p, P: Pages>(&self, pages: &'p P, slab: u64) -> Rec<'p> {
        let (seg, i) = (uz(slab / w64(SLABS)), uz(slab % w64(SLABS)));
        let base = self.seg_base(pages, seg);
        let head = pages.words(base + HEADS + i * HEAD_WORDS * 8, HEAD_WORDS);
        let w = head[R_BITS].load(Acquire);
        let (a, n) = (base + bits_off(w), if bits_off(w) == 0 { 0 } else { BITMAP_WORDS });
        Rec {
            head,
            local: pages.words(a, n),
            remote: pages.words(a + REMOTE_OFF, n),
            any: &pages.words(base + SEG_REMOTE, 1)[0],
        }
    }

    /// The record of the slab with index `i` in its segment whose local bitmap is at `ra` (from
    /// [`Heap::locate_in`]): its head and both bitmaps. A bitmap view runs [`BITMAP_WORDS`] from
    /// its slot's start and stays in the segment's metadata (`place_bits`); only the words holding
    /// blocks are read.
    #[inline]
    fn rec_at<P: Pages>(pages: &P, ra: usize, i: usize) -> Rec<'_> {
        let seg = ra & !(SEG - 1);
        Rec {
            head: pages.words(seg + HEADS + i * HEAD_WORDS * 8, HEAD_WORDS),
            local: pages.words(ra, BITMAP_WORDS),
            remote: pages.words(ra + REMOTE_OFF, BITMAP_WORDS),
            any: &pages.words(seg + SEG_REMOTE, 1)[0],
        }
    }

    /// Give slab `s` (taken from its home shard, whose lock is held; no cache owns it) a bitmap
    /// slot for class `c` (D-3.32). A slot it kept from an earlier class is kept when it is long
    /// enough. Otherwise the next aligned units past the segment's top, or, once the top is
    /// spent, the lowest fitting gap: the other 62 slabs' slots lie in at most 62 of the 63
    /// chunks (a slot never crosses one), so a whole chunk is always free. A slot shorter than a
    /// chunk is never in the last chunk, so a [`BITMAP_WORDS`] view from any slot's start ends
    /// inside the metadata. A released slab's bitmaps are all zero (`release_slab`, `collect`),
    /// so a slot given up or taken over needs no clearing.
    fn place_bits<P: Pages>(&self, pages: &P, s: u64, c: usize) {
        let Some(&nblocks) = BLOCKS.get(c) else { return };
        let (seg, i) = (uz(s / w64(SLABS)), uz(s % w64(SLABS)));
        let base = self.seg_base(pages, seg);
        let Some(heads) = pages.words(base + HEADS, SLABS * HEAD_WORDS).first_chunk::<{ SLABS * HEAD_WORDS }>() else { return };
        let need = nblocks.div_ceil(64).div_ceil(UNIT / 8).next_power_of_two();
        let slot_idx = (i % SLABS) * HEAD_WORDS + R_BITS;
        let old = heads[slot_idx].load(Relaxed);
        if slot_len(old) >= need {
            return;
        }
        // A slab that outgrew its slot (taken again for a class with more blocks) gets a whole
        // chunk, which every class fits: it moves once at most, so a program whose slabs change
        // class often does not spend the top and then pay the gap search on every take (du).
        let need = if bits_off(old) == 0 { need } else { CHUNK_UNITS };
        let Some(top) = pages.words(base + SEG_BITS_TOP, 1).first() else { return };
        let at = uz(top.load(Relaxed)).next_multiple_of(need);
        let last = (SLABS - 1) * CHUNK_UNITS;
        let (u, len) = if at + need <= last || (need == CHUNK_UNITS && at == last) {
            (at, need)
        } else {
            Self::find_gap(heads, i, need)
        };
        top.store(w64(uz(top.load(Relaxed)).max(u + len)), Relaxed);
        heads[slot_idx].store(with_front(w64(LOCALS + u * UNIT) | (w64(len) << 32), uz(old >> FRONT_SHIFT)), Release);
    }

    /// The lowest free run of `need` units (a power of two) aligned to its length outside the
    /// last chunk, else a whole free chunk: (first unit, length). Slab `i`'s own slot counts as
    /// free (it is being replaced). Cold: only once the upward step is spent.
    #[cold]
    #[inline(never)]
    fn find_gap(heads: &[AtomicU64], i: usize, need: usize) -> (usize, usize) {
        let mut used = [0u64; SLABS];
        for t in (0..SLABS).filter(|&t| t != i) {
            let w = heads[t * HEAD_WORDS + R_BITS].load(Relaxed);
            if bits_off(w) != 0 {
                let u = (bits_off(w) - LOCALS) / UNIT;
                let len = slot_len(w).min(CHUNK_UNITS);
                if let Some(m) = used.get_mut(u / CHUNK_UNITS) {
                    *m |= ((1u64 << len) - 1) << (u % CHUNK_UNITS);
                }
            }
        }
        let run = (1u64 << need) - 1;
        let gap = used[..SLABS - 1].iter().enumerate().find_map(|(k, &m)| {
            (0..CHUNK_UNITS).step_by(need).find(|&p| (m >> p) & run == 0).map(|p| k * CHUNK_UNITS + p)
        });
        // The count above: a whole chunk is free (the fixed slot of slab `i` names one when the
        // walk is handed inconsistent heads, which no caller does).
        gap.map(|u| (u, need)).unwrap_or_else(|| {
            let k = used.iter().position(|&m| m == 0).unwrap_or(i);
            (k * CHUNK_UNITS, CHUNK_UNITS)
        })
    }

    fn slab_base<P: Pages>(&self, pages: &P, slab: u64) -> usize {
        let (seg, i) = (uz(slab / w64(SLABS)), uz(slab % w64(SLABS)));
        self.seg_base(pages, seg) + META + i * SLAB
    }

    // ------------------------------------------------------------------------- segments

    /// Map a new segment for `shard` and register it: its registry index and the slabs mapped.
    fn new_segment<S: Sys, P: Pages>(&self, sys: &S, pages: &P, shard: usize) -> Option<(usize, usize)> {
        let _g = self.grow.lock(sys);
        self.choose_capacities(pages);
        if self.no_segments.load(Relaxed) {
            return None;
        }
        self.first_reservation(pages, shard);
        let segs = self.seg.cap.load(Relaxed);
        let n = self.nsegs.load(Relaxed);
        let (g, o) = gen_of_with(n, segs, SEG_GEN1);
        if n >= MAX_SEGS || g >= GENS {
            return None;
        }
        let len = gen_len_with(g, segs, SEG_GEN1);
        if g >= self.seg.ngens.load(Relaxed) {
            self.map_seg_gen(pages, g, len)?;
        }
        // The first reservation's segment, unless it was mapped for another node.
        let spare = self.spare_seg.load(Relaxed);
        let (base, first) = if spare != 0 && self.node_for(self.spare_shard.load(Relaxed)) == self.node_for(shard) {
            self.spare_seg.store(0, Relaxed);
            (spare, SEG_FIRST)
        } else {
            (self.map_later_segment(pages, shard)?, SEG_STEP)
        };
        self.seg_mapped.fetch_add(META + first * SLAB, Relaxed);
        if let Some(w) = pages.words(base, 1).first() {
            w.store(w64(shard) + 1, Release);
        }
        if let Some(w) = pages.words(self.seg.bases[g].load(Relaxed), len).get(o) {
            w.store(w64(base), Release);
        }
        let table = pages.words(self.seg.hash[g].load(Relaxed), len * 2);
        let key = w64(base >> SEG_SHIFT);
        let mut i = seg_slot(key, table.len());
        // Probe with a compare-exchange, a write access: a plain load on an untouched table page
        // maps the shared zero page and the store then faults a second time.
        let entry = (key << IDX_BITS) | (w64(n) + 1);
        while let Some(slot) = table.get(i) {
            if slot.compare_exchange(0, entry, Release, Relaxed).is_ok() {
                break;
            }
            i = (i + 1) & (table.len() - 1);
        }
        self.nsegs.store(n + 1, Release);
        self.peak_mapped.fetch_max(self.seg_mapped.load(Relaxed) + self.large_mapped.load(Relaxed), Relaxed);
        Some((n, first))
    }

    /// Allocate and publish generation `g` of the segment registry under `grow`.
    #[cold]
    #[inline(never)]
    fn map_seg_gen<P: Pages>(&self, pages: &P, g: usize, len: usize) -> Option<()> {
        if g > 0 {
            self.recheck_limit(pages);
        }
        if len * 3 * 8 <= PAGE {
            let map = pages.map(len * 3 * 8, PAGE, None)?;
            self.seg.bases[g].store(map, Release);
            self.seg.hash[g].store(map + len * 8, Release);
        } else {
            let bases = pages.map(len * 8, PAGE, None)?;
            let Some(hash) = pages.map(len * 2 * 8, PAGE, None) else {
                pages.unmap(bases, len * 8);
                return None;
            };
            self.seg.bases[g].store(bases, Release);
            self.seg.hash[g].store(hash, Release);
        }
        self.seg.ngens.store(g + 1, Release);
        Some(())
    }

    /// The base of a segment other than the first reservation's (a second node's, or a node's
    /// next one), mapped as far as its metadata and [`SEG_STEP`] slabs, or
    /// `None` when it should wait for the slabs other shards hold ([`Heap::held_elsewhere`]) or
    /// the mapping fails. Mapping [`SEG_FIRST`] slabs here left a second node, under an
    /// address-space limit, 2 MiB above the first node's next growth step. Cold and out of
    /// line: it runs once per segment after the first.
    #[cold]
    #[inline(never)]
    fn map_later_segment<P: Pages>(&self, pages: &P, shard: usize) -> Option<usize> {
        if self.held_elsewhere(pages, shard) {
            return None;
        }
        let base = pages.map_room(0, META + SEG_STEP * SLAB, SEG, SEG, self.node_for(shard))?;
        pages.no_huge(base, META + SEG_STEP * SLAB);
        Some(base)
    }

    /// Whether `shard`'s new segment should wait: under an address-space limit, while another
    /// shard holds a slab it has not handed out (an empty one or a mapped, never-used one), a
    /// thread that moved to another node takes that slab (`refill`'s `take_elsewhere`) instead of
    /// mapping its node's segment (metadata and [`SEG_STEP`] slabs, 2304 KiB, most of it idle
    /// while the first node's slabs are). Without a limit placement stays per
    /// node: the idle part costs address space only, never a touched page. The other shards'
    /// words are read without their locks: a hint; when the slab is gone by the time
    /// `take_elsewhere` looks, the request gets a mapping of its own (`alloc_large`), as under a
    /// limit that fits no segment. Cold and out of line: it runs only where a segment would be
    /// mapped for a second node.
    #[cold]
    #[inline(never)]
    fn held_elsewhere<P: Pages>(&self, pages: &P, shard: usize) -> bool {
        let held = (1..SHARDS).map(|i| &self.shards[(shard + i) % SHARDS]).any(|sh| {
            sh.empty.load(Relaxed) != 0 || (sh.seg.load(Relaxed) != 0 && sh.next_slab.load(Relaxed) < sh.mapped.load(Relaxed))
        });
        held && pages.address_limit().is_some()
    }

    /// The registry index and base of the segment containing `addr`. Lock-free.
    #[inline]
    fn find_seg<P: Pages>(&self, pages: &P, addr: usize) -> Option<(usize, usize)> {
        let key = w64(addr >> SEG_SHIFT);
        let ngens = self.seg.ngens.load(Acquire);
        pages.race_point(RacePoint::FindSeg);
        if ngens == 0 {
            return None;
        }
        let c = self.seg.cap.load(Relaxed);
        let len = c << 1;
        let mask = len.wrapping_sub(1);
        let table = pages.words(self.seg.hash[0].load(Acquire), len);
        let mut i = seg_slot(key, len);
        for _ in 0..len {
            let Some(slot) = table.get(i) else { break };
            let e = slot.load(Acquire);
            if e == 0 {
                break;
            }
            if e >> IDX_BITS == key {
                return Some((uz((e & IDX_MASK) - 1), uz(key) << SEG_SHIFT));
            }
            i = (i + 1) & mask;
        }
        if ngens > 1 {
            return self.find_seg_more(pages, key, ngens, c);
        }
        None
    }

    /// Segment lookup past generation 0.
    #[cold]
    #[inline(never)]
    fn find_seg_more<P: Pages>(&self, pages: &P, key: u64, ngens: usize, c: usize) -> Option<(usize, usize)> {
        for g in 1..ngens {
            let len = gen_len_with(g, c, SEG_GEN1) * 2;
            let mask = len.wrapping_sub(1);
            let table = pages.words(self.seg.hash[g].load(Acquire), len);
            let mut i = seg_slot(key, len);
            for _ in 0..len {
                let Some(slot) = table.get(i) else { break };
                let e = slot.load(Acquire);
                if e == 0 {
                    break;
                }
                if e >> IDX_BITS == key {
                    return Some((uz((e & IDX_MASK) - 1), uz(key) << SEG_SHIFT));
                }
                i = (i + 1) & mask;
            }
        }
        None
    }

    /// An empty or never-used slab of `shard` (its lock held), mapping a new segment when the
    /// current one is spent.
    fn take_slab<S: Sys, P: Pages>(&self, sys: &S, pages: &P, shard: usize) -> Option<u64> {
        if let Some(s) = self.take_held(pages, shard) {
            return Some(s);
        }
        let sh = &self.shards[shard];
        // The current segment's mapped part is spent but its window is not: grow it in place.
        // The test stays here and the growth out of line, so a program whose heap fits a new
        // segment's first SEG_FIRST slabs (start-up) neither runs nor carries it.
        if sh.seg.load(Relaxed) != 0 && sh.mapped.load(Relaxed) < SLABS && let Some(s) = self.grow_segment(pages, shard) {
            return Some(s);
        }
        let (idx, first) = self.new_segment(sys, pages, shard)?;
        sh.seg.store(idx + 1, Relaxed);
        sh.next_slab.store(1, Relaxed);
        sh.mapped.store(first, Relaxed);
        Some(w64(idx * SLABS))
    }

    /// Map more of the current segment of `shard` (its lock held) in place, doubling its mapped
    /// slabs by at most 8 (2 MiB: a segment never maps more than 2 MiB it does not use), and hand
    /// out the first new slab. When that step is refused (another mapping in the window's next
    /// part, or the address-space limit), as many fewer slabs as fit are mapped instead, down to
    /// one. `None` when not even one
    /// slab fits: the segment then ends there and the caller maps a new one. With the whole
    /// step or nothing, a mapping that took the window's last page (the next segment's head,
    /// 68 KiB at the first reservation) or one placed inside it (the locale archive under
    /// `ulimit -v`) ended the segment up to 2 MiB early, and the walk mapped one more segment
    /// (its metadata, 256 KiB, and a step of slabs). Cold and out of line: it runs once per
    /// doubling, never in a short program; the smaller tries (at most 7 refused calls) only
    /// where a segment ends.
    #[cold]
    #[inline(never)]
    fn grow_segment<P: Pages>(&self, pages: &P, shard: usize) -> Option<u64> {
        let sh = &self.shards[shard];
        let (idx, mapped) = (sh.seg.load(Relaxed).checked_sub(1)?, sh.mapped.load(Relaxed));
        let step = mapped.min(SEG_STEP).min(SLABS.checked_sub(mapped)?);
        let at = self.seg_base(pages, idx) + META + mapped * SLAB;
        let node = self.node_for(shard);
        let more = (1..=step).rev().find(|&k| pages.grow(at, k * SLAB, node))?;
        // Advised as its segment is (D-3.36), so the two merge into one VMA again.
        pages.no_huge(at, more * SLAB);
        self.seg_mapped.fetch_add(more * SLAB, Relaxed);
        self.peak_mapped.fetch_max(self.seg_mapped.load(Relaxed) + self.large_mapped.load(Relaxed), Relaxed);
        sh.mapped.store(mapped + more, Relaxed);
        sh.next_slab.store(mapped + 1, Relaxed);
        Some(w64(idx * SLABS + mapped))
    }

    /// Pop an empty slab from `sh`'s list (its lock held).
    #[cold]
    #[inline(never)]
    fn pop_empty<P: Pages>(&self, pages: &P, sh: &Shard) -> Option<u64> {
        let s = sh.empty.load(Relaxed).checked_sub(1)?;
        let next = self.head_of(pages, s).first().map_or(0, |w| rec_next(w.load(Relaxed)));
        sh.empty.store(next, Relaxed);
        sh.empties.fetch_sub(1, Relaxed);
        Some(s)
    }

    /// An empty or never-used slab `shard` already holds (its lock held); maps nothing.
    fn take_held<P: Pages>(&self, pages: &P, shard: usize) -> Option<u64> {
        let sh = self.shards.get(shard)?;
        if sh.empty.load(Relaxed) != 0
            && let Some(s) = self.pop_empty(pages, sh)
        {
            return Some(s);
        }
        let (seg, next) = (sh.seg.load(Relaxed), sh.next_slab.load(Relaxed));
        if seg != 0 && next < sh.mapped.load(Relaxed) {
            sh.next_slab.store(next + 1, Relaxed);
            return Some(w64((seg - 1) * SLABS + next));
        }
        None
    }

    /// Failure path only: `shard` could not supply a slab (no segment fits, as under an
    /// address-space limit), so take one the other shards already hold, each once and under its
    /// own lock alone (no lock is held across the visits, so the lock order is untouched). The
    /// slab keeps its segment's home shard (`adopt`), so a free returns it there (`release_slab`).
    #[cold]
    #[inline(never)]
    fn take_elsewhere<S: Sys, P: Pages>(&self, sys: &S, pages: &P, shard: usize, c: usize) -> Option<u64> {
        (1..SHARDS).find_map(|i| {
            let other = (shard + i) % SHARDS;
            let _g = self.shards[other].lock.lock(sys);
            self.take_held(pages, other).inspect(|&s| self.place_bits(pages, s, c))
        })
    }

    /// Give the empty slab `s` (no live block, nothing pending) back to its home shard.
    fn release_slab<S: Sys, P: Pages>(&self, sys: &S, pages: &P, s: u64) {
        let r = self.record(pages, s);
        let head = r.head[R_HEAD].load(Relaxed);
        // No live block and nothing pending: the only set local bits are the tail bits `adopt`
        // wrote. Clearing them keeps an unowned slab's bitmap all zero (D-3.15).
        if let Some(c) = rec_class(head) {
            let n = blocks(c);
            if !n.is_multiple_of(64) {
                r.local[n / 64].store(0, Relaxed);
            }
        }
        let home = rec_shard(head) % SHARDS;
        let sh = &self.shards[home];
        let _g = sh.lock.lock(sys);
        r.head[R_OWNER].store(0, Release);
        r.head[R_LINKS].store(0, Relaxed);
        r.head[R_DESC].store(0, Release);
        r.head[R_HEAD].store((w64(home) << 8) | (sh.empty.load(Relaxed) << 32), Release);
        sh.empty.store(s + 1, Relaxed);
        let held = sh.empties.fetch_add(1, Relaxed) + 1;
        let keep = self.keep_empty();
        if held > keep {
            self.discard_past(pages, sh, keep);
        }
    }

    /// Give back the pages of the empty slab at position `keep` of `sh`'s list (its lock held)
    /// unless a release or a trim did already (D-3.33). The list is last in, first out, so that
    /// slab is the one emptied longest ago of those still resident: each release past `keep`
    /// discards the slab it moves to position `keep`, so every slab further down is discarded
    /// already, and `take_held` hands out the resident ones first. Runs only when a whole slab
    /// empties, never on the malloc and free fast paths; the walk is `keep` links through slab
    /// records (segment metadata, resident).
    #[cold]
    #[inline(never)]
    fn discard_past<P: Pages>(&self, pages: &P, sh: &Shard, keep: usize) {
        let mut s = sh.empty.load(Relaxed);
        for _ in 0..keep {
            let Some(slab) = s.checked_sub(1) else { return };
            s = rec_next(self.record(pages, slab).head[R_HEAD].load(Relaxed));
        }
        let Some(slab) = s.checked_sub(1) else { return };
        let was = self.record(pages, slab).head[R_HEAD].fetch_or(DISCARDED, Relaxed);
        if was & DISCARDED == 0 {
            pages.discard(self.slab_base(pages, slab), SLAB);
        }
    }

    // ------------------------------------------------------------------------- caches

    fn cache_addr<P: Pages>(&self, pages: &P, id: u64) -> usize {
        let c = self.caches.load(Relaxed);
        let Some(i) = uz(id).checked_sub(1).filter(|_| c != 0) else { return 0 };
        if i < c {
            if self.cache_ngens.load(Acquire) == 0 {
                return 0;
            }
            return uz(pages.words(self.cache_tab[0].load(Acquire), c)[i].load(Acquire));
        }
        self.cache_addr_more(pages, i, c)
    }

    #[cold]
    #[inline(never)]
    fn cache_addr_more<P: Pages>(&self, pages: &P, i: usize, c: usize) -> usize {
        let (g, o) = gen_of_with(i, c, CACHE_GEN1);
        if g >= self.cache_ngens.load(Acquire) {
            return 0;
        }
        uz(pages.words(self.cache_tab[g].load(Acquire), gen_len_with(g, c, CACHE_GEN1))[o].load(Acquire))
    }

    #[inline]
    fn cache_at<'p, P: Pages>(&self, pages: &'p P, id: u64) -> Option<Cache<'p>> {
        let addr = self.cache_addr(pages, id);
        if addr == 0 {
            return None;
        }
        Self::cache_of(pages, addr)
    }

    /// The calling thread's cache, taking a parked one or making one on first use.
    #[inline]
    fn cache<'p, S: Sys, P: Pages>(&self, sys: &S, pages: &'p P) -> Option<Cache<'p>> {
        self.cache_from(sys, pages, pages.cache_word())
    }

    /// The calling thread's cache from an already-read cache word.
    #[inline]
    fn cache_from<'p, S: Sys, P: Pages>(&self, sys: &S, pages: &'p P, addr: usize) -> Option<Cache<'p>> {
        match addr {
            0 => self.first_cache(sys, pages),
            addr => Self::cache_of(pages, addr),
        }
    }

    /// The cache at `addr` (a value of a thread's cache word).
    #[inline]
    fn cache_of<P: Pages>(pages: &P, addr: usize) -> Option<Cache<'_>> {
        // `words` returns exactly the words asked for; the check folds away when it is inlined.
        pages.words(addr, CACHE_WORDS).first_chunk().map(|w| Cache { w })
    }

    /// The bitmaps of the slab record at `addr`, as fixed-size arrays (C6, as [`Cache`]).
    #[inline(always)]
    fn record_words<P: Pages>(pages: &P, addr: usize) -> Option<Bits<'_>> {
        Some(Bits {
            local: pages.words(addr, BITMAP_WORDS).first_chunk()?,
            remote: pages.words(addr + REMOTE_OFF, BITMAP_WORDS).first_chunk()?,
            any: pages.words((addr & !(SEG - 1)) + SEG_REMOTE, 1).first()?,
        })
    }

    /// The calling thread's cache if it has one.
    fn own_cache<P: Pages>(pages: &P) -> Option<Cache<'_>> {
        match pages.cache_word() {
            0 => None,
            addr => Self::cache_of(pages, addr),
        }
    }

    #[cold]
    #[inline(never)]
    fn first_cache<'p, S: Sys, P: Pages>(&self, sys: &S, pages: &'p P) -> Option<Cache<'p>> {
        let slot = pages.cache_slot()?;
        let shard = self.shard_of(pages);
        let id = self
            .shards
            .get(shard)
            .filter(|sh| sh.pool.load(Acquire) != 0)
            .and_then(|_| self.unpark(sys, pages, shard))
            .or_else(|| self.new_cache(sys, pages, shard))
            .or_else(|| self.unpark_elsewhere(sys, pages, shard))?;
        let addr = self.cache_addr(pages, id);
        if addr == 0 {
            return None;
        }
        let k = Self::cache_of(pages, addr)?;
        slot.store(addr, Relaxed);
        self.live_caches.fetch_add(1, AcqRel);
        self.reset_large_bound();
        Some(k)
    }

    #[cold]
    #[inline(never)]
    fn unpark<S: Sys, P: Pages>(&self, sys: &S, pages: &P, shard: usize) -> Option<u64> {
        let sh = self.shards.get(shard)?;
        let _g = sh.lock.lock(sys);
        let id = sh.pool.load(Relaxed);
        let c = self.cache_at(pages, id)?;
        sh.pool.store(c.get(C_POOL), Relaxed);
        c.set(C_POOL, 0);
        c.set(C_PARKED, 0);
        Some(id)
    }

    /// Failure path only: no cache could be made for `shard` (its chunk cannot be mapped, as under
    /// an address-space limit), so take over a parked cache of another shard, each once under its
    /// own lock alone. The cache keeps its recorded shard, to which it is parked again; its slabs
    /// come from the shard of the thread using it (`refill`) and return to their segments' homes.
    #[cold]
    #[inline(never)]
    fn unpark_elsewhere<S: Sys, P: Pages>(&self, sys: &S, pages: &P, shard: usize) -> Option<u64> {
        (1..SHARDS).find_map(|i| self.unpark(sys, pages, (shard + i) % SHARDS))
    }

    /// Allocate and publish generation `g` of the cache table under `grow`.
    #[cold]
    #[inline(never)]
    fn map_tab_gen<P: Pages>(&self, pages: &P, g: usize, cap: usize) -> Option<()> {
        if g > 0 {
            self.recheck_limit(pages);
        }
        let tab = pages.map(gen_len_with(g, cap, CACHE_GEN1) * 8, PAGE, None)?;
        self.cache_tab[g].store(tab, Release);
        self.cache_ngens.store(g + 1, Release);
        Some(())
    }

    /// Map a fresh chunk of cache slots for `shard` under `grow`.
    #[cold]
    #[inline(never)]
    fn map_chunk<P: Pages>(&self, pages: &P, shard: usize) -> Option<()> {
        let chunk = pages.map(CACHE_CHUNK, PAGE, self.node_for(shard))?;
        self.cache_room.store(chunk, Relaxed);
        self.cache_left.store(CACHE_CHUNK, Relaxed);
        Some(())
    }

    fn new_cache<S: Sys, P: Pages>(&self, sys: &S, pages: &P, shard: usize) -> Option<u64> {
        let _g = self.grow.lock(sys);
        self.choose_capacities(pages);
        self.first_reservation(pages, shard);
        let cap = self.caches.load(Relaxed);
        let n = self.ncaches.load(Relaxed);
        let (g, o) = gen_of_with(n, cap, CACHE_GEN1);
        if n >= MAX_CACHES || g >= GENS {
            return None;
        }
        if g >= self.cache_ngens.load(Relaxed) {
            self.map_tab_gen(pages, g, cap)?;
        }
        if self.cache_left.load(Relaxed) < CACHE_BYTES {
            self.map_chunk(pages, shard)?;
        }
        // Cache 0 finishes page 0 after the generation-0 tables; each later cache starts on its
        // own page so no cache straddles two pages.
        let addr = self.cache_room.load(Relaxed);
        let step = (addr + CACHE_BYTES).next_multiple_of(PAGE) - addr;
        self.cache_room.store(addr + step, Relaxed);
        self.cache_left.fetch_sub(step, Relaxed);
        let id = w64(n) + 1;
        let w = pages.words(addr, CACHE_WORDS).first_chunk::<CACHE_WORDS>()?;
        w[C_ID].store(id, Relaxed);
        w[C_SHARD].store(w64(shard), Relaxed);
        if let Some(slot) = pages.words(self.cache_tab[g].load(Relaxed), gen_len_with(g, cap, CACHE_GEN1)).get(o) {
            slot.store(w64(addr), Release);
        }
        self.ncaches.store(n + 1, Release);
        Some(id)
    }

    /// Park the calling thread's cache (its thread is exiting): its newest large blocks go to the
    /// hand-over pool within its allowance and the rest are unmapped,
    /// its empty slabs stay warm within the shard's kept budget and go to the shard past it,
    /// its slabs with live blocks stay with it, and the next new thread on its shard takes it
    /// over (D-3.11, D-3.33).
    pub fn park<S: Sys, P: Pages>(&self, sys: &S, pages: &P) {
        if let (Some(c), Some(slot)) = (Self::own_cache(pages), pages.cache_slot()) {
            slot.store(0, Relaxed);
            self.park_cache(sys, pages, &c);
        }
    }

    /// The identifier of the calling thread's cache (0 before its first allocation). Self-test
    /// only: it lets a test see which cache a thread took over (D-3.11).
    pub fn own_cache_id<P: Pages>(&self, pages: &P) -> u64 {
        Self::own_cache(pages).map_or(0, |c| c.id())
    }

    /// Write the identifiers of the caches parked right now (in any pool) into `out`; returns
    /// how many were found, counting those that did not fit. Self-test only.
    pub fn parked_ids<P: Pages>(&self, pages: &P, out: &mut [u64]) -> usize {
        let mut n = 0;
        for id in 1..=w64(self.ncaches.load(Acquire)) {
            if self.cache_at(pages, id).is_some_and(|c| c.get(C_PARKED) != 0) {
                if let Some(slot) = out.get_mut(n) {
                    *slot = id;
                }
                n += 1;
            }
        }
        n
    }

    /// Park every cache but `keep` (`fork`'s child: only the calling thread survives, D-18.6).
    /// The child is single-threaded, so the caches of the vanished threads are idle.
    // Always inlined so its code stays inside the keyed caller across profiles.
    #[inline(always)]
    pub fn park_others<S: Sys, P: Pages>(&self, sys: &S, pages: &P) {
        let keep = Self::own_cache(pages).map_or(0, |c| c.id());
        for i in 0..self.ncaches.load(Acquire) {
            let id = w64(i) + 1;
            if let Some(c) = self.cache_at(pages, id).filter(|c| id != keep && c.get(C_PARKED) == 0) {
                self.park_cache(sys, pages, &c);
            }
        }
    }

    /// The identifiers of the parked caches holding a kept large block, warm below the head of
    /// their shard's pool, or holding empty slabs past what the head keeps warm (D-3.33), written
    /// into `out`; returns how many were found, counting those that did not fit. Each pool is
    /// read under its lock. Self-test only.
    pub fn parked_holding<S: Sys, P: Pages>(&self, sys: &S, pages: &P, out: &mut [u64]) -> usize {
        let mut n = 0;
        for sh in &self.shards {
            let _g = sh.lock.lock(sys);
            let (mut id, mut head) = (sh.pool.load(Relaxed), true);
            while let Some(k) = self.cache_at(pages, id) {
                let warm = k.get(C_PARKED) == PARKED_WARM;
                let allowed = if head && warm { self.keep_empty() * SLAB } else { 0 };
                let empty: usize = (0..NCLASSES)
                    .filter(|&c| k.class(c, K_CUR).checked_sub(1).is_some_and(|s| Self::live_bits(&k, self.record(pages, s), c) == 0))
                    .map(|c| Self::touched(&k, c))
                    .sum();
                if (warm && !head) || empty > allowed || Self::kept_large(&k) != 0 {
                    if let Some(slot) = out.get_mut(n) {
                        *slot = id;
                    }
                    n += 1;
                }
                (id, head) = (k.get(C_POOL), false);
            }
        }
        n
    }

    /// Out of line: it runs once per thread exit, and its bytes stay out of the start-up text
    /// that inlines [`Heap::park`].
    #[cold]
    #[inline(never)]
    fn park_cache<S: Sys, P: Pages>(&self, sys: &S, pages: &P, c: &Cache<'_>) {
        self.live_caches.fetch_sub(1, AcqRel);
        self.reset_large_bound();
        self.hand_over(Shared, sys, pages, c);
        self.collect(sys, pages, c);
        let sh = &self.shards[uz(c.get(C_SHARD)) % SHARDS];
        let warm = self.cool(sys, pages, c, self.keep_empty() * SLAB);
        pages.race_point(RacePoint::Parking);
        // The warm cache it displaces gives its empty slabs back and stays parked, cold.
        if let Some(w) = self.push_parked(sys, pages, sh, c, if warm { PARKED_WARM } else { PARKED }) {
            self.cool(sys, pages, &w, 0);
            self.push_parked(sys, pages, sh, &w, PARKED);
        }
    }

    /// Put cache `c` in `sh`'s pool, parked as `how`. Warmth is settled under the pool's lock,
    /// so only the head can be warm (D-3.33): a warm `c` takes the head and returns a warm head
    /// it displaces, taken out of the pool for cooling; a cold `c` goes below a warm head.
    fn push_parked<'p, S: Sys, P: Pages>(&self, sys: &S, pages: &'p P, sh: &Shard, c: &Cache<'_>, how: u64) -> Option<Cache<'p>> {
        let _g = sh.lock.lock(sys);
        c.set(C_PARKED, how);
        let head = self.cache_at(pages, sh.pool.load(Relaxed)).filter(|h| h.get(C_PARKED) == PARKED_WARM);
        match head {
            Some(h) if how != PARKED_WARM => {
                c.set(C_POOL, h.get(C_POOL));
                h.set(C_POOL, c.id());
                None
            }
            _ => {
                let displaced = head.inspect(|h| {
                    sh.pool.store(h.get(C_POOL), Relaxed);
                    h.set(C_POOL, 0);
                    h.set(C_PARKED, 0);
                });
                c.set(C_POOL, sh.pool.load(Relaxed));
                sh.pool.store(c.id(), Relaxed);
                displaced
            }
        }
    }

    // ------------------------------------------------------------------------- small blocks

    /// Slab `i`'s fixed-size head line in the segment at `base`.
    #[inline(always)]
    fn slab_line<P: Pages>(pages: &P, base: usize, i: usize) -> Option<&[AtomicU64; HEAD_WORDS]> {
        pages.words(base + HEADS + i * HEAD_WORDS * 8, HEAD_WORDS).first_chunk()
    }

    /// Compute the searched bitmap word count for a partially opened slab frontier.
    #[cold]
    #[inline(never)]
    fn front_end(head: &[AtomicU64; HEAD_WORDS], w: u64, front: usize, word: usize, words: usize) -> usize {
        let end = (front + word - 1).checked_div(word).unwrap_or(0).max(1).min(words);
        let new_front = end * word;
        if new_front != front {
            head[R_BITS].store(with_front(w, new_front), Release);
        }
        end
    }

    /// Make slab `s` (at index `i` in segment `seg_word = base | (seg + 1)`, with resolved head
    /// line `head`) the current slab of class `c` in cache `k`.
    #[inline(never)]
    fn make_current_at(k: &Cache<'_>, c: usize, s: u64, i: usize, seg_word: usize, head: &[AtomicU64; HEAD_WORDS]) {
        if c >= NCLASSES {
            return;
        }
        let base = seg_word & !(SEG - 1);
        let w = head[R_BITS].load(Acquire);
        let slab_base = base + META + i * SLAB;
        k.set_class(c, K_CUR, s + 1);
        k.set_class(c, K_REC, w64(base + bits_off(w)));
        k.set_class(c, K_BASE, w64(slab_base));
        k.set(slab_hint(slab_base), w64(slab_base) | w64(c));
        if k.class(c, K_REUSE) & !(SLAB64 - 1) == w64(slab_base) {
            k.set_class(c, K_REUSE, 0);
        }
        // The search stops at the slab's touched frontier, at least its first word.
        let words = blocks(c).div_ceil(64);
        let word = 64 * CLASSES[c];
        let front = uz(w >> FRONT_SHIFT);
        let end = if front == 0 {
            head[R_BITS].store(with_front(w, word), Release);
            1
        } else if front >= words * word {
            words
        } else {
            Self::front_end(head, w, front, word, words)
        };
        k.set_class(c, K_END, w64(end));
        let end_groups = end.div_ceil(1 << GROUP_SHIFT);
        let end_mask = if end_groups >= 64 { u64::MAX } else { (1u64 << end_groups) - 1 };
        let free = Self::unpack_free(head[R_USED].load(Relaxed), c) & end_mask;
        k.set_class(c, K_FREE, free);
        let hint = if free != 0 { uz(u64::from(free.trailing_zeros())) << GROUP_SHIFT } else { 0 };
        k.set_class(c, K_HINT, w64(hint));
        k.set(C_SEG, w64(seg_word));
    }

    /// Adopt an empty slab from a shard at already-resolved `(base, head)` for class `c` of
    /// cache `k`.
    fn adopt_at<P: Pages>(pages: &P, k: &Cache<'_>, c: usize, base: usize, head: &[AtomicU64; HEAD_WORDS]) {
        if c >= NCLASSES {
            return;
        }
        let w = head[R_BITS].load(Acquire);
        let Some(local) = pages.words(base + bits_off(w), BITMAP_WORDS).first_chunk::<BITMAP_WORDS>() else { return };
        let n = blocks(c);
        // An unowned slab's local bitmap is all zero (`release_slab`), so only the word holding
        // the last block is written: its bits past the last block read as allocated, and the
        // words past it are never read (D-3.15). Untouched bitmap pages stay unfaulted.
        debug_assert!(local[..n.div_ceil(64)].iter().all(|word| word.load(Relaxed) == 0));
        if !n.is_multiple_of(64) {
            local[(n / 64) & (BITMAP_WORDS - 1)].store(u64::MAX << (n % 64), Relaxed);
        }
        // The first allocation reads word 0 before it sets a bit: written here first, its page
        // faults once (a write) instead of twice (zero page, then copy).
        if n >= 64 {
            local[0].store(0, Relaxed);
        }
        // All-free group bits fit directly in the upper 32 bits (class 0's 64 bits fold to all 32).
        head[R_USED].store(Self::all_groups(c) << 32, Relaxed);
        head[R_LINKS].store(0, Relaxed);
        head[R_OWNER].store(k.id(), Release);
        // A remote bit left from an earlier owner must stay visible to the free fast paths
        // (D-3.16): the segment's flag is set before any remote bit of its slabs.
        if pages.words(base + SEG_REMOTE, 1).first().is_some_and(|word| word.load(Acquire) != 0) {
            k.set(C_REMOTE, 1);
        }
        // The home shard is the segment's, whichever shard handed the slab out.
        let home = pages.words(base, 1).first().map_or(0, |word| uz(word.load(Acquire)).saturating_sub(1));
        head[R_HEAD].store(rec(c, home, 0), Release);
        head[R_DESC].store((w64(c) + 1) | (MAGIC[c] << 8) | (w64(CLASSES[c]) << 45), Release);
    }

    /// Reuse the freed block cached in `K_REUSE` for class `c` without switching current slabs.
    /// When `respect_front` is true, yields to `refill`'s frontier growth while the current slab
    /// still has unopened bitmap words.
    #[inline(never)]
    fn take_reuse<P: Pages>(pages: &P, k: &Cache<'_>, c: usize, respect_front: bool) -> Option<Block> {
        if respect_front && k.class(c, K_CUR) != 0 && uz(k.class(c, K_END)) < blocks(c).div_ceil(64) {
            return None;
        }
        let addr = uz(k.class(c, K_REUSE));
        if addr == 0 {
            return None;
        }
        k.set_class(c, K_REUSE, 0);
        let base = addr & !(SEG - 1);
        let within = addr - base - META;
        let si = within >> SLAB_SHIFT;
        let head = pages.words(base + HEADS + si * HEAD_WORDS * 8, HEAD_WORDS);
        let (magic, csize, n) = FREE_VIEW[c & 63];
        let rel = w64(within & (SLAB - 1));
        let q = (rel * magic) >> 40;
        if q >= u64::from(n) {
            return None;
        }
        let ra = base + bits_off(head[R_BITS].load(Relaxed));
        let r = Self::record_words(pages, ra)?;
        let (j, b) = bit(uz(q));
        let j = j & (BITMAP_WORDS - 1);
        let v = r.local[j].load(Relaxed);
        if v & b != 0 || (k.remote_any() && r.remote_has(j, b)) {
            return None;
        }
        r.local[j].store(v | b, Relaxed);
        let uw = head[R_USED].load(Relaxed);
        let used = (uw & USED_MASK) + 1;
        head[R_USED].store(if used == u64::from(n) { used } else { (uw & !USED_MASK) | used }, Relaxed);
        Some(Block { addr, usable: uz(u64::from(csize)), zeroed: false })
    }

    /// Ensure a slab referenced only by `K_REUSE` is listed on `K_PARTIAL` before parking.
    #[cold]
    #[inline(never)]
    fn flush_reuse<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, addr: usize) {
        let base = addr & !(SEG - 1);
        let si = (addr - base - META) >> SLAB_SHIFT;
        let head = pages.words(base + HEADS + si * HEAD_WORDS * 8, HEAD_WORDS);
        if head[R_LINKS].load(Relaxed) & LISTED == 0
            && let Some((idx, _)) = self.find_seg(pages, addr)
        {
            self.list_head(pages, k, c, w64(idx * SLABS + si), head);
        }
    }

    /// Allocate a block of class `c` from cache `k`. Inline in both callers: `alloc_slow` runs it at
    /// every program's start-up, where a call of its own costs instructions.
    #[inline(always)]
    fn alloc_small<S: Sys, P: Pages>(&self, sys: &S, pages: &P, k: &Cache<'_>, c: usize) -> Option<Block> {
        if c >= NCLASSES {
            return None;
        }
        loop {
            if k.class(c, K_CUR) != 0
                && let Some(b) = Self::take_current(pages, k, c)
            {
                return Some(b);
            }
            if k.class(c, K_REUSE) != 0
                && let Some(b) = Self::take_reuse(pages.general(), k, c, true)
            {
                return Some(b);
            }
            self.refill(sys, pages, k, c)?;
        }
    }

    /// Dispatch a large allocation across threading modes out of line so both mode instantiations
    /// stay out of start-up text.
    #[cold]
    #[inline(never)]
    fn alloc_large_dispatch<S: Sys, P: Pages>(&self, sys: &S, pages: &P, k: Option<&Cache<'_>>, size: usize, align: usize) -> Option<Block> {
        crate::with_mode!(m => self.alloc_large(m, sys, pages, k, size, align))
    }

    /// [`Heap::alloc_small`] of class `c` found no block: a freed block of a class above
    /// ([`Heap::spill`]) when `c` holds the spill hint, else a new slab; failing those, a mapping
    /// of its own. Out of line, so that the refill that takes a slab carries nothing of the spill.
    // TIER(Heap::alloc_small): its cold side; cbench_malloc rows +0.0 instr/call, a spilled malloc 655 (D-3.34).
    #[cold]
    #[inline(never)]
    fn alloc_small_failed<S: Sys, P: Pages>(&self, sys: &S, pages: &P, k: Option<&Cache<'_>>, size: usize, align: usize) -> Option<Block> {
        if let (Some(k), Some(c)) = (k, class_for(size, align))
            && k.class(c, K_PARTIAL) & SPILL_HINT != 0
        {
            if let Some(b) = self.spill(pages, k, c, align) {
                return Some(b);
            }
            // Set again when a class above lists a slab.
            k.set_class(c, K_PARTIAL, k.class(c, K_PARTIAL) & !SPILL_HINT);
            if let Some(b) = self.alloc_small(sys, pages, k, c) {
                return Some(b);
            }
        }
        // No slab (a segment does not fit, as under a small address-space limit, T14): the block
        // gets a mapping of its own, as a large block does.
        self.alloc_large_dispatch(sys, pages, k, size, align)
    }

    /// The lowest free block below the touched frontier of the current slab of class `c`
    /// (present), or `None`: it is full there.
    #[inline(always)]
    fn take_current<P: Pages>(pages: &P, k: &Cache<'_>, c: usize) -> Option<Block> {
        let m = k.class(c, K_FREE);
        if m == 0 {
            return None;
        }
        let local = pages.words(uz(k.class(c, K_REC)), BITMAP_WORDS).first_chunk::<BITMAP_WORDS>()?;
        // The lowest free block wins, so the slab stays compact (D-3.16).
        let (j, v) = k.free_word(c, m, local)?;
        let b = (!v).trailing_zeros();
        let j = j & (BITMAP_WORDS - 1);
        local[j].store(v | v.wrapping_add(1), Relaxed);
        k.set_class(c, K_HINT, w64(j));
        let i = j * 64 + uz(u64::from(b));
        Some(Block { addr: uz(k.class(c, K_BASE)) + i * CLASSES[c], usable: CLASSES[c], zeroed: false })
    }

    /// Count live bits in a partially full current slab when retiring it.
    #[cold]
    #[inline(never)]
    fn live_bits_current<P: Pages>(pages: &P, k: &Cache<'_>, c: usize) -> usize {
        let local = pages.words(uz(k.class(c, K_REC)), BITMAP_WORDS);
        let n = blocks(c);
        let words = n.div_ceil(64).min(BITMAP_WORDS);
        let end = uz(k.class(c, K_END)).min(words);
        let set: usize = local.iter().take(end).map(|w| uz(u64::from(w.load(Relaxed).count_ones()))).sum();
        if end == words { set.saturating_sub(words * 64 - n) } else { set }
    }

    /// The current slab of class `c`, if any, stops being current, with every block counted in
    /// its use count (some may be pending remote frees, which stay counted there until
    /// collected); a free will list it again.
    #[inline(always)]
    fn retire_current<P: Pages>(pages: &P, k: &Cache<'_>, c: usize) {
        if k.class(c, K_CUR) != 0 {
            Self::retire_slab(pages, k, c);
        }
    }

    /// Out-of-line body of [`Heap::retire_current`], keeping start-up `refill` (where `K_CUR`
    /// is zero) compact.
    #[cold]
    #[inline(never)]
    fn retire_slab<P: Pages>(pages: &P, k: &Cache<'_>, c: usize) {
        if c >= NCLASSES {
            return;
        }
        let slab_base = uz(k.class(c, K_BASE));
        let h = slab_hint(slab_base);
        if k.get(h) == (w64(slab_base) | w64(c)) {
            k.set(h, 0);
        }
        let seg_base = slab_base & !(SEG - 1);
        let si = (slab_base - seg_base - META) >> SLAB_SHIFT;
        let head = pages.words(seg_base + HEADS + si * HEAD_WORDS * 8, HEAD_WORDS);
        let free = k.class(c, K_FREE);
        let words = blocks(c).div_ceil(64).min(BITMAP_WORDS);
        let end = uz(k.class(c, K_END)).min(words);
        if free == 0 && end == words {
            head[R_USED].store(w64(blocks(c)), Relaxed);
        } else {
            let used = Self::live_bits_current(pages, k, c);
            head[R_USED].store(Self::pack_used(w64(used), free, c), Relaxed);
        }
        k.set_class(c, K_CUR, 0);
        k.set_class(c, K_REC, 0);
    }

    /// Each empty current slab of parked cache `k`, in class order, stays current if its touched
    /// bytes fit in what is left of `budget`, so its next thread adopts it warm; every other one
    /// goes back to its shard, which discards those past its kept count. A current slab with live
    /// blocks is listed for the cache's next thread, which collects it first. Returns whether an
    /// empty slab stayed (D-3.33).
    #[cold]
    #[inline(never)]
    fn cool<S: Sys, P: Pages>(&self, sys: &S, pages: &P, k: &Cache<'_>, budget: usize) -> bool {
        let (mut left, mut warm) = (budget, false);
        for c in 0..NCLASSES {
            let q = uz(k.class(c, K_REUSE));
            if q != 0 {
                k.set_class(c, K_REUSE, 0);
                self.flush_reuse(pages, k, c, q);
            }
            let Some(s) = k.class(c, K_CUR).checked_sub(1) else { continue };
            if Self::live_bits(k, self.record(pages, s), c) == 0 && Self::touched(k, c) <= left {
                left -= Self::touched(k, c);
                warm = true;
                continue;
            }
            Self::retire_current(pages, k, c);
            let used = self.head_of(pages, s)[R_USED].load(Relaxed) & USED_MASK;
            self.after_free(sys, pages, k, c, s, used);
        }
        warm
    }

    /// Bytes of blocks below the touched frontier of the current slab of class `c` in `k`.
    fn touched(k: &Cache<'_>, c: usize) -> usize {
        (uz(k.class(c, K_END)) * 64 * CLASSES[c]).min(SLAB)
    }

    /// [`Heap::refill`] of class `c` found no slab of the class with a free block and would take
    /// a new one: a written free block of one of the two classes above serves the request
    /// instead, if its size is a multiple of `align` (D-3.34). Only a class with a partial slab
    /// gives (freed space past its current slab), so a class whose current slab merely churns
    /// never keeps `c` on this path. Taken from that class's current slab, else from its partial
    /// slab made current there; never from words not yet opened. Looks no deeper than a class's
    /// current slab, its list head and the slab after it, so `None` (the caller then clears the
    /// hint) can leave written free blocks listed further down: a known limit (D-3.34).
    #[cold]
    #[inline(never)]
    fn spill<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, align: usize) -> Option<Block> {
        for (d, &size) in CLASSES.iter().enumerate().take(c + 3).skip(c + 1) {
            if size & (align.max(ALIGN) - 1) != 0 {
                continue;
            }
            if k.class(d, K_PARTIAL) & LINK_MASK == 0 && k.class(d, K_REUSE) == 0 {
                continue;
            }
            if k.class(d, K_CUR) != 0
                && let Some(b) = Self::take_current(pages, k, d)
            {
                return Some(b);
            }
            // The listed slab made current may be one `reuse_partial` listed, with nothing written
            // free: a second pass then switches it, by `reuse_partial`, for the next partial slab.
            for _ in 0..2 {
                let Some(p) = (k.class(d, K_PARTIAL) & LINK_MASK).checked_sub(1) else { break };
                match k.class(d, K_CUR).checked_sub(1) {
                    // Words still to open: the partial slab only on `reuse_partial`'s terms.
                    Some(s) if uz(k.class(d, K_END)) < blocks(d).div_ceil(64) => {
                        if !self.reuse_partial(pages, k, d, s) {
                            break;
                        }
                    }
                    _ => {
                        Self::retire_current(pages, k, d);
                        self.promote_partial(pages, k, d, p);
                    }
                }
                if let Some(b) = Self::take_current(pages, k, d) {
                    return Some(b);
                }
            }
            if k.class(d, K_REUSE) != 0
                && let Some(b) = Self::take_reuse(pages.general(), k, d, false)
            {
                return Some(b);
            }
        }
        None
    }

    /// [`Heap::refill`] found no free block below the touched frontier of slab `s`, the current
    /// slab of class `c`, and the class has a partial slab: make that
    /// slab current if at least a bitmap word of its blocks below its own frontier is free,
    /// and list `s`. A program whose live blocks come and go (fts's directory entries in `du`)
    /// then reuses blocks it has already written before it writes fresh pages; filling the
    /// current slab to its end first touched every page of four slabs for about 2800 live
    /// 288-byte blocks. The word of free blocks a switch needs keeps a pattern that frees one
    /// block into the other slab per allocation from switching on every call. False: nothing
    /// changed. Cold and apart from `refill`: a program that never has two slabs of a class
    /// never runs or touches it.
    #[cold]
    #[inline(never)]
    fn reuse_partial<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, s: u64) -> bool {
        let Some(p) = (k.class(c, K_PARTIAL) & LINK_MASK).checked_sub(1) else { return false };
        let pr = self.head_of(pages, p);
        let opened = uz(pr[R_BITS].load(Relaxed) >> FRONT_SHIFT).div_ceil(CLASSES[c]).min(blocks(c));
        if opened.saturating_sub(uz(pr[R_USED].load(Relaxed) & USED_MASK)) < 64 {
            return false;
        }
        Self::retire_current(pages, k, c);
        self.promote_partial(pages, k, c, p);
        self.list(pages, k, c, s);
        true
    }

    /// [`Heap::refill`] of class `c` whose current slab `s` is full only up to its touched
    /// frontier, `end` bitmap words: the class's partial slab when it has a word of written free
    /// blocks ([`Heap::reuse_partial`]), else `s`'s next word. Apart from `refill`, which every
    /// program runs at its first allocation of a class (start-up text): this runs only once a
    /// slab's opened words are full, so its bytes stay out of the start-up windows (inlining
    /// grows `refill` by ~410 bytes).
    #[cold]
    #[inline(never)]
    fn grow_in_place<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, s: u64, end: usize) {
        if k.class(c, K_PARTIAL) & LINK_MASK == 0 || !self.reuse_partial(pages, k, c, s) {
            let bits = &self.head_of(pages, s)[R_BITS];
            bits.store(with_front(bits.load(Relaxed), (end + 1) * 64 * CLASSES[c]), Release);
            k.set_class(c, K_END, w64(end + 1));
            k.set_class(c, K_FREE, k.class(c, K_FREE) | 1u64 << ((end >> GROUP_SHIFT) & 63));
        }
    }

    /// Pop the head partial slab `s` of class `c` and make it current in one segment lookup.
    #[inline(never)]
    fn promote_partial<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, s: u64) {
        let (seg, i) = (uz(s / w64(SLABS)), uz(s % w64(SLABS)));
        let base = self.seg_base(pages, seg);
        let Some(head) = Self::slab_line(pages, base, i) else { return };
        let next = head[R_LINKS].load(Relaxed) & LINK_MASK;
        k.set_class(c, K_PARTIAL, (k.class(c, K_PARTIAL) & SPILL_HINT) | next);
        if let Some(n) = next.checked_sub(1) {
            let nh = self.head_of(pages, n);
            let nl = nh[R_LINKS].load(Relaxed);
            nh[R_LINKS].store(nl & !(LINK_MASK << 31), Relaxed);
        }
        head[R_LINKS].store(0, Relaxed);
        Self::make_current_at(k, c, s, i, base | (seg + 1), head);
    }

    /// The current slab of class `c` is full (or absent): make another current. Pending
    /// slabs first, then the cache's partial slabs, then an empty slab from the shard. A
    /// current slab full only up to its touched frontier opens its next word instead, or makes
    /// way for a partial slab ([`Heap::reuse_partial`]). `None`: no memory, or `c` has no partial
    /// slab but holds the spill hint ([`Heap::alloc_small_failed`] decides).
    #[cold]
    #[inline(never)]
    fn refill<S: Sys, P: Pages>(&self, sys: &S, pages: &P, k: &Cache<'_>, c: usize) -> Option<()> {
        if c >= NCLASSES {
            return None;
        }
        // Full only up to its touched frontier: the class's partial slab when it has a word of
        // written free blocks, else the current slab's next word.
        if let Some(s) = k.class(c, K_CUR).checked_sub(1) {
            let end = uz(k.class(c, K_END));
            if end < blocks(c).div_ceil(64) {
                self.grow_in_place(pages, k, c, s, end);
                return Some(());
            }
        }
        Self::retire_current(pages, k, c);
        if k.w[C_PENDING].load(Acquire) != 0 {
            self.collect(sys, pages, k);
        }
        // The one test a class without partial slabs pays: the spill hint shares the word.
        let p = k.class(c, K_PARTIAL);
        if p != 0 {
            let s = (p & LINK_MASK).checked_sub(1)?;
            self.promote_partial(pages, k, c, s);
            return Some(());
        }
        let shard = self.shard_of(pages);
        let s = {
            let own = {
                let _g = self.shards[shard].lock.lock(sys);
                self.take_slab(sys, pages, shard).inspect(|&s| self.place_bits(pages, s, c))
            };
            own.or_else(|| self.take_elsewhere(sys, pages, shard, c))?
        };
        let (seg, i) = (uz(s / w64(SLABS)), uz(s % w64(SLABS)));
        let base = self.seg_base(pages, seg);
        let head = Self::slab_line(pages, base, i)?;
        Self::adopt_at(pages, k, c, base, head);
        Self::make_current_at(k, c, s, i, base | (seg + 1), head);
        Some(())
    }

    /// Collect the remote frees of every pending slab of cache `k`.
    #[cold]
    #[inline(never)]
    fn collect<S: Sys, P: Pages>(&self, sys: &S, pages: &P, k: &Cache<'_>) {
        if k.w[C_PENDING].load(Acquire) == 0 {
            return;
        }
        let mut next = k.w[C_PENDING].swap(0, AcqRel);
        while let Some(s) = next.checked_sub(1) {
            let r = self.record(pages, s);
            next = r.head[R_PENDING].load(Acquire);
            // Dequeued before the scan (its link already read): a remote free whose bit this scan
            // misses sets QUEUED after its bit, finds it clear and queues the slab again; one
            // that set QUEUED before this clear set its bit before it too, and the scan sees it.
            r.head[R_REMOTE].fetch_and(!QUEUED, AcqRel);
            if r.head[R_OWNER].load(Relaxed) != k.id() {
                continue; // never expected: pushes go to the owner
            }
            let Some(c) = rec_class(r.head[R_HEAD].load(Relaxed)) else { continue };
            let mut freed = 0u64;
            let mut gbits = 0u64;
            // Only the words holding blocks can have remote bits (D-3.15: untouched pages stay so).
            let words = blocks(c).div_ceil(64).min(BITMAP_WORDS);
            for j in 0..words {
                let got = r.remote[j].load(Acquire);
                if got == 0 {
                    continue;
                }
                let local = r.local[j].load(Relaxed);
                // A bit set remotely for a block that is not live locally was a racing double
                // free; ignoring it keeps the counts right.
                let hit = got & local;
                r.local[j].store(local & !hit, Relaxed);
                // The local bits are cleared before the remote ones (a release): a reader of the
                // statistics that no longer sees a remote bit sees its local bit cleared, so a
                // collected block never reads as in use (`stats`). Bits set meanwhile stay for
                // the next collection (their free pushed the slab again).
                r.remote[j].fetch_and(!got, AcqRel);
                if hit != 0 {
                    gbits |= Self::used_group_bit(j, c);
                    freed += u64::from(hit.count_ones());
                }
            }
            if k.class(c, K_CUR) == s + 1 {
                // Its bitmap is the count; every group may have a free block again.
                k.all_free(c);
                continue;
            }
            let uw = r.head[R_USED].load(Relaxed);
            let old_used = uw & USED_MASK;
            let used = old_used - freed.min(old_used);
            r.head[R_USED].store(((uw & !USED_MASK) | gbits) | used, Relaxed);
            self.after_free(sys, pages, k, c, s, used);
        }
    }

    /// Bookkeeping after blocks of slab `s` (class `c`, owned by `k`) were freed, leaving `used`.
    fn after_free<S: Sys, P: Pages>(&self, sys: &S, pages: &P, k: &Cache<'_>, c: usize, s: u64, used: u64) {
        let head = self.head_of(pages, s);
        if k.class(c, K_CUR) == s + 1 {
            if used == 0 {
                k.all_free(c);
            }
            return;
        }
        let listed = head[R_LINKS].load(Relaxed) & LISTED != 0;
        if used == 0 && head[R_REMOTE].load(Acquire) == 0 {
            let q = k.class(c, K_REUSE);
            if q != 0 && (q & !(SLAB64 - 1)) == w64(self.slab_base(pages, s)) {
                k.set_class(c, K_REUSE, 0);
            }
            if listed {
                self.unlist(pages, k, c, s);
            }
            self.release_slab(sys, pages, s);
        } else if !listed {
            self.list_head(pages, k, c, s, head);
        }
    }

    /// Release or list a non-current slab whose local use count just dropped to zero.
    #[cold]
    #[inline(never)]
    fn after_free_empty<S: Sys, P: Pages>(&self, sys: &S, pages: &P, k: &Cache<'_>, c: usize, s: u64, head: &[AtomicU64]) {
        let listed = head[R_LINKS].load(Relaxed) & LISTED != 0;
        if head[R_REMOTE].load(Acquire) == 0 {
            if listed {
                self.unlist(pages, k, c, s);
            }
            self.release_slab(sys, pages, s);
        } else if !listed {
            self.list_head(pages, k, c, s, head);
        }
    }

    #[inline(always)]
    fn set_spill_hint(k: &Cache<'_>, c: usize) {
        for b in c.saturating_sub(2)..c {
            k.set_class(b, K_PARTIAL, k.class(b, K_PARTIAL) | SPILL_HINT);
        }
    }

    // TIER(Heap::list): partial-list insertion reusing an already-resolved slab head.
    #[inline(never)]
    fn list_head<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, s: u64, head_words: &[AtomicU64]) {
        let word = k.class(c, K_PARTIAL);
        let head = word & LINK_MASK;
        head_words[R_LINKS].store(LISTED | head, Relaxed);
        if let Some(h) = head.checked_sub(1) {
            let hh = self.head_of(pages, h);
            let l = hh[R_LINKS].load(Relaxed);
            hh[R_LINKS].store((l & !(LINK_MASK << 31)) | ((s + 1) << 31), Relaxed);
        } else {
            // The class has freed space past its current slab: the two classes below may spill.
            Self::set_spill_hint(k, c);
        }
        k.set_class(c, K_PARTIAL, (word & SPILL_HINT) | (s + 1));
    }

    fn list<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, s: u64) {
        let head_words = self.head_of(pages, s);
        self.list_head(pages, k, c, s, head_words);
    }

    fn unlist<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, s: u64) {
        let head_words = self.head_of(pages, s);
        let l = head_words[R_LINKS].load(Relaxed);
        let (next, prev) = (l & LINK_MASK, (l >> 31) & LINK_MASK);
        if let Some(p) = prev.checked_sub(1) {
            let ph = self.head_of(pages, p);
            let pl = ph[R_LINKS].load(Relaxed);
            ph[R_LINKS].store((pl & !LINK_MASK) | next, Relaxed);
        } else {
            k.set_class(c, K_PARTIAL, (k.class(c, K_PARTIAL) & SPILL_HINT) | next);
        }
        if let Some(n) = next.checked_sub(1) {
            let nh = self.head_of(pages, n);
            let nl = nh[R_LINKS].load(Relaxed);
            nh[R_LINKS].store((nl & !(LINK_MASK << 31)) | (prev << 31), Relaxed);
        }
        head_words[R_LINKS].store(0, Relaxed);
    }

    // ------------------------------------------------------------------------- the API

    /// Allocate `size` bytes aligned to `align` (a power of two; at least [`ALIGN`] is applied)
    /// through the calling thread's cache. `None` without memory or above `PTRDIFF_MAX`.
    /// Always inlined: the fast path is a few instructions, and the C entry points (which test
    /// the debugging word first) must keep it in their own body (P6).
    #[inline(always)]
    pub fn alloc<S: Sys, P: Pages>(&self, a: Alloc<'_>, sys: &S, pages: &P, size: usize, align: usize) -> Option<Block> {
        if let Some(b) = Self::alloc_fast(a, pages, size, align) {
            return Some(b);
        }
        self.alloc_slow(a, sys, pages.general(), size, align)
    }

    /// [`Heap::alloc`]'s fast path alone: a block from the current slab's hint word, or `None`
    /// with nothing changed (then [`Heap::alloc_slow`] decides). Separate so that `malloc` can
    /// tail-call the slow path and its fast path needs no stack frame.
    #[inline(always)]
    pub fn alloc_fast<P: Pages>(_: Alloc<'_>, pages: &P, size: usize, align: usize) -> Option<Block> {
        if align <= ALIGN && size <= FORECAST_CAP {
            // The common sizes: their classes are below 32 (asserted with
            // `FORECAST_CAP`), so with the mask the cache-word and class-table indexes of the
            // hint path need no bounds checks. The index is at most 64, inside `SMALL_CLASS`.
            let c = usize::from(SMALL_CLASS[(size + 15) >> 4]) & 31;
            if let Some(k) = Self::own_cache(pages) && let Some(b) = Self::alloc_hint(pages, &k, c) {
                return Some(b);
            }
        } else if let Some(c) = class_for(size, align) {
            // The fast path: a free bit in the current slab's hint word.
            if let Some(k) = Self::own_cache(pages) && let Some(b) = Self::alloc_hint(pages, &k, c) {
                return Some(b);
            }
        }
        None
    }

    /// The step after [`Heap::alloc_fast`] for a common size (`size <= FORECAST_CAP`, default
    /// alignment) whose hint word is full: the lowest free block of the current slab's groups
    /// that may have one (D-3.16), or `None` (the slab is full or absent: the slow path
    /// refills). Kept separate from the fast path so `malloc`'s fast path stays frameless;
    /// `malloc_general`, which the fast path tail-calls, runs it first instead of paying the full
    /// slow-path entry (cache lookup, class search) per miss.
    #[inline(always)]
    pub fn alloc_group<P: Pages>(_: Alloc<'_>, pages: &P, size: usize) -> Option<Block> {
        if size > FORECAST_CAP {
            return None;
        }
        // As in `alloc_fast`: the class is below 32 and the index inside `SMALL_CLASS`.
        let c = usize::from(SMALL_CLASS[(size + 15) >> 4]) & 31;
        let k = Self::own_cache(pages)?;
        if k.class(c, K_CUR) != 0
            && let Some(b) = Self::take_current(pages, &k, c)
        {
            return Some(b);
        }
        if k.class(c, K_REUSE) != 0 {
            return Self::take_reuse(pages.general(), &k, c, true);
        }
        None
    }

    /// A block of class `c` from the word of the current slab that cache `k` searches first.
    /// Always inlined: out of line, the `Option<Block>` round-trips through memory and `malloc`
    /// re-tests its discriminant, adding about a tenth of a warm alloc/free pair.
    #[inline(always)]
    fn alloc_hint<'p, P: Pages>(pages: &'p P, k: &Cache<'p>, c: usize) -> Option<Block> {
        let rec = uz(k.class(c, K_REC));
        if rec == 0 { return None; }
        let local = pages.words(rec, BITMAP_WORDS).first_chunk::<BITMAP_WORDS>()?;
        // A valid hint is a bitmap word index; the mask only keeps a corrupt one in the bitmap.
        let j = uz(k.class(c, K_HINT)) & (BITMAP_WORDS - 1);
        let v = local[j].load(Relaxed);
        if v == u64::MAX { return None; }
        // Setting the lowest clear bit via `v | (v + 1)` avoids waiting for `bsf(~v)` before storing.
        local[j].store(v | v.wrapping_add(1), Relaxed);
        let i = j * 64 + uz(u64::from((!v).trailing_zeros()));
        Some(Block { addr: uz(k.class(c, K_BASE)) + i * CLASSES[c], usable: CLASSES[c], zeroed: false })
    }

    /// Allocate a *secure* block (D-X.11): `size` bytes aligned to `align` (a power of two), in
    /// a fresh mapping of its own (so at least page-aligned) that reads as zero and is kept out
    /// of core dumps where the kernel allows. When it is released, by [`Heap::free`] or by
    /// [`Heap::resize`] moving it, its whole mapping is zeroed through [`Pages::wipe`] and then
    /// unmapped; [`Heap::resize`] keeps it secure. `None` without memory, above
    /// `PTRDIFF_MAX`, or for an alignment that is not a power of two.
    pub fn alloc_secure<S: Sys, P: Pages>(&self, _: Alloc<'_>, sys: &S, pages: &P, size: usize, align: usize) -> Option<Block> {
        if size > MAX_REQUEST || !align.is_power_of_two() {
            return None;
        }
        let len = size.max(1).checked_next_multiple_of(PAGE)?;
        let shard = Self::own_cache(pages).map_or(0, |k| uz(k.get(C_SHARD)));
        crate::with_mode!(m => self.map_large(m, sys, pages, len, align, shard, SECURE))
    }

    /// [`Heap::alloc`] past its fast path.
    #[inline(never)]
    pub fn alloc_slow<S: Sys, P: Pages>(&self, a: Alloc<'_>, sys: &S, pages: &P, size: usize, align: usize) -> Option<Block> {
        self.alloc_slow_cached(a, sys, pages, size, align, pages.cache_word())
    }

    /// [`Heap::alloc_slow`] using an already-read calling-thread cache address (`0` if none yet).
    // TIER(Heap::alloc_slow): slow-path allocation reusing the caller's thread-cache word.
    #[inline(never)]
    pub fn alloc_slow_cached<S: Sys, P: Pages>(&self, _: Alloc<'_>, sys: &S, pages: &P, size: usize, align: usize, cache_addr: usize) -> Option<Block> {
        if size > MAX_REQUEST || !align.is_power_of_two() {
            return None;
        }
        let k = self.cache_from(sys, pages, cache_addr);
        match class_for(size, align) {
            Some(c) => {
                if let Some(b) = k.as_ref().and_then(|k| self.alloc_small(sys, pages, k, c)) {
                    return Some(b);
                }
                self.alloc_small_failed(sys, pages, k.as_ref(), size, align)
            }
            None => self.alloc_large_dispatch(sys, pages, k.as_ref(), size, align),
        }
    }

    /// Where the block at `addr` would be. Lock-free: a slab's class does not change while it
    /// has a live block.
    #[inline]
    fn locate<P: Pages>(&self, pages: &P, addr: usize) -> Result<Loc, Misuse> {
        let Some((idx, base)) = self.find_seg(pages, addr) else { return Ok(Loc::Large) };
        Self::locate_in(pages, idx, base, addr)
    }

    /// [`Heap::locate`] for an address inside the registered segment `idx` at `base`.
    #[inline]
    fn locate_in<P: Pages>(pages: &P, idx: usize, base: usize, addr: usize) -> Result<Loc, Misuse> {
        let Some((_, class, q, i)) = Self::block_in(pages, idx, base, addr)? else { return Ok(Loc::Large) };
        // The slot is written before the descriptor (`place_bits`, `adopt`), so the acquire in
        // `block_in` covers it.
        let ra = base + bits_off(pages.words(base + HEADS + i * HEAD_WORDS * 8 + R_BITS * 8, 1)[0].load(Relaxed));
        Ok(Loc::Small(ra, class, q, i))
    }

    /// The small block at `addr` inside the registered segment `idx` at `base`, from its slab's
    /// descriptor alone: (slab id, class, index in the slab, the slab's index in the segment), or
    /// `None` when no cache owns the slab. [`Heap::locate_in`] adds the bitmap slot; the segment
    /// free path does without it (its slab is the cache's current one, whose slot the cache holds).
    #[inline]
    fn block_in<P: Pages>(pages: &P, idx: usize, base: usize, addr: usize) -> Result<Option<(u64, usize, usize, usize)>, Misuse> {
        let within = (addr - base).checked_sub(META).ok_or(Misuse::InvalidPointer)?;
        let i = within >> SLAB_SHIFT;
        if i >= SLABS {
            return Err(Misuse::InvalidPointer);
        }
        let slab = w64(idx * SLABS + i);
        let d = pages.words(base + HEADS + i * HEAD_WORDS * 8 + R_DESC * 8, 1)[0].load(Acquire);
        // No cache owns the slab: no small block lives there, and the address may be past the
        // segment's mapped part, where another mapping, a large block's
        // too, can sit. The large table decides (an invalid pointer is not found there either).
        let Some(class) = uz(d & 0xff).checked_sub(1) else { return Ok(None) };
        let (magic, size) = ((d >> 8) & ((1 << 37) - 1), d >> 45);
        let rel = w64(within & (SLAB - 1));
        let q = (rel * magic) >> 40;
        if q * size != rel || class >= CLASSES.len() || uz(q) >= blocks(class) {
            return Err(Misuse::InvalidPointer);
        }
        Ok(Some((slab, class, uz(q), i)))
    }

    /// Blocks of `k`'s current class-`c` slab, whose record is `r`, marked allocated in its
    /// local bitmap (in use, or freed remotely and not yet collected).
    fn live_bits(k: &Cache<'_>, r: Rec<'_>, c: usize) -> usize {
        // Only the searched words (`K_END`) can hold a live block. Bits past the last block are
        // always set (`adopt`): they count only when the last word is among those words.
        let n = blocks(c);
        let words = n.div_ceil(64).min(BITMAP_WORDS);
        let end = uz(k.class(c, K_END)).min(words);
        let set: usize = r.local.iter().take(end).map(|w| uz(u64::from(w.load(Relaxed).count_ones()))).sum();
        if end == words { set.saturating_sub(words * 64 - n) } else { set }
    }

    fn is_live(r: Rec<'_>, i: usize) -> bool {
        let (j, b) = bit(i);
        r.local[j].load(Acquire) & b != 0 && !r.remote_has(j, b, Acquire)
    }

    /// Release the block at `addr`: into the calling thread's own slab directly, or as a remote
    /// free to the slab's owner. Always inlined, as [`Heap::alloc`].
    #[inline(always)]
    pub fn free<S: Sys, P: Pages>(&self, sys: &S, pages: &P, addr: usize) -> Result<(), Misuse> {
        if Self::free_fast(pages, addr) {
            return Ok(());
        }
        self.free_slow(sys, pages.general(), addr)
    }

    /// [`Heap::free`]'s fast path alone: true if the block at `addr` was released (a live block
    /// of the calling thread's current slab, in the segment the cache last took a slab from);
    /// false leaves everything unchanged for [`Heap::free_slow`]. Separate so that `free` can
    /// tail-call the slow path and its fast path needs no stack frame.
    #[inline(always)]
    pub fn free_fast<P: Pages>(pages: &P, addr: usize) -> bool {
        Self::free_hint(pages, addr) || Self::free_seg(pages, addr)
    }

    /// The first half of [`Heap::free_fast`]: a block of a current slab found through the
    /// cache's slab hint. Uses few registers so `free` inlines only this half without saving any
    /// callee-saved register; [`Heap::free_seg`] runs out of line after it.
    #[inline(always)]
    pub fn free_hint<P: Pages>(pages: &P, addr: usize) -> bool {
        if let Some(k) = Self::own_cache(pages) {
            // A slab hint: a current slab of the cache, its class known.
            let last = k.get(slab_hint(addr));
            if last != 0 && (w64(addr) ^ last) < SLAB64 {
                let c = uz(last & 63);
                let off = w64(addr & (SLAB - 1));
                let (magic, size, n) = FREE_VIEW[c];
                let q = (off * magic) >> 40;
                if q < u64::from(n) && q * u64::from(size) == off && c < CLASSES.len() {
                    let Some(r) = Self::record_words(pages, uz(k.class(c, K_REC))) else { return false };
                    let (j, b) = bit(uz(q));
                    // `q < n` keeps `j` in the bitmap; the mask lets the compiler see it.
                    let j = j & (BITMAP_WORDS - 1);
                    let v = r.local[j].load(Relaxed);
                    // The cache's remote flag first (D-3.16): one compare while no remote free
                    // ever reached a slab of this cache.
                    if v & b != 0 && !(k.remote_any() && r.remote_has(j, b)) {
                        r.local[j].store(v & !b, Relaxed);
                        k.freed_into(c, j, v == u64::MAX);
                        return true;
                    }
                }
            }
        }
        false
    }

    /// The second half of [`Heap::free_fast`]: a block of a current slab in the segment the
    /// cache last took a slab from, found through the segment (the slab hint missed).
    #[inline(always)]
    pub fn free_seg<P: Pages>(pages: &P, addr: usize) -> bool {
        if let Some(k) = Self::own_cache(pages) {
            let seg = uz(k.get(C_SEG));
            if seg != 0 && seg & !(SEG - 1) == addr & !(SEG - 1) && let Ok(Some((s, c, i, _))) = Self::block_in(pages, (seg & (SEG - 1)) - 1, addr & !(SEG - 1), addr) && k.class(c, K_CUR) == s + 1 {
                // A current slab's bitmap is the cache's record address (`make_current`; the
                // slot does not change while a cache owns the slab): no slot load (D-3.32).
                let ra = uz(k.class(c, K_REC));
                let Some(r) = Self::record_words(pages, ra) else { return false };
                let (j, b) = bit(i);
                // `block_in` keeps `i` below the slab's block count, so `j` is in the bitmap;
                // the mask lets the compiler see it (no bounds check, no panic call).
                let j = j & (BITMAP_WORDS - 1);
                let v = r.local[j].load(Relaxed);
                if v & b != 0 && !(k.remote_any() && r.remote_has(j, b)) {
                    r.local[j].store(v & !b, Relaxed);
                    k.set(slab_hint(addr), w64(addr & !(SLAB - 1)) | w64(c));
                    k.freed_into(c, j, v == u64::MAX);
                    return true;
                }
            }
        }
        false
    }

    /// [`Heap::free`] past its fast path (the registry lookup, other slabs, remote and large
    /// blocks, misuse).
    #[inline(never)]
    pub fn free_slow<S: Sys, P: Pages>(&self, sys: &S, pages: &P, addr: usize) -> Result<(), Misuse> {
        self.free_slow_cached(sys, pages, addr, pages.cache_word())
    }

    /// [`Heap::free_slow`] using an already-read calling-thread cache address (`0` if none yet).
    // TIER(Heap::free_slow): slow-path release reusing the caller's thread-cache word.
    #[inline(never)]
    pub fn free_slow_cached<S: Sys, P: Pages>(&self, sys: &S, pages: &P, addr: usize, cache_addr: usize) -> Result<(), Misuse> {
        let Some((idx, base)) = self.find_seg(pages, addr) else {
            return crate::with_mode!(m => self.free_large(m, sys, pages, addr));
        };
        let within = (addr - base).checked_sub(META).ok_or(Misuse::InvalidPointer)?;
        let si = within >> SLAB_SHIFT;
        if si >= SLABS {
            return Err(Misuse::InvalidPointer);
        }
        let head = pages.words(base + HEADS + si * HEAD_WORDS * 8, HEAD_WORDS);
        let d = head[R_DESC].load(Acquire);
        let Some(c) = uz(d & 0xff).checked_sub(1) else {
            return crate::with_mode!(m => self.free_large(m, sys, pages, addr));
        };
        let (magic, size) = ((d >> 8) & ((1 << 37) - 1), d >> 45);
        let rel = w64(within & (SLAB - 1));
        let q = (rel * magic) >> 40;
        if q * size != rel || c >= CLASSES.len() || uz(q) >= blocks(c) {
            return Err(Misuse::InvalidPointer);
        }
        let ra = base + bits_off(head[R_BITS].load(Relaxed));
        let owner = head[R_OWNER].load(Acquire);
        let s = w64(idx * SLABS + si);
        let i = uz(q);
        let mine = if cache_addr == 0 { None } else { Self::cache_of(pages, cache_addr) };
        if let Some(k) = mine.filter(|k| owner != 0 && owner == k.id()) {
            let local = pages.words(ra, BITMAP_WORDS);
            let (j, b) = bit(i);
            let j = j & (BITMAP_WORDS - 1);
            let v = local[j].load(Relaxed);
            if v & b == 0
                || (k.remote_any()
                    && pages.words(base + SEG_REMOTE, 1)[0].load(Relaxed) != 0
                    && pages.words(ra + REMOTE_OFF, BITMAP_WORDS)[j].load(Relaxed) & b != 0)
            {
                return Err(Misuse::DoubleFree);
            }
            local[j].store(v & !b, Relaxed);
            if k.class(c, K_CUR) == s + 1 {
                k.set(slab_hint(addr), w64(addr & !(SLAB - 1)) | w64(c));
                k.freed_into(c, j, v == u64::MAX);
                return Ok(());
            }
            let uw = head[R_USED].load(Relaxed);
            let used = (uw & USED_MASK) - 1;
            head[R_USED].store(((uw & !USED_MASK) | Self::used_group_bit(j, c)) | used, Relaxed);
            if used == 0 {
                if k.class(c, K_REUSE) & !(SLAB64 - 1) == w64(addr & !(SLAB - 1)) {
                    k.set_class(c, K_REUSE, 0);
                }
                self.after_free_empty(sys, pages, &k, c, s, head);
            } else if head[R_LINKS].load(Relaxed) & LISTED == 0 {
                if k.class(c, K_REUSE) == 0 && used + 1 == w64(blocks(c)) {
                    k.set_class(c, K_REUSE, w64(addr));
                    if k.class(c, K_PARTIAL) & LINK_MASK == 0 {
                        Self::set_spill_hint(&k, c);
                    }
                } else {
                    self.list_head(pages, &k, c, s, head);
                }
            } else if k.class(c, K_REUSE) == 0 {
                k.set_class(c, K_REUSE, w64(addr));
            }
            Ok(())
        } else {
            self.free_remote(pages, s, ra, Self::rec_at(pages, ra, si), owner, i)
        }
    }

    #[cold]
    #[inline(never)]
    fn free_remote<P: Pages>(&self, pages: &P, s: u64, ra: usize, r: Rec<'_>, owner: u64, i: usize) -> Result<(), Misuse> {
        let (j, b) = bit(i);
        if owner == 0 || r.local[j].load(Acquire) & b == 0 {
            return Err(Misuse::DoubleFree);
        }
        pages.race_point(RacePoint::RemoteChecked);
        // The segment's flag before the bit: a remote bit is never set while it reads zero.
        if r.any.load(Relaxed) == 0 {
            r.any.store(1, Release);
        }
        // Pinned first: while the remote word is non-zero the owner cannot give the slab away.
        r.head[R_REMOTE].fetch_add(1, AcqRel);
        pages.race_point(RacePoint::RemotePinned);
        // The slot read before the pin must still be the slab's (D-3.32): a double free whose slab
        // was released and placed again (a new slot) before the pin is refused here instead of
        // setting a bit in a slot that is no longer the slab's. A release that passed its pin
        // check before this pin and places the slab after this load is not caught, as a double
        // free racing its slab's release never was (its bit could already land in the bitmap of
        // the slab's next class).
        if bits_off(r.head[R_BITS].load(Acquire)) != ra & (SEG - 1) {
            r.head[R_REMOTE].fetch_sub(1, Release);
            return Err(Misuse::DoubleFree);
        }
        // The owner's cache flag before the bit (D-3.16), read again now that the count pins
        // the slab: the owner's free fast paths look at the remote bit only once it is set.
        if let Some(o) = self.cache_at(pages, r.head[R_OWNER].load(Acquire)) && !o.remote_any() {
            o.w[C_REMOTE].store(1, Release);
        }
        if r.remote[j].fetch_or(b, AcqRel) & b != 0 {
            r.head[R_REMOTE].fetch_sub(1, Release);
            return Err(Misuse::DoubleFree);
        }
        // Unpinned and queued in one step, after the bit (D-3.15 amendment): the free that
        // finds QUEUED clear pushes the slab; QUEUED then pins it until the owner dequeues it.
        let mut w = r.head[R_REMOTE].load(Relaxed);
        while let Err(now) = r.head[R_REMOTE].compare_exchange_weak(w, (w - 1) | QUEUED, AcqRel, Relaxed) {
            w = now;
        }
        if w & QUEUED == 0 {
            let k = self.cache_at(pages, owner).ok_or(Misuse::InvalidPointer)?;
            let head = &k.w[C_PENDING];
            let mut h = head.load(Relaxed);
            loop {
                r.head[R_PENDING].store(h, Relaxed);
                match head.compare_exchange_weak(h, s + 1, AcqRel, Relaxed) {
                    Ok(_) => break,
                    Err(now) => h = now,
                }
            }
        }
        Ok(())
    }

    /// Whether the block at `addr` is a secure block ([`Heap::alloc_secure`]).
    pub fn is_secure<P: Pages>(&self, pages: &P, addr: usize) -> bool {
        matches!(self.locate(pages, addr), Ok(Loc::Large)) && self.large_find(pages, addr).is_ok_and(|(_, _, lw)| lw & SECURE != 0)
    }

    /// Usable bytes of the live block at `addr` (`malloc_usable_size`).
    pub fn usable<S: Sys, P: Pages>(&self, _sys: &S, pages: &P, addr: usize) -> Result<usize, Misuse> {
        match self.locate(pages, addr)? {
            Loc::Small(ra, class, i, si) => {
                if Self::is_live(Self::rec_at(pages, ra, si), i) { Ok(CLASSES[class]) } else { Err(Misuse::DoubleFree) }
            }
            Loc::Large => {
                let (_, _, lw) = self.large_find(pages, addr)?;
                if lw & CACHED != 0 { Err(Misuse::DoubleFree) } else { Ok(len_of(lw)) }
            }
        }
    }

    /// Resize the block at `addr` to `size` bytes (`realloc`): in place when it fits, by
    /// `mremap` for large blocks, otherwise into a new block (`copy(from, to, len)` moves the
    /// contents; the boundary performs it). `Ok(None)` without memory: the block is unchanged.
    /// A secure block stays secure: it shrinks in place, and grows into a new secure block,
    /// the old one zeroed and unmapped as [`Heap::free`] does (never by `remap`, so every
    /// mapping a secure block gives up passes through [`Pages::wipe`]).
    ///
    /// A small block of a current slab of the calling thread's cache, resized to at most
    /// [`MAX_SMALL`] bytes, takes one fused path ([`Heap::fit`] then [`Heap::resize_held`]): the
    /// block is found once
    /// through the slab hint (as [`Heap::free`]'s fast path finds it), checked live, kept in
    /// place when its class still fits, or else moved into a block from the target class's hint
    /// word and its old bit cleared, without looking it up again. Anything else, and any miss on
    /// the way, takes the general path. A block that moves upward gets the general path's
    /// growth forecast ([`Heap::move_target`]).
    #[inline(always)]
    pub fn resize<S: Sys, P: Pages>(&self, a: Alloc<'_>, sys: &S, pages: &P, addr: usize, size: usize, copy: impl FnOnce(usize, usize, usize)) -> Result<Option<Block>, Misuse> {
        match Self::fit(pages, addr, size) {
            Fit::Same(usable) => Ok(Some(Block { addr, usable, zeroed: false })),
            Fit::Held(h) => self.resize_held(a, sys, pages, addr, size, h, copy),
            Fit::Other => self.resize_slow(a, sys, pages.general(), addr, size, copy),
        }
    }

    /// The first test of [`Heap::resize`]: for a live small block of the
    /// calling thread's current slab resized to `0 < size <= MAX_SMALL`, found once through the
    /// slab hint (as [`Heap::free`]'s fast path finds it), whether it stays where it is
    /// ([`Fit::Same`], by the rule of [`Heap::keeps_in_place`]) or moves ([`Fit::Held`]: its
    /// class and index, which [`Heap::resize_held`] completes the move with, without finding
    /// the block again). Separate so that a caller can return the same pointer without the
    /// frame the moving path needs. [`Fit::Other`] decides nothing: the general path does.
    #[inline(always)]
    pub fn fit<P: Pages>(pages: &P, addr: usize, size: usize) -> Fit {
        if size == 0 || size > MAX_SMALL {
            return Fit::Other;
        }
        let Some(k) = Self::own_cache(pages) else { return Fit::Other };
        let last = k.get(slab_hint(addr));
        if last == 0 || (w64(addr) ^ last) >= SLAB64 {
            return Fit::Other;
        }
        let c = uz(last & 63);
        let off = w64(addr & (SLAB - 1));
        let (magic, csize, n) = FREE_VIEW[c];
        let q = (off * magic) >> 40;
        if q >= u64::from(n) || q * u64::from(csize) != off || c >= CLASSES.len() {
            return Fit::Other;
        }
        let Some(r) = Self::record_words(pages, uz(k.class(c, K_REC))) else { return Fit::Other };
        let (j, b) = bit(uz(q));
        // `q < n` keeps `j` in the bitmap; the mask lets the compiler see it.
        let j = j & (BITMAP_WORDS - 1);
        // Not live (or remotely freed): the general path decides and reports a double free.
        if r.local[j].load(Relaxed) & b == 0 || (k.remote_any() && r.remote_has(j, b)) {
            return Fit::Other;
        }
        let usable = uz(u64::from(csize));
        // Up to the cap, `HALF_BELOW` is `keeps_in_place`'s rule (its slack is 2 for these
        // sizes: a class four times the need is above `MID_GROWTH * MID_FORECAST`, whose lower
        // bound is above the cap). `c` came from the masked hint: a padding entry has no blocks,
        // so `c` is a class here; the `min` lets the compiler see it.
        let keep = if size <= FORECAST_CAP { size <= usable && size > uz(HALF_BELOW[c]) } else { Self::keeps_in_place(c.min(CLASSES.len() - 1), size) };
        if keep {
            return Fit::Same(usable);
        }
        Fit::Held(Held { c, q: uz(q) })
    }

    /// Move the block [`Heap::fit`] found as `h` into a block of the class for its growth
    /// target ([`Heap::move_target`]) taken from that class's hint word, and clear its old bit
    /// as the free fast path does, without looking it up again. Nothing between the two calls
    /// may touch the heap; any miss (no current slab of the target class, its hint word full)
    /// takes the general path.
    #[inline(always)]
    #[allow(clippy::too_many_arguments)] // the allocation token is zero-sized: nothing is passed for it
    pub fn resize_held<S: Sys, P: Pages>(&self, a: Alloc<'_>, sys: &S, pages: &P, addr: usize, size: usize, h: Held, copy: impl FnOnce(usize, usize, usize)) -> Result<Option<Block>, Misuse> {
        let c = h.c & 63;
        if let Some(k) = Self::own_cache(pages) && let Some(r) = Self::record_words(pages, uz(k.class(c, K_REC))) {
            let (j, b) = bit(h.q);
            let j = j & (BITMAP_WORDS - 1);
            let word = &r.local[j];
            let usable = uz(u64::from(FREE_VIEW[c].1));
            let target = Self::move_target(usable, size);
            // `target <= FORECAST_CAP`: the table's class (at most 31, so the mask is the
            // identity and spares the cache words' bounds checks); above it, the general rule.
            let nc = if target <= FORECAST_CAP { Some(usize::from(SMALL_CLASS[(target + 15) >> 4]) & 31) } else { class_for(target, ALIGN) };
            if let Some(new) = nc.and_then(|nc| Self::alloc_hint(pages, &k, nc)) {
                copy(addr, new.addr, usable.min(size));
                let v = word.load(Relaxed);
                word.store(v & !b, Relaxed);
                k.freed_into(c, j, v == u64::MAX);
                return Ok(Some(new));
            }
        }
        self.resize_slow(a, sys, pages.general(), addr, size, copy)
    }

    /// The size a small block of `usable` bytes resized to `size` moves into: the growth
    /// forecast ([`Heap::forecast`] below `FORECAST_CAP`, [`Heap::forecast_mid`] from
    /// `MID_FORECAST`), or `size` itself when it shrinks or for the sizes between.
    #[inline(always)]
    fn move_target(usable: usize, size: usize) -> usize {
        if size > usable && usable < FORECAST_CAP {
            Self::forecast(size)
        } else if size > usable && (MID_FORECAST..MAX_SMALL).contains(&usable) {
            Self::forecast_mid(size)
        } else {
            size
        }
    }

    /// The size a small block that `resize` moves upward is allocated for (growth forecast):
    /// about twice the request, at most [`FORECAST_CAP`], so that a caller doubling
    /// its buffer finds the next step in place. Only `resize` uses it: `malloc`'d blocks keep
    /// their own class.
    #[inline(always)]
    fn forecast(size: usize) -> usize {
        if size < FORECAST_CAP { (size * 2).min(FORECAST_CAP) } else { size }
    }

    /// The general path's growth forecast: about four times the request, so that a mid-size buffer
    /// grown step by step (tar's directory reads grow one by half each time, 2 KiB to 56 KiB)
    /// moves twice instead of four times: a slab block cannot grow past its class, so each move is
    /// a copy of the whole old block (two thirds of a moving call), and each class it skips is a
    /// fresh block it does not touch. A forecast above [`MAX_SMALL`] is not cut to the largest
    /// class (D-3.30): the block becomes a large one, mapped for the forecast (untouched past
    /// what is written) and grown by `remap` from then on, which moves its pages instead of
    /// copying them into fresh ones. Cutting to the largest class would fill a 64 KiB block that
    /// the next move copies into a mapping and leaves resident (e.g. `ls -lR`'s file table, 16
    /// pages per run). A
    /// request already above `MAX_SMALL` stays exact: it is a large block, mapped for its own
    /// length and grown by `remap`. Only blocks of at least [`MID_FORECAST`] bytes: between
    /// `FORECAST_CAP` and it growth stays exact. [`Heap::keeps_in_place`] (a small block) and
    /// [`Heap::keeps_forecast`] (a large one) keep such a block where it is when it is resized
    /// back down to the request it was forecast for.
    #[inline(always)]
    fn forecast_mid(size: usize) -> usize {
        if size <= MAX_SMALL { size * MID_GROWTH } else { size }
    }

    /// Whether a large block of `len` bytes resized to `size` (at most `len`, at most
    /// [`MAX_SMALL`]) stays where it is: `size` is one whose growth forecast ([`Heap::forecast_mid`])
    /// is a large block at least `len` long, so a block mapped for that forecast is not moved
    /// back into a slab by a resize to the request it was forecast for (D-3.30).
    #[inline(always)]
    fn keeps_forecast(len: usize, size: usize) -> bool {
        size * MID_GROWTH > MAX_SMALL && (size * MID_GROWTH).next_multiple_of(PAGE) >= len
    }

    /// Whether a live small block of `class` resized to `size` stays in place: its class
    /// still fits and is not more than twice the need, or four times for the classes a mid-size
    /// growth forecast lands in (larger than `MID_GROWTH * MID_FORECAST`), so that a block forecast
    /// for `size` is not moved back down by a resize to that same `size`.
    #[inline(always)]
    fn keeps_in_place(class: usize, size: usize) -> bool {
        if class == 0 {
            return size <= CLASSES[0];
        }
        let below = CLASSES[class - 1];
        let slack = if CLASSES[class] > MID_GROWTH * MID_FORECAST { MID_GROWTH } else { 2 };
        size <= CLASSES[class] && size > below / slack
    }

    #[inline(never)]
    fn resize_slow<S: Sys, P: Pages>(&self, a: Alloc<'_>, sys: &S, pages: &P, addr: usize, size: usize, copy: impl FnOnce(usize, usize, usize)) -> Result<Option<Block>, Misuse> {
        if size > MAX_REQUEST {
            return Ok(None);
        }
        let (usable, secure) = match self.locate(pages, addr)? {
            Loc::Small(ra, class, i, si) => {
                if !Self::is_live(Self::rec_at(pages, ra, si), i) {
                    return Err(Misuse::DoubleFree);
                }
                let usable = CLASSES[class];
                if Self::keeps_in_place(class, size) {
                    return Ok(Some(Block { addr, usable, zeroed: false }));
                }
                (usable, false)
            }
            Loc::Large => {
                let (_, _, lw) = self.large_find(pages, addr)?;
                if lw & CACHED != 0 {
                    return Err(Misuse::DoubleFree);
                }
                let (len, secure) = (len_of(lw), lw & SECURE != 0);
                if size <= len && (size > MAX_SMALL || secure || Self::keeps_forecast(len, size)) {
                    return Ok(Some(Block { addr, usable: len, zeroed: false }));
                }
                if let Some(new_len) = size.checked_next_multiple_of(PAGE).filter(|_| size > MAX_SMALL && !secure)
                    && let Some(b) = crate::with_mode!(m => self.remap_large(m, sys, pages, addr, len, new_len))
                {
                    return Ok(Some(b));
                }
                (len, secure)
            }
        };
        // A small block growing: the forecast size (a large block's `usable` is above both caps).
        let want = Self::move_target(usable, size);
        let new = if secure { self.alloc_secure(a, sys, pages, size, ALIGN) } else { self.alloc(a, sys, pages, want, ALIGN) };
        let Some(new) = new else { return Ok(None) };
        copy(addr, new.addr, usable.min(size));
        self.free(sys, pages, addr)?;
        Ok(Some(Block { zeroed: false, ..new }))
    }

    /// Release memory to the kernel (`malloc_trim`): the calling thread's kept large blocks and
    /// pending slabs, the hand-over pool's large blocks, every parked cache's warm empty slabs (back to their shards), then the
    /// pages of every empty slab the shards hold that an earlier trim did not discard already.
    /// True if any memory was released.
    pub fn trim<S: Sys, P: Pages>(&self, sys: &S, pages: &P) -> bool {
        let mut released = false;
        if let Some(k) = Self::own_cache(pages) {
            released |= Self::kept_large(&k) != 0;
            crate::with_mode!(m => self.drop_large(m, sys, pages, &k, 0));
            self.collect(sys, pages, &k);
        }
        released |= crate::with_mode!(m => self.shed_handover(m, sys, pages, usize::MAX));
        // Parked caches have no thread to collect their remote frees: take each pool out,
        // collect as their owner, give back its warm empty slabs, and put it back cold.
        for sh in &self.shards {
            let mut id = {
                let _g = sh.lock.lock(sys);
                sh.pool.swap(0, Relaxed)
            };
            pages.race_point(RacePoint::PoolDetached);
            // Each goes back cold: below a cache parked warm meanwhile, which stays the head.
            while let Some(k) = self.cache_at(pages, id) {
                id = k.get(C_POOL);
                self.collect(sys, pages, &k);
                if k.get(C_PARKED) == PARKED_WARM {
                    self.cool(sys, pages, &k, 0);
                }
                self.push_parked(sys, pages, sh, &k, PARKED);
            }
        }
        for shard in 0..SHARDS {
            let sh = &self.shards[shard];
            let _g = sh.lock.lock(sys);
            let mut s = sh.empty.load(Relaxed);
            while let Some(slab) = s.checked_sub(1) {
                let head = &self.record(pages, slab).head[R_HEAD];
                // A slab discarded by an earlier trim holds no pages to release.
                if head.fetch_or(DISCARDED, Relaxed) & DISCARDED == 0 {
                    pages.discard(self.slab_base(pages, slab), SLAB);
                    // Its pages are gone: nothing of it is touched any more (D-3.31).
                    self.record(pages, slab).head[R_BITS].fetch_and((1 << FRONT_SHIFT) - 1, Relaxed);
                    released = true;
                }
                s = rec_next(head.load(Relaxed));
            }
        }
        released
    }

    /// Blocks of a class-`c` slab in use: allocated in the local bitmap and not freed remotely.
    /// A block freed remotely counts as free at once, whether or not its owner has collected
    /// it (D-3.4). Each remote word is read before its local word: the collector clears the
    /// local bits before the remote ones (a release, `collect`), so a remote word read without
    /// a block's bit (the acquire) comes with its local bit cleared too.
    fn in_use_bits(r: Rec<'_>, c: usize) -> usize {
        let n = blocks(c);
        let words = n.div_ceil(64).min(BITMAP_WORDS);
        let any = r.any.load(Acquire) != 0;
        let set: usize = (0..words)
            .map(|j| {
                let remote = if any { r.remote[j].load(Acquire) } else { 0 };
                uz(u64::from((r.local[j].load(Relaxed) & !remote).count_ones()))
            })
            .sum();
        // Bits past the last block are set locally and never remotely.
        set.saturating_sub(words * 64 - n)
    }

    /// Current statistics (a snapshot). A block whose `free` completed before the call counts
    /// as free, including a remote free its owner has not collected yet; a block being freed or
    /// allocated during the call may count either way.
    pub fn stats<S: Sys, P: Pages>(&self, sys: &S, pages: &P) -> Stats {
        // In-use bytes come from the slab records, so the fast paths keep no counter.
        let mut in_use = 0;
        for seg in 0..self.nsegs.load(Acquire) {
            for i in 0..SLABS {
                let r = self.record(pages, w64(seg * SLABS + i));
                if r.head[R_OWNER].load(Acquire) != 0 && !r.local.is_empty() && let Some(c) = rec_class(r.head[R_HEAD].load(Acquire)) {
                    in_use += Self::in_use_bits(r, c) * CLASSES[c];
                }
            }
        }
        let empty_slabs: usize = self.shards.iter().map(|sh| sh.empties.load(Relaxed)).sum();
        let _g = self.large.lock(Shared, sys);
        let large_mapped = self.large_mapped.load(Relaxed);
        Stats {
            in_use: in_use + large_mapped.saturating_sub(self.large_kept.load(Relaxed)),
            small_mapped: self.seg_mapped.load(Relaxed),
            large_mapped,
            large_blocks: self.large_count.load(Relaxed),
            releasable: empty_slabs * SLAB,
            empty_slabs,
            small_in_use: in_use,
            peak_mapped: self.peak_mapped.load(Relaxed),
            peak_large_blocks: self.peak_large_blocks.load(Relaxed),
            peak_large_mapped: self.peak_large_mapped.load(Relaxed),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]
mod tests {
    use super::*;

    /// Slab heads holding the given slots: (slab, first unit, length in units). Each slot word
    /// also carries a whole slab's touched frontier (D-3.31), as a used slab's does: the
    /// placement must read past it.
    fn heads(slots: &[(usize, usize, usize)]) -> Vec<AtomicU64> {
        let h: Vec<_> = (0..SLABS * HEAD_WORDS).map(|_| AtomicU64::new(0)).collect();
        for &(s, u, len) in slots {
            h[s * HEAD_WORDS + R_BITS].store(with_front(w64(LOCALS + u * UNIT) | (w64(len) << 32), SLAB), Relaxed);
        }
        h
    }

    #[test]
    fn a_bitmap_slot_takes_the_lowest_aligned_gap_or_a_whole_chunk() {
        // no spec clause (D-3.32: bitmap slot placement once a segment's upward step is spent)
        // The lowest run of the whole length, aligned to it: unit 1 is taken, so 2 units go at 2.
        assert_eq!(Tests::gap(&heads(&[(0, 1, 1)]), 5, 2), (2, 2));
        let h = heads(&[(0, 0, 16), (1, 16, 8)]);
        assert_eq!(Tests::gap(&h, 5, 8), (24, 8));
        assert_eq!(Tests::gap(&h, 5, 16), (CHUNK_UNITS, 16));
        // The slab being placed gives its own slot up.
        assert_eq!(Tests::gap(&heads(&[(3, 0, CHUNK_UNITS)]), 3, CHUNK_UNITS), (0, CHUNK_UNITS));
        // One small slot in each of the first 62 chunks: a short slot still finds a gap there,
        // a whole chunk is the last one.
        let one: Vec<_> = (0..SLABS - 1).map(|k| (k, k * CHUNK_UNITS, 1)).collect();
        assert_eq!(Tests::gap(&heads(&one), SLABS - 1, 4), (4, 4));
        assert_eq!(Tests::gap(&heads(&one), SLABS - 1, CHUNK_UNITS), ((SLABS - 1) * CHUNK_UNITS, CHUNK_UNITS));
        // The first 62 chunks full: a short slot never goes into the last chunk shorter than it,
        // so a whole-chunk view from its start stays inside the metadata.
        let full: Vec<_> = (0..SLABS - 1).map(|k| (k, k * CHUNK_UNITS, CHUNK_UNITS)).collect();
        assert_eq!(Tests::gap(&heads(&full), SLABS - 1, 1), ((SLABS - 1) * CHUNK_UNITS, CHUNK_UNITS));
    }

    #[test]
    fn r_used_group_mask_round_trips_every_class_and_word() {
        // no spec clause (non-current slab R_USED live count and free-group mask encoding)
        for c in 0..NCLASSES {
            let n = blocks(c);
            let all = Heap::all_groups(c);
            assert_eq!(Heap::pack_used(0, all, c), all << 32, "class {c}: fresh R_USED mask");
            for used in [0usize, 1, n - 1, n] {
                let packed = Heap::pack_used(w64(used), all, c);
                assert_eq!(packed & USED_MASK, w64(used), "class {c}: used={used}");
                assert_eq!(Heap::unpack_free(packed, c), all, "class {c}: all groups");
                let empty = Heap::pack_used(w64(used), 0, c);
                assert_eq!(empty & USED_MASK, w64(used), "class {c}: empty mask used={used}");
                assert_eq!(Heap::unpack_free(empty, c), 0, "class {c}: empty mask");
            }
            let words = n.div_ceil(64);
            for j in 0..words {
                let g = j >> GROUP_SHIFT;
                let mask = Heap::unpack_free(Heap::used_group_bit(j, c), c);
                assert_ne!(mask & (1u64 << g), 0, "class {c} word {j}: group {g} must be set");
            }
        }
        // Class 0 folds adjacent group pairs (2k, 2k+1): verify both even and odd groups unpack.
        let mut combined = 0u64;
        for w in [0usize, 4, 127, 255] {
            combined |= Heap::used_group_bit(w, 0);
        }
        let unpacked = Heap::unpack_free(combined, 0);
        for w in [0usize, 4, 127, 255] {
            let g = w >> GROUP_SHIFT;
            assert_ne!(unpacked & (1u64 << g), 0, "class 0 word {w}: group {g} must be set");
        }
        assert_eq!(Heap::unpack_free(Heap::pack_used(42, (1u64 << 1) | (1u64 << 63), 0), 0), 0x3 | (0x3u64 << 62));
    }

    #[test]
    fn registry_generation_indexing_is_contiguous_and_bounded() {
        // no spec clause (generation-0 and generation-1+ registry index mapping)
        for (c0, c1) in [(2, SEG_GEN1), (FIRST_SEGS, SEG_GEN1), (FIRST_CACHES, CACHE_GEN1)] {
            let mut next = 0usize;
            for g in 0..5usize {
                let len = gen_len_with(g, c0, c1);
                for o in 0..len {
                    assert_eq!(gen_of_with(next, c0, c1), (g, o), "c0={c0} c1={c1} i={next}");
                    next += 1;
                }
            }
            let (max_g, _) = gen_of_with(MAX_SEGS - 1, c0, c1);
            assert!(max_g < GENS, "c0={c0} c1={c1}: max_g={max_g}");
            assert_eq!(gen_of_with(usize::MAX - 1, c0, c1), (GENS, 0));
        }
    }

    struct Tests;
    impl Tests {
        fn gap(h: &[AtomicU64], i: usize, need: usize) -> (usize, usize) {
            Heap::find_gap(h, i, need)
        }
    }
}
