//! Large blocks (D-3.13): a mapping each, recorded in the large table, and the thread
//! caches' keepers of freed ones, and the hand-over pool of exited threads' ones.

use super::*;

impl Heap {
    /// Generation `g` of the large table.
    pub(super) fn large_gen<'p, P: Pages>(&self, pages: &'p P, g: usize) -> &'p [AtomicU64] {
        pages.words(self.large_table[g].load(Acquire), (self.large_cap.load(Relaxed) << g) * 2)
    }

    /// The generation a new large block is entered in (the large lock held): the newest, or a
    /// new one when the newest is three quarters full. Its index.
    pub(super) fn large_insert_gen<P: Pages>(&self, pages: &P) -> Option<usize> {
        self.choose_capacities(pages);
        let cap = self.large_cap.load(Relaxed);
        let n = self.large_ngens.load(Relaxed);
        if n > 0 && self.large_used[n - 1].load(Relaxed) < (cap << (n - 1)) / 4 * 3 {
            return Some(n - 1);
        }
        if n >= GENS {
            return None;
        }
        if n > 0 {
            self.recheck_limit(pages);
        }
        let t = pages.map((cap << n) * 2 * 8, PAGE, None)?;
        self.large_table[n].store(t, Release);
        self.large_used[n].store(0, Relaxed);
        self.large_ngens.store(n + 1, Release);
        Some(n)
    }

    /// The table slot holding `addr`, or the first free slot for it.
    pub(super) fn large_slot(t: &[AtomicU64], addr: usize, insert: bool) -> Option<usize> {
        let key = w64(addr);
        let cap = t.len() / 2;
        let mut i = uz((key >> 12).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 44) & (cap - 1);
        let mut tomb = None;
        for _ in 0..cap {
            let k = t[2 * i].load(Acquire);
            if k == key {
                return Some(i);
            }
            if k == 0 {
                return if insert { tomb.or(Some(i)) } else { None };
            }
            if k == TOMBSTONE && tomb.is_none() {
                tomb = Some(i);
            }
            i = (i + 1) & (cap - 1);
        }
        if insert { tomb } else { None }
    }

    /// The live (or cached) large block at `addr`: its table slot and length word. Lock-free.
    pub(super) fn large_find<'p, P: Pages>(
        &self, pages: &'p P, addr: usize,
    ) -> Result<(&'p [AtomicU64], usize, u64), Misuse> {
        for g in (0..self.large_ngens.load(Acquire)).rev() {
            let t = self.large_gen(pages, g);
            if let Some(i) = Self::large_slot(t, addr, false) {
                return Ok((t, i, t[2 * i + 1].load(Acquire)));
            }
        }
        Err(Misuse::InvalidPointer)
    }

    pub(super) fn alloc_large<M: Mode, S: Sys, P: Pages>(
        &self, m: M, sys: &S, pages: &P, k: Option<&Cache<'_>>, size: usize, align: usize,
    ) -> Option<Block> {
        let len = size.max(1).checked_next_multiple_of(PAGE)?;
        if self.handover_bytes.load(Relaxed) != 0
            && let Some(b) = self.reuse_handover(m, sys, pages, len, align)
        {
            return Some(b);
        }
        if let Some(k) = k {
            if let Some(b) = self.reuse_large(m, pages, k, len, align) {
                return Some(b);
            }
            self.large_miss(m, sys, pages, k);
        }
        let shard = k.map_or(0, |k| uz(k.get(C_SHARD)));
        self.map_large(m, sys, pages, len, align, shard, 0)
    }

    /// A new mapping of `len` bytes (a multiple of [`PAGE`], with [`LARGE_FLAGS`] bits clear) at
    /// `align` for a large block of `shard`, recorded in the large table with length-word `flags`.
    #[allow(clippy::too_many_arguments)] // the mode is zero-sized: nothing is passed for it
    pub(super) fn map_large<M: Mode, S: Sys, P: Pages>(
        &self, m: M, sys: &S, pages: &P, len: usize, align: usize, shard: usize, flags: u64,
    ) -> Option<Block> {
        if w64(len) & LARGE_FLAGS != 0 {
            return None;
        }
        let addr = pages.map(len, align.max(PAGE), self.node_for(shard))?;
        if flags & SECURE != 0 {
            pages.exclude_from_dumps(addr, len);
        }
        let recorded = {
            let _g = self.large.lock(m, sys);
            self.large_insert_gen(pages).and_then(|g| {
                let t = self.large_gen(pages, g);
                let i = Self::large_slot(t, addr, true)?;
                if t[2 * i].load(Relaxed) == 0 {
                    m.add(&self.large_used[g], 1, Relaxed);
                }
                t[2 * i + 1].store(w64(len) | flags, Relaxed);
                t[2 * i].store(w64(addr), Release);
                m.add(&self.large_count, 1, Relaxed);
                m.add(&self.large_mapped, len, Relaxed);
                self.note_peaks(m);
                Some(())
            })
        };
        if recorded.is_none() {
            pages.unmap(addr, len);
            return None;
        }
        Some(Block { addr, usable: len, zeroed: true })
    }

    /// Raise the high-water marks to the current large-block counts (the large lock held).
    pub(super) fn note_peaks<M: Mode>(&self, m: M) {
        let (count, mapped) = (self.large_count.load(Relaxed), self.large_mapped.load(Relaxed));
        m.max(&self.peak_large_blocks, count, Relaxed);
        m.max(&self.peak_large_mapped, mapped, Relaxed);
        m.max(&self.peak_mapped, mapped + self.seg_mapped.load(Relaxed), Relaxed);
    }

    /// A kept large block of at least `len` bytes (and at most twice that plus 1 MiB) at
    /// `align`, taken out of cache `k`. A hit is one of the cache's large operations.
    pub(super) fn reuse_large<M: Mode, P: Pages>(
        &self, m: M, pages: &P, k: &Cache<'_>, len: usize, align: usize,
    ) -> Option<Block> {
        let kept = Kept(k);
        let (fit, addr, l) =
            (0..kept.n()).map(|e| (e, kept.entry(e))).find_map(|(e, (a, l))| serves(a, l, len, align).then_some((e, a, l)))?;
        kept.remove(fit, TICK);
        m.sub(&self.large_kept, l, Relaxed);
        let (t, i, _) = self.large_find(pages, addr).ok()?;
        m.and(&t[2 * i + 1], !CACHED, AcqRel);
        Some(Block { addr, usable: l, zeroed: false })
    }

    /// Unmap kept large blocks of cache `k`, oldest first, until at most `keep` remain.
    pub(super) fn drop_large<M: Mode, S: Sys, P: Pages>(&self, m: M, sys: &S, pages: &P, k: &Cache<'_>, keep: usize) {
        while Kept(k).n() > keep {
            self.drop_oldest(m, sys, pages, k);
        }
    }

    /// Unmap cache `k`'s oldest kept large block (it has one).
    fn drop_oldest<M: Mode, S: Sys, P: Pages>(&self, m: M, sys: &S, pages: &P, k: &Cache<'_>) {
        let (addr, len) = Kept(k).entry(0);
        Kept(k).remove(0, 0);
        m.sub(&self.large_kept, len, Relaxed);
        self.unmap_large(m, sys, pages, addr, len);
    }

    /// A large mapping is about to be made for cache `k`: one of its large operations, and its
    /// kept blocks unused for [`LARGE_AGE`] of them are dropped.
    pub(super) fn large_miss<M: Mode, S: Sys, P: Pages>(&self, m: M, sys: &S, pages: &P, k: &Cache<'_>) {
        Kept(k).tick();
        while Kept(k).oldest_age().is_some_and(|a| a >= LARGE_AGE) {
            self.drop_oldest(m, sys, pages, k);
        }
    }

    /// Keep the freed large block `addr` (`len` bytes) in cache `k` for reuse (D-3.13), or
    /// `false`: it does not fit. The cache's blocks unused for [`LARGE_AGE`] of its large
    /// operations go, then its oldest while the process is over the large bound
    /// ([`Heap::set_keep_large`]; it shrinks when threads exit) or the block does not fit: a
    /// cache keeps at most [`LARGE_KEEP`] blocks and [`LARGE_KEEP_BYTES`]. The bound is read
    /// without a lock, so racing frees can pass it by a block each. Only `k`'s own blocks are
    /// dropped: when other caches hold the bound, the block goes.
    #[inline]
    fn keep_freed<M: Mode, S: Sys, P: Pages>(
        &self, m: M, sys: &S, pages: &P, k: &Cache<'_>, addr: usize, len: usize,
    ) -> bool {
        let kept = Kept(k);
        if kept.n() != 0 {
            return self.keep_beside(m, sys, pages, k, addr, len);
        }
        // Nothing kept, as in a hot loop of one size: nothing to age or make room in.
        kept.tick();
        if len > LARGE_KEEP_BYTES {
            return false;
        }
        if self.large_kept.load(Relaxed) + len > self.large_bound.load(Relaxed) {
            // Over the bound: the hand-over pool's blocks go before this one.
            self.shed_handover(m, sys, pages, len);
            if self.large_kept.load(Relaxed) + len > self.large_bound.load(Relaxed) {
                return false;
            }
        }
        kept.push(addr, len);
        m.add(&self.large_kept, len, Relaxed);
        true
    }

    /// [`Heap::keep_freed`] when cache `k` keeps blocks already: out of line, so the empty case
    /// stays small.
    #[inline(never)]
    fn keep_beside<M: Mode, S: Sys, P: Pages>(
        &self, m: M, sys: &S, pages: &P, k: &Cache<'_>, addr: usize, len: usize,
    ) -> bool {
        let kept = Kept(k);
        kept.tick();
        let bound = self.large_bound.load(Relaxed);
        let fits = len <= bound.min(LARGE_KEEP_BYTES);
        let (add, mut bytes) = (if fits { len } else { 0 }, kept.bytes());
        // Over the bound: the hand-over pool's blocks go before this cache's own.
        if self.large_kept.load(Relaxed) + add > bound {
            self.shed_handover(m, sys, pages, add);
        }
        while let Some(age) = kept.oldest_age() {
            let over = self.large_kept.load(Relaxed) + add > bound;
            let full = over || fits && (kept.n() >= LARGE_KEEP || bytes + len > LARGE_KEEP_BYTES);
            if age < LARGE_AGE && !full {
                break;
            }
            bytes -= kept.entry(0).1;
            self.drop_oldest(m, sys, pages, k);
        }
        if !fits || self.large_kept.load(Relaxed) + len > bound {
            return false;
        }
        kept.push(addr, len);
        m.add(&self.large_kept, len, Relaxed);
        true
    }

    pub(super) fn unmap_large<M: Mode, S: Sys, P: Pages>(&self, m: M, sys: &S, pages: &P, addr: usize, len: usize) {
        {
            let _g = self.large.lock(m, sys);
            if let Ok((t, i, _)) = self.large_find(pages, addr) {
                t[2 * i].store(TOMBSTONE, Release);
                m.sub(&self.large_count, 1, Relaxed);
                m.sub(&self.large_mapped, len, Relaxed);
            }
        }
        pages.unmap(addr, len);
    }

    pub(super) fn free_large<M: Mode, S: Sys, P: Pages>(
        &self, m: M, sys: &S, pages: &P, addr: usize,
    ) -> Result<(), Misuse> {
        let (t, i, lw) = self.large_find(pages, addr)?;
        if lw & CACHED != 0 || m.or(&t[2 * i + 1], CACHED, AcqRel) & CACHED != 0 {
            return Err(Misuse::DoubleFree);
        }
        let len = len_of(lw);
        if lw & SECURE != 0 {
            // The CACHED bit just set makes this call the block's only owner: zeroed while
            // still mapped, then unmapped. Never kept, so nothing later releases it again.
            pages.wipe(addr, len);
            self.unmap_large(m, sys, pages, addr, len);
            return Ok(());
        }
        if self.handover_bytes.load(Relaxed) != 0 {
            self.age_handover(m, sys, pages);
        }
        if !self.cache(sys, pages).is_some_and(|k| self.keep_freed(m, sys, pages, &k, addr, len)) {
            self.unmap_large(m, sys, pages, addr, len);
        }
        Ok(())
    }

    /// The hand-over pool's allowance in bytes.
    fn handover_allowance(&self) -> usize {
        self.handover_large.load(Relaxed).checked_sub(1).unwrap_or(HANDOVER_LARGE_BYTES)
    }

    /// Hand-over pool entry `e`: (address, length, stamp). The large lock held.
    fn handover_entry(&self, e: usize) -> (usize, usize, usize) {
        let h = &self.handover;
        (h[3 * e].load(Relaxed), h[3 * e + 1].load(Relaxed), h[3 * e + 2].load(Relaxed))
    }

    /// Take the oldest hand-over pool entry for which `pick(address, length, age)` holds out of
    /// the pool: its address and length. The age counts process-wide large operations.
    fn handover_take<M: Mode, S: Sys>(
        &self, m: M, sys: &S, pick: impl Fn(usize, usize, usize) -> bool,
    ) -> Option<(usize, usize)> {
        let _g = self.large.lock(m, sys);
        let (n, now) = (self.handover_n.load(Relaxed), self.handover_clock.load(Relaxed));
        let e = (0..n).find(|&e| {
            let (a, l, s) = self.handover_entry(e);
            pick(a, l, now.wrapping_sub(s))
        })?;
        let (addr, len, _) = self.handover_entry(e);
        for j in 3 * e..3 * (n - 1) {
            self.handover[j].store(self.handover[j + 3].load(Relaxed), Relaxed);
        }
        self.handover_n.store(n - 1, Relaxed);
        m.sub(&self.handover_bytes, len, Relaxed);
        Some((addr, len))
    }

    /// Unmap a kept block taken out of the hand-over pool.
    fn drop_handed<M: Mode, S: Sys, P: Pages>(&self, m: M, sys: &S, pages: &P, (addr, len): (usize, usize)) {
        m.sub(&self.large_kept, len, Relaxed);
        self.unmap_large(m, sys, pages, addr, len);
    }

    /// A process-wide large operation while the hand-over pool holds a block: its blocks unused
    /// for [`LARGE_AGE`] of them are unmapped, so an idle pool empties.
    #[cold]
    #[inline(never)]
    fn age_handover<M: Mode, S: Sys, P: Pages>(&self, m: M, sys: &S, pages: &P) {
        m.add(&self.handover_clock, 1, Relaxed);
        while let Some(e) = self.handover_take(m, sys, |_, _, age| age >= uz(LARGE_AGE)) {
            self.drop_handed(m, sys, pages, e);
        }
    }

    /// A block for a large allocation of `len` bytes at `align` out of the hand-over pool, which
    /// holds one (D-3.13): it takes the pool's blocks before the thread's own.
    #[cold]
    #[inline(never)]
    fn reuse_handover<M: Mode, S: Sys, P: Pages>(
        &self, m: M, sys: &S, pages: &P, len: usize, align: usize,
    ) -> Option<Block> {
        self.age_handover(m, sys, pages);
        let (addr, l) = self.handover_take(m, sys, |a, l, _| serves(a, l, len, align))?;
        m.sub(&self.large_kept, l, Relaxed);
        let (t, i, _) = self.large_find(pages, addr).ok()?;
        m.and(&t[2 * i + 1], !CACHED, AcqRel);
        Some(Block { addr, usable: l, zeroed: false })
    }

    /// Unmap the hand-over pool's blocks, oldest first, while the process would keep more than
    /// its large bound with `need` more bytes (`usize::MAX`: all of them). Whether any went.
    #[cold]
    #[inline(never)]
    pub(super) fn shed_handover<M: Mode, S: Sys, P: Pages>(&self, m: M, sys: &S, pages: &P, need: usize) -> bool {
        let mut shed = false;
        while self.handover_bytes.load(Relaxed) != 0
            && self.large_kept.load(Relaxed).saturating_add(need) > self.large_bound.load(Relaxed)
        {
            let Some(e) = self.handover_take(m, sys, |_, _, _| true) else { break };
            self.drop_handed(m, sys, pages, e);
            shed = true;
        }
        shed
    }

    /// Cache `c`'s thread is exiting (the large bound already lowered for it): its newest kept
    /// large blocks within the hand-over allowance and [`HANDOVER_SLOTS`] go to the hand-over
    /// pool, displacing the pool's oldest, and the rest are unmapped; then the pool's oldest go
    /// while the process keeps more than its bound (D-3.13).
    pub(super) fn hand_over<M: Mode, S: Sys, P: Pages>(&self, m: M, sys: &S, pages: &P, c: &Cache<'_>) {
        let kept = Kept(c);
        let (allow, n) = (self.handover_allowance(), kept.n());
        let (mut from, mut bytes) = (n, 0);
        while from > 0 && n - from < HANDOVER_SLOTS && bytes + kept.entry(from - 1).1 <= allow {
            from -= 1;
            bytes += kept.entry(from).1;
        }
        self.drop_large(m, sys, pages, c, n - from);
        while kept.n() != 0 {
            let (addr, len) = kept.entry(0);
            kept.remove(0, 0);
            self.handover_push(m, sys, pages, addr, len, allow);
        }
        self.shed_handover(m, sys, pages, 0);
    }

    /// Put kept block `addr` (`len` bytes) in the hand-over pool, its oldest unmapped while it
    /// would hold more than [`HANDOVER_SLOTS`] blocks or `allow` bytes.
    fn handover_push<M: Mode, S: Sys, P: Pages>(&self, m: M, sys: &S, pages: &P, addr: usize, len: usize, allow: usize) {
        loop {
            {
                let _g = self.large.lock(m, sys);
                let n = self.handover_n.load(Relaxed);
                if n < HANDOVER_SLOTS && self.handover_bytes.load(Relaxed) + len <= allow {
                    let h = &self.handover;
                    h[3 * n].store(addr, Relaxed);
                    h[3 * n + 1].store(len, Relaxed);
                    h[3 * n + 2].store(self.handover_clock.load(Relaxed), Relaxed);
                    self.handover_n.store(n + 1, Relaxed);
                    m.add(&self.handover_bytes, len, Relaxed);
                    return;
                }
            }
            match self.handover_take(m, sys, |_, _, _| true) {
                Some(e) => self.drop_handed(m, sys, pages, e),
                None => return self.drop_handed(m, sys, pages, (addr, len)),
            }
        }
    }

    /// The process-wide bound on kept large blocks: the kept bytes ([`Heap::set_keep_large`])
    /// or a quarter of them per live thread, whichever is more. Recomputed when the live count
    /// changes, until the count read is the count after the store.
    pub(super) fn reset_large_bound(&self) {
        let b = self.keep_large.load(Relaxed).checked_sub(1).unwrap_or(KEEP_LARGE_BYTES);
        loop {
            let live = self.live_caches.load(Acquire);
            self.large_bound.store(b.max((b / 4).saturating_mul(live)), Relaxed);
            if self.live_caches.load(Acquire) == live {
                return;
            }
        }
    }

    pub(super) fn kept_large(k: &Cache<'_>) -> usize {
        Kept(k).n()
    }

    /// The large block at `addr` (`len` bytes) moved or grown in place to `new_len` bytes by the
    /// kernel (`mremap`), its table entry moved with it; `None` (nothing changed) if it cannot be.
    pub(super) fn remap_large<M: Mode, S: Sys, P: Pages>(
        &self, m: M, sys: &S, pages: &P, addr: usize, len: usize, new_len: usize,
    ) -> Option<Block> {
        if w64(new_len) & LARGE_FLAGS != 0 {
            return None;
        }
        let _g = self.large.lock(m, sys);
        // Reserve a generation with a free slot before remapping so insertion cannot fail after
        // the kernel moves the mapping.
        let g = self.large_insert_gen(pages)?;
        let nb = pages.remap(addr, len, new_len)?;
        if let Ok((t, i, _)) = self.large_find(pages, addr) {
            t[2 * i].store(TOMBSTONE, Release);
        }
        let t = self.large_gen(pages, g);
        // `large_insert_gen` guarantees `g` is below 3/4 load (at least 1/4 empty slots) while
        // `_g` stays held, so re-insertion of `nb` must find a slot.
        let slot = Self::large_slot(t, nb, true);
        debug_assert!(slot.is_some(), "pre-reserved large-table generation had no free slot");
        if let Some(j) = slot {
            if t[2 * j].load(Relaxed) == 0 {
                m.add(&self.large_used[g], 1, Relaxed);
            }
            t[2 * j + 1].store(w64(new_len), Relaxed);
            t[2 * j].store(w64(nb), Release);
        }
        m.add(&self.large_mapped, new_len, Relaxed);
        m.sub(&self.large_mapped, len, Relaxed);
        self.note_peaks(m);
        Some(Block { addr: nb, usable: new_len, zeroed: false })
    }
}

