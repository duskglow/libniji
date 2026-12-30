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

mod cache;
mod large;
mod layout;
mod maint;
mod ops;
mod segment;
mod slab;
mod thp;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]
mod tests;

pub use large::LARGE_AGE;
pub use layout::{
    ALIGN, CLASSES, FORECAST_CAP, HANDOVER_LARGE_BYTES, KEEP_EMPTY, KEEP_EMPTY_MAX, KEEP_LARGE_BYTES, KEEP_LARGE_MAX,
    LARGE_CAP, LARGE_KEEP, LARGE_KEEP_BYTES, MAX_CACHES, MAX_REQUEST, MAX_SEGS, MAX_SMALL, MID_FORECAST, MID_GROWTH,
    PAGE, SEG, SHARDS, class_for,
};

use layout::*;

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
    /// Allow transparent huge pages in `[addr, addr + len)` (`MADV_HUGEPAGE`): a 2 MiB-aligned
    /// group of dense slabs. Advice, best effort; required, so a wrapping source cannot drop it.
    fn huge(&self, addr: usize, len: usize);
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
    fn class(&self, c: usize, k: usize) -> u64 { self.get(C_HOT + c * HOT_WORDS + k) }
    fn set_class(&self, c: usize, k: usize, v: u64) { self.set(C_HOT + c * HOT_WORDS + k, v); }
    fn aux(&self, c: usize, k: usize) -> u64 { self.get(C_AUX + c * AUX_WORDS + k) }
    fn set_aux(&self, c: usize, k: usize, v: u64) { self.set(C_AUX + c * AUX_WORDS + k, v); }
    fn cur(&self, c: usize) -> u64 { self.aux(c, AK_CUR_END) & 0xffff_ffff }
    fn end(&self, c: usize) -> usize { uz(self.aux(c, AK_CUR_END) >> 32) }
    fn set_cur_end(&self, c: usize, cur: u64, end: usize) { self.set_aux(c, AK_CUR_END, cur | (w64(end) << 32)); }
    #[inline(always)]
    fn set_slab_hint(&self, slab_base: usize, boff: usize, c: usize) {
        let slot = slab_hint(slab_base);
        self.set(slot, w64(slab_base | boff | c));
        self.set(slot + 1, SLAB_META[c & 63]);
    }
    #[inline(always)]
    fn clear_slab_hint(&self, slab_base: usize) {
        let slot = slab_hint(slab_base);
        if (self.get(slot) ^ w64(slab_base)) < SLAB64 {
            self.set(slot, 0);
            self.set(slot + 1, 0);
        }
    }
    /// Record a block of class `c` freed into bitmap word `j` at `word_ptr` of the current slab
    /// (D-3.16): updates `HK_WORD`/`HK_WBASE` only when the word changes and restores the group
    /// bit in `HK_FREE` when the word was previously full.
    #[inline(always)]
    fn freed_into_word(&self, c: usize, word_ptr: usize, j: usize, slab_base: usize, size: u64, was_full: bool) {
        let wp = w64(word_ptr);
        if self.class(c, HK_WORD) != wp {
            self.set_class(c, HK_WORD, wp);
            self.set_class(c, HK_WBASE, w64(slab_base) + ((w64(j) * size) << 6));
        }
        if was_full { self.set_class(c, HK_FREE, self.class(c, HK_FREE) | 1u64 << ((j >> GROUP_SHIFT) & 63)); }
        debug_assert!(self.class(c, HK_FREE) & (1u64 << ((j >> GROUP_SHIFT) & 63)) != 0);
    }
    #[inline(always)]
    fn freed_into(&self, c: usize, j: usize, was_full: bool) {
        let word_ptr = uz(self.class(c, HK_REC)) + j * 8;
        let slab_base = uz(self.class(c, HK_WBASE)) & !(SLAB - 1);
        self.freed_into_word(c, word_ptr, j, slab_base, w64(CLASSES[c.min(NCLASSES - 1)]), was_full);
    }
    fn all_free(&self, c: usize) {
        self.set_class(c, HK_WORD, self.class(c, HK_REC));
        self.set_class(c, HK_WBASE, self.class(c, HK_WBASE) & !(SLAB64 - 1));
        self.set_class(c, HK_FREE, Heap::all_groups(c));
    }
    #[inline(always)]
    fn free_word(&self, c: usize, mut m: u64, local: &[AtomicU64]) -> Option<(usize, u64)> {
        let end = self.end(c);
        while m != 0 {
            let mut j = uz(u64::from(m.trailing_zeros())) << GROUP_SHIFT;
            let stop = (j + (1 << GROUP_SHIFT)).min(end);
            while j < stop {
                let Some(w) = local.get(j) else { break };
                let v = w.load(Relaxed);
                if v != u64::MAX {
                    self.set_class(c, HK_FREE, m);
                    return Some((j, v));
                }
                j += 1;
            }
            m &= m - 1;
        }
        self.set_class(c, HK_FREE, 0);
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

    /// Make slab `s` (at index `i` in segment `seg_word = base | (seg + 1)`, with resolved head
    /// line `head`) the current slab of class `c` in cache `k`.
    #[inline(never)]
    fn make_current_at(k: &Cache<'_>, c: usize, s: u64, i: usize, seg_word: usize, head: &[AtomicU64; HEAD_WORDS]) {
        if c >= NCLASSES {
            return;
        }
        let base = seg_word & !(SEG - 1);
        let w = head[R_BITS].load(Acquire);
        let boff = bits_off(w);
        let rec = base + boff;
        let slab_base = base + META + i * SLAB;
        k.set_class(c, HK_REC, w64(rec));
        k.set_slab_hint(slab_base, boff, c);
        if k.aux(c, AK_REUSE) & !(SLAB64 - 1) == w64(slab_base) {
            k.set_aux(c, AK_REUSE, 0);
        }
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
        k.set_cur_end(c, s + 1, end);
        let end_groups = end.div_ceil(1 << GROUP_SHIFT);
        let end_mask = if end_groups >= 64 { u64::MAX } else { (1u64 << end_groups) - 1 };
        let free = Self::unpack_free(head[R_USED].load(Relaxed), c) & end_mask;
        k.set_class(c, HK_FREE, free);
        let hint = if free != 0 { uz(u64::from(free.trailing_zeros())) << GROUP_SHIFT } else { 0 };
        k.set_class(c, HK_WORD, w64(rec + hint * 8));
        k.set_class(c, HK_WBASE, w64(slab_base + (hint << 6) * CLASSES[c]));
        k.set(C_SEG, w64(seg_word));
    }

    #[cold]
    #[inline(never)]
    fn refill<S: Sys, P: Pages>(&self, sys: &S, pages: &P, k: &Cache<'_>, c: usize) -> Option<()> {
        if c >= NCLASSES {
            return None;
        }
        if let Some(s) = k.cur(c).checked_sub(1)
            && self.refill_current(sys, pages, k, c, s)
        {
            return Some(());
        }
        if k.w[C_PENDING].load(Acquire) != 0 {
            self.collect(sys, pages, k);
        }
        let p = k.aux(c, AK_PARTIAL);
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
        if head[R_BITS].load(Relaxed) >= thp::DENSE_BITS {
            self.promote_at(sys, pages, base, i);
        }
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
            if k.cur(c) == s + 1 {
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

    /// [`Heap::alloc`] past its fast path.
    #[inline(never)]
    // TIER(Heap::alloc): out-of-line slab refill and large-allocation path past alloc_fast.
    pub fn alloc_slow<S: Sys, P: Pages>(&self, a: Alloc<'_>, sys: &S, pages: &P, size: usize, align: usize) -> Option<Block> {
        self.alloc_slow_cached(a, sys, pages, size, align, pages.cache_word())
    }
}
