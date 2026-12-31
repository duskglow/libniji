//! Allocator geometry, size classes, segment/cache layout constants, and bit-encoding helpers.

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
pub(super) const HANDOVER_SLOTS: usize = 4;
/// Empty slabs a shard keeps resident (D-3.33): past this many, releasing a slab gives the
/// pages of the oldest resident one back to the kernel. [`Heap::set_keep_empty`] changes it
/// (the tunable `niji.malloc.keep_empty_slabs`).
pub const KEEP_EMPTY: usize = 4;
/// The most [`Heap::set_keep_empty`] accepts: the walk to the slab to discard is this long at
/// most (64 MiB of empty slabs per shard).
pub const KEEP_EMPTY_MAX: usize = 256;

pub(super) const SEG_SHIFT: u32 = 24;
pub(super) const SLAB_SHIFT: u32 = 18;
pub(super) const SLAB: usize = 1 << SLAB_SHIFT;
pub(super) const SLAB64: u64 = 1 << SLAB_SHIFT;
pub(super) const BITMAP_WORDS: usize = SLAB / ALIGN / 64;
// Slab head (one 64-byte line): W0 class+1/shard/shard-link; W1 owner cache; W2 owner-used;
// W3 remote count + bit 63 QUEUED pin; W4 pending link; W5 partial links; W6 free descriptor
// (class+1, div magic, size); W7 R_BITS (D-3.32: offset 0..32, len 32..40 set under shard lock,
// touched frontier 40..64 steered by owner or under shard lock when unowned).
pub(super) const R_HEAD: usize = 0;
pub(super) const R_OWNER: usize = 1;
pub(super) const R_USED: usize = 2;
pub(super) const R_REMOTE: usize = 3;
pub(super) const R_PENDING: usize = 4;
pub(super) const R_LINKS: usize = 5;
pub(super) const R_DESC: usize = 6;
pub(super) const R_BITS: usize = 7;
/// R_BITS bits 40..64: the slab's touched frontier (D-3.31), the bytes
/// from the slab's base that its owners have opened to allocation since its pages were last
/// discarded (0 for a slab never used). Blocks below it have been written, so their pages are
/// resident; blocks above it are not searched (the current slab's `K_END` stops at it) until
/// [`Heap::refill`] opens them. No check of a pointer reads it.
pub(super) const FRONT_SHIFT: u32 = 40;
const _: () = assert!(SLAB < 1 << (64 - FRONT_SHIFT));
pub(super) const HEAD_WORDS: usize = 8;
/// R_REMOTE bit 63: the slab is queued for its owner's collection (D-3.15 amendment).
pub(super) const QUEUED: u64 = 1 << 63;
pub(super) const SLABS: usize = 63;
/// Slabs mapped with a new segment: a segment's 16 MiB window is mapped
/// only as far as its shard hands slabs out, growing in place by doubling ([`Pages::grow`]);
/// a window whose next part is taken simply ends there. Mapping whole windows cost every
/// process 16 MiB of address space at its first `malloc` and 16 MiB per segment after it.
/// 16 slabs (4 MiB, address space only: untouched until used) because the start-up probes of
/// `page_faults.c` use up to 16 classes: with 2 the locale, tool, strings, mktime, localtime
/// and rebind modes grew 1 to 3 times (one `mmap` each, strace on the Zen 1 build host), so the
/// growth joined the start-up trace and its text; with 16 no start-up mode grows.
pub(super) const SEG_FIRST: usize = 16;
/// The bytes the first reservation's segment maps: its metadata and [`SEG_FIRST`] slabs.
pub(super) const SEG_MIN: usize = META + SEG_FIRST * SLAB;
/// Slabs a segment grows by at most (2 MiB), and the slabs every later segment maps first:
/// a second node's segment, or a node's next one once its current one
/// is spent, then grows by the same step as the first node's segment would have. Start-up
/// (the [`SEG_FIRST`] reason) runs in the first reservation's segment only.
pub(super) const SEG_STEP: usize = 8;
/// Generation 0 of the large-block table at most: 256 slots, one page (later generations
/// double, T14). Was the maximum, 16 MiB of address space at the first large block.
pub(super) const FIRST_LARGE: usize = 256;
// Dense segment metadata (D-3.15, D-3.32): line 0 header, lines 1..64 slab heads, then out-of-band
// local/remote bitmap regions (64 B..2 KiB aligned slots). SEG_REMOTE (line 0 W1) stays 0 until the
// first cross-thread free so single-thread liveness checks never fault in remote bitmap pages.
pub(super) const SEG_REMOTE: usize = 8;
/// Line 0 word 2: the bitmap units handed out upward from the region's start (`place_bits`);
/// no slot reaches past it.
pub(super) const SEG_BITS_TOP: usize = 16;
/// A bitmap slot's granule: one cache line, eight words, 512 blocks.
pub(super) const UNIT: usize = 64;
/// Units per chunk: the longest slot (a 16-byte class's 2 KiB bitmap).
pub(super) const CHUNK_UNITS: usize = BITMAP_BYTES / UNIT;
pub(super) const HEADS: usize = 64;
pub(super) const LOCALS: usize = PAGE;
pub(super) const BITMAP_BYTES: usize = BITMAP_WORDS * 8;
pub(super) const REMOTE_OFF: usize = SLABS * BITMAP_BYTES;
pub(super) const META: usize = LOCALS + 2 * REMOTE_OFF;
const _: () = assert!(HEADS + SLABS * HEAD_WORDS * 8 <= LOCALS && META.is_multiple_of(PAGE));
const _: () = assert!(META == SLAB && META + SLABS * SLAB <= SEG);
const _: () = assert!(CHUNK_UNITS.is_power_of_two() && CHUNK_UNITS <= 32 && BITMAP_BYTES.is_multiple_of(UNIT));
pub(super) const IDX_BITS: u32 = 21;
pub(super) const IDX_MASK: u64 = (1 << IDX_BITS) - 1;
const _: () = assert!(
    MAX_SEGS.is_power_of_two()
        && MAX_SEGS < (1 << IDX_BITS)
        && LARGE_CAP.is_power_of_two()
        && MAX_CACHES.is_power_of_two()
);
pub(super) const TOMBSTONE: u64 = 1;
/// Generations a registry can grow by (T14): generation 0 holds the capacity chosen at the first
/// reservation, generation g ≥ 1 twice the one before it; never moved, never unmapped.
pub(super) const GENS: usize = 24;

