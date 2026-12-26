//! Heap maintenance and introspection: `trim`, `stats`, and parked-cache inspection.

use super::*;

impl Heap {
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
                    .filter(|&c| k.cur(c).checked_sub(1).is_some_and(|s| Self::live_bits(&k, self.record(pages, s), c) == 0))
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