/// Whether a kept large block at `addr` (`l` bytes) serves a request of `len` bytes at `align`: it
/// is at least that long, at most twice that plus 1 MiB, and aligned (D-3.13).
fn serves(addr: usize, l: usize, len: usize, align: usize) -> bool {
    l >= len && l <= len.saturating_mul(2).saturating_add(1 << 20) && addr.is_multiple_of(align.max(PAGE))
}

/// A kept large block unused for this many of its cache's large operations (allocations and
/// frees of large blocks) goes at the cache's next large free or new mapping (D-3.13).
pub const LARGE_AGE: u64 = 64;
/// The cache's large word ([`C_LARGE_N`]): its kept-block count below `TICK`, its clock of large
/// operations above.
const N_MASK: u64 = TICK - 1;
const TICK: u64 = 1 << 8;
/// An entry's length word holds, below [`PAGE`], the clock when the block was kept; the clock and
/// the stamps count modulo `PAGE`, which [`LARGE_AGE`] stays well below.
const STAMP: u64 = (1 << 12) - 1;
const _: () = assert!(PAGE == 1 << 12 && LARGE_KEEP < (1 << 8) && LARGE_AGE < STAMP / 2);

/// A cache's kept large blocks: entries (address, length | stamp), oldest first. Stamps never
/// decrease along the list, so the blocks past the age are a prefix of it.
struct Kept<'a, 'p>(&'a Cache<'p>);

