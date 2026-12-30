//! Current/partial/reuse slab allocation, retirement, spill, growth, and partial lists.

use super::*;

impl Heap {
    /// Compute the searched bitmap word count for a partially opened slab frontier.
    #[cold]
    #[inline(never)]
    pub(super) fn front_end(head: &[AtomicU64; HEAD_WORDS], w: u64, front: usize, word: usize, words: usize) -> usize {
        let end = (front + word - 1).checked_div(word).unwrap_or(0).max(1).min(words);
        let new_front = end * word;
        if new_front != front {
            head[R_BITS].store(with_front(w, new_front), Release);
        }
        end
    }

    /// Adopt an empty slab from a shard at already-resolved `(base, head)` for class `c` of
    /// cache `k`.
    pub(super) fn adopt_at<P: Pages>(pages: &P, k: &Cache<'_>, c: usize, base: usize, head: &[AtomicU64; HEAD_WORDS]) {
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
    pub(super) fn take_reuse<P: Pages>(pages: &P, k: &Cache<'_>, c: usize, respect_front: bool) -> Option<Block> {
        if respect_front && k.cur(c) != 0 && k.end(c) < blocks(c).div_ceil(64) {
            return None;
        }
        let addr = uz(k.aux(c, AK_REUSE));
        if addr == 0 {
            return None;
        }
        k.set_aux(c, AK_REUSE, 0);
        let base = addr & !(SEG - 1);
        let within = addr - base - META;
        let si = within >> SLAB_SHIFT;
        let head = pages.words(base + HEADS + si * HEAD_WORDS * 8, HEAD_WORDS);
        let meta = SLAB_META[c & 63];
        let off16 = w64((within & (SLAB - 1)) >> 4);
        if off16 >= meta >> 48 {
            return None;
        }
        let q = (off16 * (meta & 0xffff)) >> 14;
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
        head[R_USED].store(if used == w64(blocks(c)) { used } else { (uw & !USED_MASK) | used }, Relaxed);
        Some(Block { addr, usable: uz((meta >> 12) & 0x1fff0), zeroed: false })
    }

    /// Ensure a slab referenced only by `K_REUSE` is listed on `K_PARTIAL` before parking.
    #[cold]
    #[inline(never)]
    pub(super) fn flush_reuse<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, addr: usize) {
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
    // TIER(Heap::alloc_slow): inline small-class slab allocation from the thread cache.
    pub(super) fn alloc_small<S: Sys, P: Pages>(&self, sys: &S, pages: &P, k: &Cache<'_>, c: usize) -> Option<Block> {
        if c >= NCLASSES {
            return None;
        }
        loop {
            if k.cur(c) != 0
                && let Some(b) = Self::take_current(pages, k, c)
            {
                return Some(b);
            }
            if k.aux(c, AK_REUSE) != 0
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
    pub(super) fn alloc_large_dispatch<S: Sys, P: Pages>(
        &self, sys: &S, pages: &P, k: Option<&Cache<'_>>, size: usize, align: usize,
    ) -> Option<Block> {
        crate::with_mode!(m => self.alloc_large(m, sys, pages, k, size, align))
    }

    /// [`Heap::alloc_small`] of class `c` found no block: a freed block of a class above
    /// ([`Heap::spill`]) when `c` holds the spill hint, else a new slab; failing those, a mapping
    /// of its own. Out of line, so that the refill that takes a slab carries nothing of the spill.
    // TIER(Heap::alloc_small): its cold side; cbench_malloc rows +0.0 instr/call, a spilled malloc 655 (D-3.34).
    #[cold]
    #[inline(never)]
    pub(super) fn alloc_small_failed<S: Sys, P: Pages>(
        &self, sys: &S, pages: &P, k: Option<&Cache<'_>>, size: usize, align: usize,
    ) -> Option<Block> {
        if let (Some(k), Some(c)) = (k, class_for(size, align))
            && k.aux(c, AK_PARTIAL) & SPILL_HINT != 0
        {
            if let Some(b) = self.spill(pages, k, c, align) {
                return Some(b);
            }
            // Set again when a class above lists a slab.
            k.set_aux(c, AK_PARTIAL, k.aux(c, AK_PARTIAL) & !SPILL_HINT);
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
    pub(super) fn take_current<P: Pages>(pages: &P, k: &Cache<'_>, c: usize) -> Option<Block> {
        let m = k.class(c, HK_FREE);
        if m == 0 {
            return None;
        }
        let rec = uz(k.class(c, HK_REC));
        let local = pages.words(rec, BITMAP_WORDS).first_chunk::<BITMAP_WORDS>()?;
        let (j, v) = k.free_word(c, m, local)?;
        let b = (!v).trailing_zeros();
        let j = j & (BITMAP_WORDS - 1);
        local[j].store(v | v.wrapping_add(1), Relaxed);
        let size = CLASSES[c];
        let wbase = (uz(k.class(c, HK_WBASE)) & !(SLAB - 1)) + (j << 6) * size;
        k.set_class(c, HK_WORD, w64(rec + j * 8));
        k.set_class(c, HK_WBASE, w64(wbase));
        Some(Block { addr: wbase + uz(u64::from(b)) * size, usable: size, zeroed: false })
    }

    /// Count live bits in a partially full current slab when retiring it.
    #[cold]
    #[inline(never)]
    pub(super) fn live_bits_current<P: Pages>(pages: &P, k: &Cache<'_>, c: usize) -> usize {
        let local = pages.words(uz(k.class(c, HK_REC)), BITMAP_WORDS);
        let n = blocks(c);
        let words = n.div_ceil(64).min(BITMAP_WORDS);
        let end = k.end(c).min(words);
        let set: usize = local.iter().take(end).map(|w| uz(u64::from(w.load(Relaxed).count_ones()))).sum();
        if end == words { set.saturating_sub(words * 64 - n) } else { set }
    }

    /// Retire the current slab of class `c`, if any, storing its live count in `R_USED`.
    #[inline(always)]
    pub(super) fn retire_current<P: Pages>(pages: &P, k: &Cache<'_>, c: usize) {
        if k.cur(c) != 0 {
            Self::retire_slab(pages, k, c);
        }
    }

    /// Out-of-line body of [`Heap::retire_current`].
    #[cold]
    #[inline(never)]
    pub(super) fn retire_slab<P: Pages>(pages: &P, k: &Cache<'_>, c: usize) {
        if c >= NCLASSES {
            return;
        }
        let slab_base = uz(k.class(c, HK_WBASE)) & !(SLAB - 1);
        k.clear_slab_hint(slab_base);
        let seg_base = slab_base & !(SEG - 1);
        let si = (slab_base - seg_base - META) >> SLAB_SHIFT;
        let head = pages.words(seg_base + HEADS + si * HEAD_WORDS * 8, HEAD_WORDS);
        let free = k.class(c, HK_FREE);
        let words = blocks(c).div_ceil(64).min(BITMAP_WORDS);
        let end = k.end(c).min(words);
        if free == 0 && end == words {
            head[R_USED].store(w64(blocks(c)), Relaxed);
        } else {
            let used = Self::live_bits_current(pages, k, c);
            head[R_USED].store(Self::pack_used(w64(used), free, c), Relaxed);
        }
        k.set_aux(c, AK_CUR_END, 0);
        k.set_class(c, HK_WORD, 0);
        k.set_class(c, HK_REC, 0);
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
    pub(super) fn spill<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, align: usize) -> Option<Block> {
        for (d, &size) in CLASSES.iter().enumerate().take(c + 3).skip(c + 1) {
            if size & (align.max(ALIGN) - 1) != 0 {
                continue;
            }
            if k.aux(d, AK_PARTIAL) & LINK_MASK == 0 && k.aux(d, AK_REUSE) == 0 {
                continue;
            }
            if k.cur(d) != 0
                && let Some(b) = Self::take_current(pages, k, d)
            {
                return Some(b);
            }
            for _ in 0..2 {
                let Some(p) = (k.aux(d, AK_PARTIAL) & LINK_MASK).checked_sub(1) else { break };
                match k.cur(d).checked_sub(1) {
                    Some(s) if k.end(d) < blocks(d).div_ceil(64) => {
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
            if k.aux(d, AK_REUSE) != 0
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
    pub(super) fn reuse_partial<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, s: u64) -> bool {
        let Some(p) = (k.aux(c, AK_PARTIAL) & LINK_MASK).checked_sub(1) else { return false };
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

    #[cold]
    #[inline(never)]
    pub(super) fn grow_in_place<S: Sys, P: Pages>(
        &self, sys: &S, pages: &P, k: &Cache<'_>, c: usize, s: u64, end: usize,
    ) {
        if k.aux(c, AK_PARTIAL) & LINK_MASK == 0 || !self.reuse_partial(pages, k, c, s) {
            let step = 64 * CLASSES[c];
            let new_front = (end + 1) * step;
            let bits = &self.head_of(pages, s)[R_BITS];
            bits.store(with_front(bits.load(Relaxed), new_front), Release);
            k.set_cur_end(c, s + 1, end + 1);
            k.set_class(c, HK_FREE, k.class(c, HK_FREE) | 1u64 << ((end >> GROUP_SHIFT) & 63));
            if new_front >= thp::DENSE_FRONT && (end == 1 || end * step < thp::DENSE_FRONT) {
                self.promote_slab(sys, pages, s);
            }
        }
    }

    /// Pop the head partial slab `s` of class `c` and make it current in one segment lookup.
    #[inline(never)]
    pub(super) fn promote_partial<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, s: u64) {
        let (seg, i) = (uz(s / w64(SLABS)), uz(s % w64(SLABS)));
        let base = self.seg_base(pages, seg);
        let Some(head) = Self::slab_line(pages, base, i) else { return };
        let next = head[R_LINKS].load(Relaxed) & LINK_MASK;
        k.set_aux(c, AK_PARTIAL, (k.aux(c, AK_PARTIAL) & SPILL_HINT) | next);
        if let Some(n) = next.checked_sub(1) {
            let nh = self.head_of(pages, n);
            let nl = nh[R_LINKS].load(Relaxed);
            nh[R_LINKS].store(nl & !(LINK_MASK << 31), Relaxed);
        }
        head[R_LINKS].store(0, Relaxed);
        Self::make_current_at(k, c, s, i, base | (seg + 1), head);
    }

    /// Bookkeeping after blocks of slab `s` (class `c`, owned by `k`) were freed, leaving `used`.
    pub(super) fn after_free<S: Sys, P: Pages>(&self, sys: &S, pages: &P, k: &Cache<'_>, c: usize, s: u64, used: u64) {
        let head = self.head_of(pages, s);
        if k.cur(c) == s + 1 {
            if used == 0 {
                k.all_free(c);
            }
            return;
        }
        let listed = head[R_LINKS].load(Relaxed) & LISTED != 0;
        if used == 0 && head[R_REMOTE].load(Acquire) == 0 {
            let q = k.aux(c, AK_REUSE);
            if q != 0 && (q & !(SLAB64 - 1)) == w64(self.slab_base(pages, s)) {
                k.set_aux(c, AK_REUSE, 0);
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
    pub(super) fn after_free_empty<S: Sys, P: Pages>(
        &self, sys: &S, pages: &P, k: &Cache<'_>, c: usize, s: u64, head: &[AtomicU64],
    ) {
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
    pub(super) fn set_spill_hint(k: &Cache<'_>, c: usize) {
        for b in c.saturating_sub(2)..c {
            k.set_aux(b, AK_PARTIAL, k.aux(b, AK_PARTIAL) | SPILL_HINT);
        }
    }

    // TIER(Heap::list): partial-list insertion reusing an already-resolved slab head.
    #[inline(never)]
    pub(super) fn list_head<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, s: u64, head_words: &[AtomicU64]) {
        let word = k.aux(c, AK_PARTIAL);
        let head = word & LINK_MASK;
        head_words[R_LINKS].store(LISTED | head, Relaxed);
        if let Some(h) = head.checked_sub(1) {
            let hh = self.head_of(pages, h);
            let l = hh[R_LINKS].load(Relaxed);
            hh[R_LINKS].store((l & !(LINK_MASK << 31)) | ((s + 1) << 31), Relaxed);
        } else {
            Self::set_spill_hint(k, c);
        }
        k.set_aux(c, AK_PARTIAL, (word & SPILL_HINT) | (s + 1));
    }

    pub(super) fn list<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, s: u64) {
        let head_words = self.head_of(pages, s);
        self.list_head(pages, k, c, s, head_words);
    }

    pub(super) fn unlist<P: Pages>(&self, pages: &P, k: &Cache<'_>, c: usize, s: u64) {
        let head_words = self.head_of(pages, s);
        let l = head_words[R_LINKS].load(Relaxed);
        let (next, prev) = (l & LINK_MASK, (l >> 31) & LINK_MASK);
        if let Some(p) = prev.checked_sub(1) {
            let ph = self.head_of(pages, p);
            let pl = ph[R_LINKS].load(Relaxed);
            ph[R_LINKS].store((pl & !LINK_MASK) | next, Relaxed);
        } else {
            k.set_aux(c, AK_PARTIAL, (k.aux(c, AK_PARTIAL) & SPILL_HINT) | next);
        }
        if let Some(n) = next.checked_sub(1) {
            let nh = self.head_of(pages, n);
            let nl = nh[R_LINKS].load(Relaxed);
            nh[R_LINKS].store((nl & !(LINK_MASK << 31)) | (prev << 31), Relaxed);
        }
        head_words[R_LINKS].store(0, Relaxed);
    }
}