/// The generation and offset of entry `i` of an index registry whose generation 0 holds `c0`
/// entries and generation `g >= 1` holds `c1 << (g - 1)` entries.
pub(super) fn gen_of_with(i: usize, c0: usize, c1: usize) -> (usize, usize) {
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
pub(super) fn gen_len_with(g: usize, c0: usize, c1: usize) -> usize {
    if g == 0 { c0 } else { c1 << (g - 1) }
}
/// Length-word flag: the large block sits in a thread's cache (D-3.13).
pub(super) const CACHED: u64 = 1 << 63;
/// Length-word flag: the large block is secure (D-X.11): wiped and unmapped when released,
/// never cached or remapped.
pub(super) const SECURE: u64 = 1 << 62;
/// Length-word flag bits reserved on large-block entries: [`Heap::map_large`] and
/// [`Heap::remap_large`] reject lengths with any of these bits set so lengths never alias flags.
pub(super) const LARGE_FLAGS: u64 = CACHED | SECURE;
/// The length in a length word.
pub(super) fn len_of(lw: u64) -> usize {
    uz(lw & !LARGE_FLAGS)
}
pub(super) const LINK_MASK: u64 = (1 << 31) - 1;
pub(super) const LISTED: u64 = 1 << 63;
/// Partial-list head flag: a class one or two above has gone from no partial slab to one since
/// this class last found none to spill into (D-3.34). Cleared lazily by [`Heap::alloc_small_failed`].
pub(super) const SPILL_HINT: u64 = 1 << 63;

// Cache layout (496 words = 3968 B): header (8), hot per-class state (56 * 4 = 224), 2-word
// slab hints (32 * 2 = 64), kept large blocks (8), auxiliary per-class state (56 * 3 = 168).
pub(super) const C_ID: usize = 0;
pub(super) const C_PENDING: usize = 1;
/// Non-zero once a block of a slab this cache owns may have been freed remotely (D-3.16).
pub(super) const C_REMOTE: usize = 2;
pub(super) const C_SHARD: usize = 3;
pub(super) const C_POOL: usize = 4;
pub(super) const C_LARGE_N: usize = 5;
pub(super) const C_PARKED: usize = 6;
/// [`C_PARKED`] values: parked, and parked keeping warm empty slabs (D-3.33).
pub(super) const PARKED: u64 = 1;
pub(super) const PARKED_WARM: u64 = 2;
/// Latest slab's segment: base | (registry index + 1).
pub(super) const C_SEG: usize = 7;
/// Hot per-class state: 4 words (32 B, never straddling a 64 B line) per class.
pub(super) const C_HOT: usize = 8;
pub(super) const HOT_WORDS: usize = 4;
/// Hint bitmap word address (`&local[hint_j]`), or 0 when no slab is current.
pub(super) const HK_WORD: usize = 0;
/// Block-0 address of the hint bitmap word (`slab_base + hint_j * 64 * size`).
pub(super) const HK_WBASE: usize = 1;
/// Local bitmap base address (`rec`), or 0 when no slab is current.
pub(super) const HK_REC: usize = 2;
/// Free-group bitmask (D-3.16): bit `g` covers bitmap words `4g..4g+4`.
pub(super) const HK_FREE: usize = 3;
/// Low 16 bits of `R_USED`: live block count (at most `SLAB / ALIGN` = 16384).
/// Upper 32 bits hold the slab's `HK_FREE` group mask (adjacent pairs folded for class 0).
pub(super) const USED_MASK: u64 = 0xffff;
const _: () = assert!(SLAB / ALIGN <= 0xffff);
pub(super) const GROUP_SHIFT: u32 = 2;
const _: () = assert!(BITMAP_WORDS >> GROUP_SHIFT <= 64);
/// 2-word slab hints (32 entries, 16 B each): word 0 holds `slab_base | bits_off | c` (0 empty),
/// word 1 holds `SLAB_META[c]` (0 empty).
pub(super) const C_SLABS: usize = C_HOT + NCLASSES * HOT_WORDS;
pub(super) const SLAB_HINTS: usize = 32;
pub(super) const C_LARGE: usize = C_SLABS + SLAB_HINTS * 2;
/// Auxiliary per-class state (slow paths only): 3 words per class.
pub(super) const C_AUX: usize = C_LARGE + 2 * LARGE_KEEP;
pub(super) const AUX_WORDS: usize = 3;
/// Low 32 bits: current slab id + 1 (0 none); upper 32 bits: searched word count (`K_END`).
pub(super) const AK_CUR_END: usize = 0;
/// Partial-list head (bits 0..31) and spill hint (`SPILL_HINT`).
pub(super) const AK_PARTIAL: usize = 1;
/// Freed block of a non-current slab owned by this cache, ready for direct reuse (0 none).
pub(super) const AK_REUSE: usize = 2;
pub(super) const CACHE_WORDS: usize = 496;
/// The largest size `resize`'s fused path and growth forecast serve.
pub const FORECAST_CAP: usize = 1024;
/// The smallest block whose growth by `realloc` the general path forecasts up to [`MAX_SMALL`].
pub const MID_FORECAST: usize = 2048;
/// How much larger than the request [`Heap::forecast_mid`] makes a mid-size block that grows.
pub const MID_GROWTH: usize = 4;
const _: () = assert!(FORECAST_CAP >> 4 == SMALL_CLASS.len() - 1 && CLASSES[31] >= FORECAST_CAP);
const _: () = assert!(
    C_HOT.is_multiple_of(8) && C_SLABS.is_multiple_of(8) && C_HOT + 64 * HOT_WORDS <= CACHE_WORDS
        && C_AUX + NCLASSES * AUX_WORDS <= CACHE_WORDS && SLAB_HINTS.is_power_of_two()
        && LOCALS + REMOTE_OFF <= SLAB && UNIT >= 64 && UNIT.is_multiple_of(64)
        && MAX_SEGS * SLABS < (1usize << 32) && BITMAP_WORDS < (1usize << 32)
);
pub(super) const CACHE_BYTES: usize = CACHE_WORDS * 8;
pub(super) const CACHE_CHUNK: usize = 64 << 10;
/// Generation 0 of the segment registry and of the cache table at most (D-3.19): 4 segments
/// (64 MiB of slabs) and 4 caches (128 bytes total), so the three generation-0 tables share
/// page 0 of the first cache chunk with the initial thread's cache (`128 + 3968 == 4096`).
pub(super) const FIRST_SEGS: usize = 4;
pub(super) const FIRST_CACHES: usize = 4;
/// Generation 1 capacities once a process outgrows generation 0: 128 segments (2 GiB of slabs;
/// bases and hash fit one page together) and 512 caches (one page), doubling per generation
/// thereafter.
pub(super) const SEG_GEN1: usize = 128;
pub(super) const CACHE_GEN1: usize = 512;
pub(super) const FIRST_TABLES: usize = ((FIRST_CACHES + 3 * FIRST_SEGS) * 8).next_multiple_of(64);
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
pub(super) const NCLASSES: usize = 56;

/// `floor(2^40 / size) + 1` per class: `(rel * m) >> 40` is `rel / size` exactly for every
/// offset in a slab (`rel < 2^18`, `size <= 2^16`: the error stays below `2^34 / 2^40`).
pub(super) const MAGIC: [u64; NCLASSES] = {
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

/// Packed per-class metadata for word 1 of `C_SLABS` (0 for padding / empty):
/// bits 0..16 `m = ceil(2^14 / d)`, bits 16..32 `d = size >> 4` (`(meta >> 12) & 0x1fff0 == size`),
/// bits 32..48 `min_keep` (`keeps_in_place` lower bound), bits 48..64 `limit16 = (SLAB / size) * d`.
#[allow(clippy::as_conversions)] // const context: class sizes and bounds fit in u64
pub(super) const SLAB_META: [u64; 64] = {
    let mut t = [0u64; 64];
    let mut i = 0;
    while i < NCLASSES {
        let size = CLASSES[i] as u64;
        let d = size >> 4;
        let m = (1u64 << 14).div_ceil(d);
        let limit16 = (SLAB64 / size) * d;
        let min_keep = if i == 0 {
            0
        } else {
            let below = CLASSES[i - 1] as u64;
            if CLASSES[i] > MID_GROWTH * MID_FORECAST { below / (MID_GROWTH as u64) } else { below / 2 }
        };
        t[i] = m | (d << 16) | (min_keep << 32) | (limit16 << 48);
        i += 1;
    }
    t
};
#[allow(clippy::as_conversions)] // const context: class sizes and bitmap word count fit in u64
const _: () = {
    assert!(CLASSES.len() <= 64);
    let mut i = 0;
    while i < NCLASSES {
        let size = CLASSES[i] as u64;
        let (d, n, meta) = (size >> 4, SLAB64 / size, SLAB_META[i]);
        let (m, limit16) = (meta & 0xffff, meta >> 48);
        assert!(d >= 1 && d <= 0x1000 && m <= 0x4000 && limit16 == n * d && limit16 <= 0x4000);
        assert!(((meta >> 12) & 0x1fff0) == size && (((n - 1) * d * m) >> 14) == n - 1);
        assert!((((n - 1) * d * m) >> 20) < (BITMAP_WORDS as u64));
        i += 1;
    }
};

/// The class of every size up to 1024 bytes at the heap's own alignment, by `(size + 15) / 16`:
/// every class boundary up to there is a multiple of 16, so the smallest class
/// holding the rounded-up size holds the size. A table read instead of the arithmetic below.
pub(super) const SMALL_CLASS: [u8; 65] = {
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
pub(super) const BLOCKS: [usize; NCLASSES] = {
    let mut b = [0usize; NCLASSES];
    let mut i = 0;
    while i < NCLASSES {
        b[i] = SLAB / CLASSES[i];
        i += 1;
    }
    b
};

pub(super) fn blocks(class: usize) -> usize {
    BLOCKS[class]
}

pub(super) fn rec(class: usize, shard: usize, next: u64) -> u64 {
    (w64(class) + 1) | (w64(shard) << 8) | (next << 32)
}
/// The local bitmap's offset from its segment's base, from a slab head's R_BITS word.
#[inline(always)]
pub(super) fn bits_off(w: u64) -> usize {
    uz(w & 0xffff_ffff)
}
/// The bitmap slot's length in [`UNIT`]s, from a slab head's R_BITS word.
#[inline(always)]
pub(super) fn slot_len(w: u64) -> usize {
    uz((w >> 32) & 0xff)
}
/// A slab head's R_BITS word with its touched frontier ([`FRONT_SHIFT`]) set to `bytes`.
#[inline(always)]
pub(super) fn with_front(w: u64, bytes: usize) -> u64 {
    (w & ((1 << FRONT_SHIFT) - 1)) | (w64(bytes) << FRONT_SHIFT)
}
pub(super) fn rec_class(w: u64) -> Option<usize> {
    usize::try_from(w & 0xff).ok().and_then(|c| c.checked_sub(1))
}
pub(super) fn rec_shard(w: u64) -> usize {
    uz((w >> 8) & 0xffff)
}
pub(super) fn rec_next(w: u64) -> u64 {
    w >> 32
}
/// Record word 0 of an empty slab: its pages went back to the kernel ([`Heap::trim`], or a
/// release past the shard's kept empty slabs, D-3.33) since it became empty. `release_slab`
/// writes the word afresh, which clears it.
pub(super) const DISCARDED: u64 = 1 << 24;
/// A `usize` as a metadata word (lossless on the 64-bit targets).
pub(super) fn w64(x: usize) -> u64 {
    u64::try_from(x).unwrap_or(u64::MAX)
}
/// A metadata word as a `usize` (lossless on the 64-bit targets).
pub(super) fn uz(x: u64) -> usize {
    usize::try_from(x).unwrap_or(usize::MAX)
}
pub(super) fn seg_slot(key: u64, len: usize) -> usize {
    uz(key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - IDX_BITS)) & (len - 1)
}
/// Bit `i % 64` of word `i / 64`.
pub(super) fn bit(i: usize) -> (usize, u64) {
    (i / 64, 1u64 << (i % 64))
}

/// First word of the 2-word slab hint for the slab holding `addr` (`C_SLABS`).
#[inline(always)]
pub(super) fn slab_hint(addr: usize) -> usize {
    C_SLABS + ((addr >> (SLAB_SHIFT - 1)) & ((SLAB_HINTS - 1) << 1))
}
