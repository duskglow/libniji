//! Segment registry, bitmap-group packing, slab records, and slab acquisition.

use super::*;

impl Heap {
    #[inline]
    pub(super) fn seg_base<P: Pages>(&self, pages: &P, idx: usize) -> usize {
        let c = self.seg.cap.load(Relaxed);
        if idx < c {
            return pages.words(self.seg.bases[0].load(Acquire), c).get(idx).map_or(0, |w| uz(w.load(Acquire)));
        }
        self.seg_base_more(pages, idx, c)
    }

    #[cold]
    #[inline(never)]
    pub(super) fn seg_base_more<P: Pages>(&self, pages: &P, idx: usize, c: usize) -> usize {
        let (g, o) = gen_of_with(idx, c, SEG_GEN1);
        uz(pages.words(self.seg.bases[g].load(Acquire), gen_len_with(g, c, SEG_GEN1))[o].load(Acquire))
    }

    /// Slab `slab`'s head line without reading `R_BITS` or forming bitmap views.
    // TIER(Heap::record): head-only lookup avoiding R_BITS and bitmap slice construction on churn paths.
    #[inline]
    pub(super) fn head_of<'p, P: Pages>(&self, pages: &'p P, slab: u64) -> &'p [AtomicU64] {
        let (seg, i) = (uz(slab / w64(SLABS)), uz(slab % w64(SLABS)));
        let base = self.seg_base(pages, seg);
        pages.words(base + HEADS + i * HEAD_WORDS * 8, HEAD_WORDS)
    }

    /// All `K_FREE` group bits covering class `c`'s bitmap words.
    #[inline(always)]
    pub(super) fn all_groups(c: usize) -> u64 {
        let groups = blocks(c).div_ceil(64).div_ceil(1 << GROUP_SHIFT);
        if groups >= 64 { u64::MAX } else { (1u64 << groups) - 1 }
    }

    /// Fold 64 group bits of class 0 into 32 pair bits for `R_USED`.
    #[cold]
    #[inline(never)]
    pub(super) fn pack_class0(free_groups: u64) -> u64 {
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
    pub(super) fn unpack_class0(m: u64) -> u64 {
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
    pub(super) fn pack_used(used: u64, free_groups: u64, c: usize) -> u64 {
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
    pub(super) fn unpack_free(used_word: u64, c: usize) -> u64 {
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
    pub(super) fn used_group_bit(j: usize, c: usize) -> u64 {
        let shift = GROUP_SHIFT + u32::from(c == 0);
        1u64 << (32 + ((j >> shift) & 31))
    }

    /// After the address-space limit may have been raised (T14): segments again when it allows
    /// four. Asked when a registry needs a new generation (rare).
    pub(super) fn recheck_limit<P: Pages>(&self, pages: &P) {
        if self.no_segments.load(Relaxed) && pages.address_limit().is_none_or(|l| l >= 4 * SEG_MIN) {
            self.no_segments.store(false, Relaxed);
        }
    }

    /// Slab `slab`'s record. A slab never placed (`place_bits`) has no bitmap yet: its bitmaps
    /// are empty, so a stray access panics instead of reaching another slab's.
    pub(super) fn record<'p, P: Pages>(&self, pages: &'p P, slab: u64) -> Rec<'p> {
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
    pub(super) fn rec_at<P: Pages>(pages: &P, ra: usize, i: usize) -> Rec<'_> {
        let seg = ra & !(SEG - 1);
        Rec {
            head: pages.words(seg + HEADS + i * HEAD_WORDS * 8, HEAD_WORDS),
            local: pages.words(ra, BITMAP_WORDS),
            remote: pages.words(ra + REMOTE_OFF, BITMAP_WORDS),
            any: &pages.words(seg + SEG_REMOTE, 1)[0],
        }
    }

    /// The lowest free run of `need` units (a power of two) aligned to its length outside the
    /// last chunk, else a whole free chunk: (first unit, length). Slab `i`'s own slot counts as
    /// free (it is being replaced). Cold: only once the upward step is spent.
    #[cold]
    #[inline(never)]
    pub(super) fn find_gap(heads: &[AtomicU64], i: usize, need: usize) -> (usize, usize) {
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

    pub(super) fn slab_base<P: Pages>(&self, pages: &P, slab: u64) -> usize {
        let (seg, i) = (uz(slab / w64(SLABS)), uz(slab % w64(SLABS)));
        self.seg_base(pages, seg) + META + i * SLAB
    }

    // ------------------------------------------------------------------------- segments

    /// Map a new segment for `shard` and register it: its registry index and the slabs mapped.
    pub(super) fn new_segment<S: Sys, P: Pages>(&self, sys: &S, pages: &P, shard: usize) -> Option<(usize, usize)> {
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
    pub(super) fn map_seg_gen<P: Pages>(&self, pages: &P, g: usize, len: usize) -> Option<()> {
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
    pub(super) fn map_later_segment<P: Pages>(&self, pages: &P, shard: usize) -> Option<usize> {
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
    pub(super) fn held_elsewhere<P: Pages>(&self, pages: &P, shard: usize) -> bool {
        let held = (1..SHARDS).map(|i| &self.shards[(shard + i) % SHARDS]).any(|sh| {
            sh.empty.load(Relaxed) != 0
                || (sh.seg.load(Relaxed) != 0 && sh.next_slab.load(Relaxed) < sh.mapped.load(Relaxed))
        });
        held && pages.address_limit().is_some()
    }

    /// The registry index and base of the segment containing `addr`. Lock-free.
    #[inline]
    pub(super) fn find_seg<P: Pages>(&self, pages: &P, addr: usize) -> Option<(usize, usize)> {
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
    pub(super) fn find_seg_more<P: Pages>(
        &self, pages: &P, key: u64, ngens: usize, c: usize,
    ) -> Option<(usize, usize)> {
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
    pub(super) fn take_slab<S: Sys, P: Pages>(&self, sys: &S, pages: &P, shard: usize) -> Option<u64> {
        if let Some(s) = self.take_held(pages, shard) {
            return Some(s);
        }
        let sh = &self.shards[shard];
        // The current segment's mapped part is spent but its window is not: grow it in place.
        // The test stays here and the growth out of line, so a program whose heap fits a new
        // segment's first SEG_FIRST slabs (start-up) neither runs nor carries it.
        if sh.seg.load(Relaxed) != 0
            && sh.mapped.load(Relaxed) < SLABS
            && let Some(s) = self.grow_segment(pages, shard)
        {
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
    pub(super) fn grow_segment<P: Pages>(&self, pages: &P, shard: usize) -> Option<u64> {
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
    pub(super) fn pop_empty<P: Pages>(&self, pages: &P, sh: &Shard) -> Option<u64> {
        let s = sh.empty.load(Relaxed).checked_sub(1)?;
        let next = self.head_of(pages, s).first().map_or(0, |w| rec_next(w.load(Relaxed)));
        sh.empty.store(next, Relaxed);
        sh.empties.fetch_sub(1, Relaxed);
        Some(s)
    }

    /// Failure path only: `shard` could not supply a slab (no segment fits, as under an
    /// address-space limit), so take one the other shards already hold, each once and under its
    /// own lock alone (no lock is held across the visits, so the lock order is untouched). The
    /// slab keeps its segment's home shard (`adopt`), so a free returns it there (`release_slab`).
    #[cold]
    #[inline(never)]
    pub(super) fn take_elsewhere<S: Sys, P: Pages>(&self, sys: &S, pages: &P, shard: usize, c: usize) -> Option<u64> {
        (1..SHARDS).find_map(|i| {
            let other = (shard + i) % SHARDS;
            let _g = self.shards[other].lock.lock(sys);
            self.take_held(pages, other).inspect(|&s| self.place_bits(pages, s, c))
        })
    }

    /// Slab `i`'s fixed-size head line in the segment at `base`.
    #[inline(always)]
    pub(super) fn slab_line<P: Pages>(pages: &P, base: usize, i: usize) -> Option<&[AtomicU64; HEAD_WORDS]> {
        pages.words(base + HEADS + i * HEAD_WORDS * 8, HEAD_WORDS).first_chunk()
    }
}
