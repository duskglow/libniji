//! Public allocation, deallocation, block location, usable-size, and resize operations.

use super::*;

impl Heap {
    /// Allocate `size` bytes aligned to `align` (a power of two; at least [`ALIGN`] is applied)
    /// through the calling thread's cache. `None` without memory or above `PTRDIFF_MAX`.
    /// Always inlined: the fast path is a few instructions, and the C entry points (which test
    /// the debugging word first) must keep it in their own body (P6).
    #[inline(always)]
    pub fn alloc<S: Sys, P: Pages>(
        &self, a: Alloc<'_>, sys: &S, pages: &P, size: usize, align: usize,
    ) -> Option<Block> {
        if let Some(b) = Self::alloc_fast(a, pages, size, align) {
            return Some(b);
        }
        self.alloc_slow(a, sys, pages.general(), size, align)
    }

    /// [`Heap::alloc`]'s fast path alone: a block from the current slab's hint word, or `None`
    /// with nothing changed (then [`Heap::alloc_slow`] decides). Separate so that `malloc` can
    /// tail-call the slow path and its fast path needs no stack frame.
    #[inline(always)]
    // TIER(Heap::alloc): inline frameless hint-word allocation fronting Heap::alloc_slow.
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
        if k.cur(c) != 0
            && let Some(b) = Self::take_current(pages, &k, c)
        {
            return Some(b);
        }
        if k.aux(c, AK_REUSE) != 0 {
            return Self::take_reuse(pages.general(), &k, c, true);
        }
        None
    }

    /// A block of class `c` from the current slab's hint bitmap word (`HK_WORD`), using the
    /// precomputed word base (`HK_WBASE`) so only `bsf(~v) * size + wbase` depends on the word.
    #[inline(always)]
    pub(super) fn alloc_hint<'p, P: Pages>(pages: &'p P, k: &Cache<'p>, c: usize) -> Option<Block> {
        let word_ptr = uz(k.class(c, HK_WORD));
        if word_ptr == 0 { return None; }
        let word = &pages.words(word_ptr, 1)[0];
        let v = word.load(Relaxed);
        if v == u64::MAX { return None; }
        word.store(v | v.wrapping_add(1), Relaxed);
        let b = uz(u64::from((!v).trailing_zeros()));
        let size = CLASSES[c];
        Some(Block { addr: uz(k.class(c, HK_WBASE)) + b * size, usable: size, zeroed: false })
    }

    /// Allocate a *secure* block (D-X.11): `size` bytes aligned to `align` (a power of two), in
    /// a fresh mapping of its own (so at least page-aligned) that reads as zero and is kept out
    /// of core dumps where the kernel allows. When it is released, by [`Heap::free`] or by
    /// [`Heap::resize`] moving it, its whole mapping is zeroed through [`Pages::wipe`] and then
    /// unmapped; [`Heap::resize`] keeps it secure. `None` without memory, above
    /// `PTRDIFF_MAX`, or for an alignment that is not a power of two.
    pub fn alloc_secure<S: Sys, P: Pages>(
        &self, _: Alloc<'_>, sys: &S, pages: &P, size: usize, align: usize,
    ) -> Option<Block> {
        if size > MAX_REQUEST || !align.is_power_of_two() {
            return None;
        }
        let len = size.max(1).checked_next_multiple_of(PAGE)?;
        let shard = Self::own_cache(pages).map_or(0, |k| uz(k.get(C_SHARD)));
        crate::with_mode!(m => self.map_large(m, sys, pages, len, align, shard, SECURE))
    }

    /// [`Heap::alloc_slow`] using an already-read calling-thread cache address (`0` if none yet).
    // TIER(Heap::alloc_slow): slow-path allocation reusing the caller's thread-cache word.
    #[inline(never)]
    pub fn alloc_slow_cached<S: Sys, P: Pages>(
        &self, _: Alloc<'_>, sys: &S, pages: &P, size: usize, align: usize, cache_addr: usize,
    ) -> Option<Block> {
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
    pub(super) fn locate<P: Pages>(&self, pages: &P, addr: usize) -> Result<Loc, Misuse> {
        let Some((idx, base)) = self.find_seg(pages, addr) else { return Ok(Loc::Large) };
        Self::locate_in(pages, idx, base, addr)
    }

    /// [`Heap::locate`] for an address inside the registered segment `idx` at `base`.
    #[inline]
    pub(super) fn locate_in<P: Pages>(pages: &P, idx: usize, base: usize, addr: usize) -> Result<Loc, Misuse> {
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
    pub(super) fn block_in<P: Pages>(
        pages: &P, idx: usize, base: usize, addr: usize,
    ) -> Result<Option<(u64, usize, usize, usize)>, Misuse> {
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
    pub(super) fn live_bits(k: &Cache<'_>, r: Rec<'_>, c: usize) -> usize {
        let n = blocks(c);
        let words = n.div_ceil(64).min(BITMAP_WORDS);
        let end = k.end(c).min(words);
        let set: usize = r.local.iter().take(end).map(|w| uz(u64::from(w.load(Relaxed).count_ones()))).sum();
        if end == words { set.saturating_sub(words * 64 - n) } else { set }
    }

    #[inline(always)]
    pub(super) fn remote_has_bit<P: Pages>(pages: &P, ra: usize, j: usize, bit_idx: usize) -> bool {
        pages.words((ra & !(SEG - 1)) + SEG_REMOTE, 1)[0].load(Relaxed) != 0
            && pages.words(ra + REMOTE_OFF + j * 8, 1)[0].load(Relaxed) & (1u64 << (bit_idx & 63)) != 0
    }

    pub(super) fn is_live(r: Rec<'_>, i: usize) -> bool {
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
    // TIER(Heap::free): inline frameless local-slab release fronting Heap::free_slow.
    pub fn free_fast<P: Pages>(pages: &P, addr: usize) -> bool {
        Self::free_hint(pages, addr) || Self::free_seg(pages, addr)
    }

    /// First half of [`Heap::free_fast`]: resolves slab, bitmap offset, and class metadata from
    /// one 2-word `C_SLABS` entry in parallel so `free` stays frameless with one fewer load hop.
    #[inline(always)]
    pub fn free_hint<P: Pages>(pages: &P, addr: usize) -> bool {
        if let Some(k) = Self::own_cache(pages) {
            let slot = slab_hint(addr);
            let (w0, meta) = (k.get(slot), k.get(slot + 1));
            if (w64(addr) ^ w0) < SLAB64 {
                let off = w64(addr & (SLAB - 1));
                let off16 = off >> 4;
                let size = (meta >> 12) & 0x1fff0;
                let prod = off16 * (meta & 0xffff);
                let q = prod >> 14;
                if off16 < (meta >> 48) && q * size == off {
                    let ra = (addr & !(SEG - 1)) + uz(w0 & (SLAB64 - 64));
                    let j = uz(prod >> 20) & (BITMAP_WORDS - 1);
                    let word_ptr = ra + j * 8;
                    let word = &pages.words(word_ptr, 1)[0];
                    let bit_idx = uz(q) & 63;
                    let b = 1u64 << bit_idx;
                    let v = word.load(Relaxed);
                    if v & b != 0 && !(k.remote_any() && Self::remote_has_bit(pages, ra, j, bit_idx)) {
                        word.store(v & !b, Relaxed);
                        k.freed_into_word(uz(w0 & 63), word_ptr, j, addr & !(SLAB - 1), size, v == u64::MAX);
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Second half of [`Heap::free_fast`]: current slab in `C_SEG` on a slab-hint collision.
    #[inline(always)]
    pub fn free_seg<P: Pages>(pages: &P, addr: usize) -> bool {
        if let Some(k) = Self::own_cache(pages) {
            let seg = uz(k.get(C_SEG));
            if seg != 0
                && seg & !(SEG - 1) == addr & !(SEG - 1)
                && let Ok(Some((s, c, i, _))) =
                    Self::block_in(pages, (seg & (SEG - 1)) - 1, addr & !(SEG - 1), addr)
                && k.cur(c) == s + 1
            {
                let ra = uz(k.class(c, HK_REC));
                let Some(r) = Self::record_words(pages, ra) else { return false };
                let (j, b) = bit(i);
                let j = j & (BITMAP_WORDS - 1);
                let v = r.local[j].load(Relaxed);
                if v & b != 0 && !(k.remote_any() && r.remote_has(j, b)) {
                    r.local[j].store(v & !b, Relaxed);
                    k.set_slab_hint(addr & !(SLAB - 1), ra & (SEG - 1), c);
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
    // TIER(Heap::free): out-of-line registry lookup, remote free, and large release past free_fast.
    pub fn free_slow<S: Sys, P: Pages>(&self, sys: &S, pages: &P, addr: usize) -> Result<(), Misuse> {
        self.free_slow_cached(sys, pages, addr, pages.cache_word())
    }

    /// [`Heap::free_slow`] using an already-read calling-thread cache address (`0` if none yet).
    // TIER(Heap::free_slow): slow-path release reusing the caller's thread-cache word.
    #[inline(never)]
    pub fn free_slow_cached<S: Sys, P: Pages>(
        &self, sys: &S, pages: &P, addr: usize, cache_addr: usize,
    ) -> Result<(), Misuse> {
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
            if k.cur(c) == s + 1 {
                k.set_slab_hint(addr & !(SLAB - 1), ra & (SEG - 1), c);
                k.freed_into(c, j, v == u64::MAX);
                return Ok(());
            }
            let uw = head[R_USED].load(Relaxed);
            let used = (uw & USED_MASK) - 1;
            head[R_USED].store(((uw & !USED_MASK) | Self::used_group_bit(j, c)) | used, Relaxed);
            if used == 0 {
                if k.aux(c, AK_REUSE) & !(SLAB64 - 1) == w64(addr & !(SLAB - 1)) {
                    k.set_aux(c, AK_REUSE, 0);
                }
                self.after_free_empty(sys, pages, &k, c, s, head);
            } else if head[R_LINKS].load(Relaxed) & LISTED == 0 {
                if k.aux(c, AK_REUSE) == 0 && used + 1 == w64(blocks(c)) {
                    k.set_aux(c, AK_REUSE, w64(addr));
                    if k.aux(c, AK_PARTIAL) & LINK_MASK == 0 {
                        Self::set_spill_hint(&k, c);
                    }
                } else {
                    self.list_head(pages, &k, c, s, head);
                }
            } else if k.aux(c, AK_REUSE) == 0 {
                k.set_aux(c, AK_REUSE, w64(addr));
            }
            Ok(())
        } else {
            self.free_remote(pages, s, ra, Self::rec_at(pages, ra, si), owner, i)
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn free_remote<P: Pages>(
        &self, pages: &P, s: u64, ra: usize, r: Rec<'_>, owner: u64, i: usize,
    ) -> Result<(), Misuse> {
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
        matches!(self.locate(pages, addr), Ok(Loc::Large))
            && self.large_find(pages, addr).is_ok_and(|(_, _, lw)| lw & SECURE != 0)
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

    /// Resize `addr` to `size` (`realloc`), returning `Ok(None)` on OOM with the old block intact.
    /// Current-slab small blocks use the fused [`Heap::fit`]/[`Heap::resize_held`] path; large blocks
    /// use `mremap`; secure blocks shrink in place or allocate-copy-wipe (never `mremap`).
    /// Upward moves apply [`Heap::move_target`] growth forecasting.
    #[inline(always)]
    pub fn resize<S: Sys, P: Pages>(
        &self, a: Alloc<'_>, sys: &S, pages: &P, addr: usize, size: usize,
        copy: impl FnOnce(usize, usize, usize),
    ) -> Result<Option<Block>, Misuse> {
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
        if size.wrapping_sub(1) >= MAX_SMALL {
            return Fit::Other;
        }
        let Some(k) = Self::own_cache(pages) else { return Fit::Other };
        let slot = slab_hint(addr);
        let (w0, meta) = (k.get(slot), k.get(slot + 1));
        if (w64(addr) ^ w0) >= SLAB64 {
            return Fit::Other;
        }
        let off = w64(addr & (SLAB - 1));
        let off16 = off >> 4;
        let csize = (meta >> 12) & 0x1fff0;
        let prod = off16 * (meta & 0xffff);
        let q = prod >> 14;
        if off16 >= (meta >> 48) || q * csize != off {
            return Fit::Other;
        }
        let ra = (addr & !(SEG - 1)) + uz(w0 & (SLAB64 - 64));
        let j = uz(prod >> 20) & (BITMAP_WORDS - 1);
        let bit_idx = uz(q) & 63;
        if pages.words(ra + j * 8, 1)[0].load(Relaxed) & (1u64 << bit_idx) == 0
            || (k.remote_any() && Self::remote_has_bit(pages, ra, j, bit_idx))
        {
            return Fit::Other;
        }
        let usable = uz(csize);
        if size <= usable && size > uz((meta >> 32) & 0xffff) {
            return Fit::Same(usable);
        }
        Fit::Held(Held { c: uz(w0 & 63), q: uz(q) })
    }

    /// Move the block [`Heap::fit`] found as `h` into a block of the class for its growth
    /// target ([`Heap::move_target`]) taken from that class's hint word, and clear its old bit
    /// without looking it up again; falls back to `resize_slow` on any miss.
    #[inline(always)]
    #[allow(clippy::too_many_arguments)] // the allocation token is zero-sized: nothing is passed for it
    pub fn resize_held<S: Sys, P: Pages>(
        &self, a: Alloc<'_>, sys: &S, pages: &P, addr: usize, size: usize, h: Held,
        copy: impl FnOnce(usize, usize, usize),
    ) -> Result<Option<Block>, Misuse> {
        let c = h.c & 63;
        if let Some(k) = Self::own_cache(pages) && let Some(r) = Self::record_words(pages, uz(k.class(c, HK_REC))) {
            let (j, b) = bit(h.q);
            let j = j & (BITMAP_WORDS - 1);
            let word = &r.local[j];
            let usable = uz((SLAB_META[c] >> 12) & 0x1fff0);
            let target = Self::move_target(usable, size);
            let nc = if target <= FORECAST_CAP {
                Some(usize::from(SMALL_CLASS[(target + 15) >> 4]) & 31)
            } else {
                class_for(target, ALIGN)
            };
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
    pub(super) fn move_target(usable: usize, size: usize) -> usize {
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
    pub(super) fn forecast(size: usize) -> usize {
        if size < FORECAST_CAP { (size * 2).min(FORECAST_CAP) } else { size }
    }

    /// Mid-size growth forecast (`MID_GROWTH * size` for `size <= MAX_SMALL`, exact above, D-3.30):
    /// skips intermediate slab copies and promotes past `MAX_SMALL` into a `mremap`-backed large block.
    /// [`Heap::keeps_in_place`] and [`Heap::keeps_forecast`] retain forecast slack on shrink.
    #[inline(always)]
    pub(super) fn forecast_mid(size: usize) -> usize {
        if size <= MAX_SMALL { size * MID_GROWTH } else { size }
    }

    /// Whether a large block of `len` bytes resized to `size` (at most `len`, at most
    /// [`MAX_SMALL`]) stays where it is: `size` is one whose growth forecast ([`Heap::forecast_mid`])
    /// is a large block at least `len` long, so a block mapped for that forecast is not moved
    /// back into a slab by a resize to the request it was forecast for (D-3.30).
    #[inline(always)]
    pub(super) fn keeps_forecast(len: usize, size: usize) -> bool {
        size * MID_GROWTH > MAX_SMALL && (size * MID_GROWTH).next_multiple_of(PAGE) >= len
    }

    /// Whether a live small block of `class` resized to `size` stays in place: its class
    /// still fits and is not more than twice the need, or four times for the classes a mid-size
    /// growth forecast lands in (larger than `MID_GROWTH * MID_FORECAST`), so that a block forecast
    /// for `size` is not moved back down by a resize to that same `size`.
    #[inline(always)]
    pub(super) fn keeps_in_place(class: usize, size: usize) -> bool {
        if class == 0 {
            return size <= CLASSES[0];
        }
        let below = CLASSES[class - 1];
        let slack = if CLASSES[class] > MID_GROWTH * MID_FORECAST { MID_GROWTH } else { 2 };
        size <= CLASSES[class] && size > below / slack
    }

    #[inline(never)]
    // TIER(Heap::resize): out-of-line realloc fallback when in-place slab resize does not apply.
    pub(super) fn resize_slow<S: Sys, P: Pages>(
        &self, a: Alloc<'_>, sys: &S, pages: &P, addr: usize, size: usize,
        copy: impl FnOnce(usize, usize, usize),
    ) -> Result<Option<Block>, Misuse> {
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
        let new = if secure {
            self.alloc_secure(a, sys, pages, size, ALIGN)
        } else {
            self.alloc(a, sys, pages, want, ALIGN)
        };
        let Some(new) = new else { return Ok(None) };
        copy(addr, new.addr, usable.min(size));
        self.free(sys, pages, addr)?;
        Ok(Some(Block { zeroed: false, ..new }))
    }
}