impl Kept<'_, '_> {
    #[inline]
    fn n(&self) -> usize {
        uz(self.0.get(C_LARGE_N) & N_MASK)
    }

    #[inline]
    fn tick(&self) {
        self.0.set(C_LARGE_N, self.0.get(C_LARGE_N).wrapping_add(TICK));
    }

    /// Entry `e`: (address, length).
    #[inline]
    fn entry(&self, e: usize) -> (usize, usize) {
        (uz(self.0.get(C_LARGE + 2 * e)), uz(self.0.get(C_LARGE + 2 * e + 1) & !STAMP))
    }

    #[inline]
    fn bytes(&self) -> usize {
        (0..self.n()).map(|e| self.entry(e).1).sum()
    }

    /// The large operations since the oldest entry was kept, if there is one.
    #[inline]
    fn oldest_age(&self) -> Option<u64> {
        let clock = self.0.get(C_LARGE_N) / TICK;
        (self.n() > 0).then(|| clock.wrapping_sub(self.0.get(C_LARGE + 1)) & STAMP)
    }

    /// Entry `e` removed (the later ones move down), the clock moved on by `tick`.
    #[inline]
    fn remove(&self, e: usize, tick: u64) {
        let w = self.0.get(C_LARGE_N);
        for j in e + 1..uz(w & N_MASK) {
            self.0.set(C_LARGE + 2 * j - 2, self.0.get(C_LARGE + 2 * j));
            self.0.set(C_LARGE + 2 * j - 1, self.0.get(C_LARGE + 2 * j + 1));
        }
        self.0.set(C_LARGE_N, (w - 1).wrapping_add(tick));
    }

    /// A new newest entry (the cache has room).
    #[inline]
    fn push(&self, addr: usize, len: usize) {
        let w = self.0.get(C_LARGE_N);
        let n = uz(w & N_MASK);
        self.0.set(C_LARGE + 2 * n, w64(addr));
        self.0.set(C_LARGE + 2 * n + 1, w64(len) | ((w / TICK) & STAMP));
        self.0.set(C_LARGE_N, w + 1);
    }
}
