//! Thread cache lookup, allocation, parking/unparking, and cooling.

use super::*;

impl Heap {
    #[cold]
    #[inline(never)]
    pub(super) fn cache_addr_more<P: Pages>(&self, pages: &P, i: usize, c: usize) -> usize {
        let (g, o) = gen_of_with(i, c, CACHE_GEN1);
        if g >= self.cache_ngens.load(Acquire) {
            return 0;
        }
        uz(pages.words(self.cache_tab[g].load(Acquire), gen_len_with(g, c, CACHE_GEN1))[o].load(Acquire))
    }

    #[inline]
    pub(super) fn cache_at<'p, P: Pages>(&self, pages: &'p P, id: u64) -> Option<Cache<'p>> {
        let addr = self.cache_addr(pages, id);
        if addr == 0 {
            return None;
        }
        Self::cache_of(pages, addr)
    }

    /// The calling thread's cache, taking a parked one or making one on first use.
    #[inline]
    pub(super) fn cache<'p, S: Sys, P: Pages>(&self, sys: &S, pages: &'p P) -> Option<Cache<'p>> {
        self.cache_from(sys, pages, pages.cache_word())
    }

    /// The calling thread's cache from an already-read cache word.
    #[inline]
    pub(super) fn cache_from<'p, S: Sys, P: Pages>(&self, sys: &S, pages: &'p P, addr: usize) -> Option<Cache<'p>> {
        match addr {
            0 => self.first_cache(sys, pages),
            addr => Self::cache_of(pages, addr),
        }
    }

    /// The cache at `addr` (a value of a thread's cache word).
    #[inline]
    pub(super) fn cache_of<P: Pages>(pages: &P, addr: usize) -> Option<Cache<'_>> {
        // `words` returns exactly the words asked for; the check folds away when it is inlined.
        pages.words(addr, CACHE_WORDS).first_chunk().map(|w| Cache { w })
    }

    /// The bitmaps of the slab record at `addr`, as fixed-size arrays (C6, as [`Cache`]).
    #[inline(always)]
    pub(super) fn record_words<P: Pages>(pages: &P, addr: usize) -> Option<Bits<'_>> {
        Some(Bits {
            local: pages.words(addr, BITMAP_WORDS).first_chunk()?,
            remote: pages.words(addr + REMOTE_OFF, BITMAP_WORDS).first_chunk()?,
            any: pages.words((addr & !(SEG - 1)) + SEG_REMOTE, 1).first()?,
        })
    }

    /// The calling thread's cache if it has one.
    pub(super) fn own_cache<P: Pages>(pages: &P) -> Option<Cache<'_>> {
        match pages.cache_word() {
            0 => None,
            addr => Self::cache_of(pages, addr),
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn unpark<S: Sys, P: Pages>(&self, sys: &S, pages: &P, shard: usize) -> Option<u64> {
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
    pub(super) fn unpark_elsewhere<S: Sys, P: Pages>(&self, sys: &S, pages: &P, shard: usize) -> Option<u64> {
        (1..SHARDS).find_map(|i| self.unpark(sys, pages, (shard + i) % SHARDS))
    }

    /// Allocate and publish generation `g` of the cache table under `grow`.
    #[cold]
    #[inline(never)]
    pub(super) fn map_tab_gen<P: Pages>(&self, pages: &P, g: usize, cap: usize) -> Option<()> {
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
    pub(super) fn map_chunk<P: Pages>(&self, pages: &P, shard: usize) -> Option<()> {
        let chunk = pages.map(CACHE_CHUNK, PAGE, self.node_for(shard))?;
        self.cache_room.store(chunk, Relaxed);
        self.cache_left.store(CACHE_CHUNK, Relaxed);
        Some(())
    }

    pub(super) fn new_cache<S: Sys, P: Pages>(&self, sys: &S, pages: &P, shard: usize) -> Option<u64> {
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

    /// Out of line: it runs once per thread exit, and its bytes stay out of the start-up text
    /// that inlines [`Heap::park`].
    #[cold]
    #[inline(never)]
    pub(super) fn park_cache<S: Sys, P: Pages>(&self, sys: &S, pages: &P, c: &Cache<'_>) {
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
    pub(super) fn push_parked<'p, S: Sys, P: Pages>(
        &self, sys: &S, pages: &'p P, sh: &Shard, c: &Cache<'_>, how: u64,
    ) -> Option<Cache<'p>> {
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

    /// Cool a parked cache `k` within `budget` warm bytes (D-3.33).
    #[cold]
    #[inline(never)]
    pub(super) fn cool<S: Sys, P: Pages>(&self, sys: &S, pages: &P, k: &Cache<'_>, budget: usize) -> bool {
        let (mut left, mut warm) = (budget, false);
        for c in 0..NCLASSES {
            let q = uz(k.aux(c, AK_REUSE));
            if q != 0 {
                k.set_aux(c, AK_REUSE, 0);
                self.flush_reuse(pages, k, c, q);
            }
            let Some(s) = k.cur(c).checked_sub(1) else { continue };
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
    pub(super) fn touched(k: &Cache<'_>, c: usize) -> usize {
        (k.end(c) * 64 * CLASSES[c]).min(SLAB)
    }
}
