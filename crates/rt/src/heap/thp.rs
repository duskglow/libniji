//! Density-based transparent huge page promotion and demotion for segment slab groups.
//!
//! Segments start with `MADV_NOHUGEPAGE` so sparse and start-up ranges never fault in 2 MiB
//! pages of zeros. A 16 MiB segment holds seven 2 MiB-aligned 8-slab groups (`7..15` through
//! `55..63`; slabs `0..7` share the first 2 MiB window with segment metadata and are never
//! promoted). When all eight slabs of a group are owned and dense, the group is marked
//! `MADV_HUGEPAGE` under the segment's home shard lock; before any slab in a promoted group
//! is discarded, the group is demoted back to `MADV_NOHUGEPAGE` under the same lock.

use core::sync::atomic::fence;

use super::*;

/// Segment line 0 word 3: bitmask of promoted 2 MiB slab groups (bits `0..THP_GROUPS`).
const SEG_HUGE: usize = 24;
/// Transparent huge page size on x86-64 (2 MiB, eight 256 KiB slabs).
const HUGE: usize = 2 << 20;
/// Slabs per 2 MiB group.
const THP_SLABS: usize = HUGE / SLAB;
/// First slab index starting a 2 MiB-aligned group (`META == SLAB`, so `base + 2 MiB` is slab 7).
const THP_FIRST: usize = THP_SLABS - 1;
/// Full 2 MiB-aligned 8-slab groups per segment (`(63 - 7) / 8 == 7`).
const THP_GROUPS: usize = (SLABS - THP_FIRST) / THP_SLABS;
/// Per-slab touched frontier (or live bytes for single-word classes) required to promote (75%).
pub(super) const DENSE_FRONT: usize = 3 * SLAB / 4;
/// [`DENSE_FRONT`] shifted to its position in `R_BITS` for a single-compare check.
pub(super) const DENSE_BITS: u64 = (3 * SLAB64 / 4) << FRONT_SHIFT;

const _: () = assert!(
    SEG_HUGE + 8 <= HEADS
        && HUGE.is_multiple_of(SLAB)
        && THP_SLABS == 8
        && THP_FIRST == 7
        && THP_GROUPS == 7
        && META + THP_FIRST * SLAB == HUGE
        && META + (THP_FIRST + THP_GROUPS * THP_SLABS) * SLAB == SEG
        && (DENSE_BITS >> FRONT_SHIFT) == 3 * SLAB64 / 4
);

/// The 2 MiB group index (`0..THP_GROUPS`) and first slab index (`7, 15, ..., 55`) containing
/// slab `i`, or `None` for slabs `0..7` that share the first 2 MiB window with metadata.
#[inline(always)]
fn group_of(i: usize) -> Option<(usize, usize)> {
    let rel = i.checked_sub(THP_FIRST)?;
    let g = rel / THP_SLABS;
    (g < THP_GROUPS).then_some((g, THP_FIRST + g * THP_SLABS))
}

/// Whether slab `head` in segment `base` is currently owned and dense enough for THP promotion.
fn slab_dense<P: Pages>(pages: &P, base: usize, head: &[AtomicU64; HEAD_WORDS]) -> bool {
    if head[R_OWNER].load(Acquire) == 0 {
        return false;
    }
    let Some(c) = rec_class(head[R_HEAD].load(Acquire)) else { return false };
    if c >= NCLASSES {
        return false;
    }
    let w = head[R_BITS].load(Acquire);
    let n = blocks(c);
    if n <= 64 {
        let off = bits_off(w);
        if off == 0 {
            return false;
        }
        let bits = pages.words(base + off, 1)[0].load(Relaxed);
        let used = uz(u64::from(bits.count_ones())).saturating_sub(64 - n);
        used * CLASSES[c] >= DENSE_FRONT
    } else {
        let front = uz(w >> FRONT_SHIFT);
        front >= DENSE_FRONT && front > 64 * CLASSES[c]
    }
}

/// Whether all eight slabs of the group starting at `first` in segment `base` are owned and dense.
fn group_dense<P: Pages>(pages: &P, base: usize, first: usize) -> bool {
    (first..first + THP_SLABS).all(|j| Heap::slab_line(pages, base, j).is_some_and(|h| slab_dense(pages, base, h)))
}

impl Heap {
    /// Handle a non-empty current slab `s` on [`Heap::refill`]: grow its frontier in place
    /// (returning `true`), or retire it and check THP promotion for single-word classes.
    #[cold]
    #[inline(never)]
    pub(super) fn refill_current<S: Sys, P: Pages>(&self, sys: &S, pages: &P, k: &Cache<'_>, c: usize, s: u64) -> bool {
        let end = k.end(c);
        if end < blocks(c).div_ceil(64) {
            self.grow_in_place(sys, pages, k, c, s, end);
            return true;
        }
        Self::retire_slab(pages, k, c);
        if blocks(c) <= 64 {
            self.promote_slab(sys, pages, s);
        }
        false
    }

    /// Try to promote the 2 MiB group containing global slab `s` if all eight slabs are dense.
    #[cold]
    #[inline(never)]
    pub(super) fn promote_slab<S: Sys, P: Pages>(&self, sys: &S, pages: &P, s: u64) {
        let (seg, i) = (uz(s / w64(SLABS)), uz(s % w64(SLABS)));
        if i < THP_FIRST {
            return;
        }
        let base = self.seg_base(pages, seg);
        self.promote_at(sys, pages, base, i);
    }

    /// Try to promote the 2 MiB group containing slab `i` of segment `base`.
    #[cold]
    #[inline(never)]
    pub(super) fn promote_at<S: Sys, P: Pages>(&self, sys: &S, pages: &P, base: usize, i: usize) {
        let Some((g, first)) = group_of(i) else { return };
        let bit = 1u64 << g;
        // Order the caller's frontier/owner store before the lock-free scan so two threads
        // completing the last two slabs of a group concurrently cannot both miss each other.
        fence(Ordering::SeqCst);
        let mask = &pages.words(base + SEG_HUGE, 1)[0];
        if mask.load(Acquire) & bit != 0 || !group_dense(pages, base, first) {
            return;
        }
        let home = pages.words(base, 1).first().map_or(0, |w| uz(w.load(Acquire)).saturating_sub(1)) % SHARDS;
        let _g = self.shards[home].lock.lock(sys);
        if mask.load(Relaxed) & bit != 0 || !group_dense(pages, base, first) {
            return;
        }
        mask.fetch_or(bit, Release);
        pages.huge(base + META + first * SLAB, HUGE);
    }

    /// Demote the 2 MiB group containing `slab` (if promoted), discard the slab's pages, and
    /// clear its touched frontier. Caller holds the slab's home shard lock.
    pub(super) fn discard_slab<P: Pages>(&self, pages: &P, slab: u64) {
        let (seg, i) = (uz(slab / w64(SLABS)), uz(slab % w64(SLABS)));
        let base = self.seg_base(pages, seg);
        if let Some((g, first)) = group_of(i) {
            let bit = 1u64 << g;
            let mask = &pages.words(base + SEG_HUGE, 1)[0];
            if mask.load(Relaxed) & bit != 0 {
                mask.fetch_and(!bit, Release);
                pages.no_huge(base + META + first * SLAB, HUGE);
            }
        }
        pages.discard(base + META + i * SLAB, SLAB);
        // Its pages are gone: nothing of it is touched any more (D-3.31).
        if let Some(head) = Self::slab_line(pages, base, i) {
            head[R_BITS].fetch_and((1 << FRONT_SHIFT) - 1, Relaxed);
        }
    }

    /// Give the empty slab `s` (no live block, nothing pending) back to its home shard.
    pub(super) fn release_slab<S: Sys, P: Pages>(&self, sys: &S, pages: &P, s: u64) {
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
    /// already, and `take_held` hands out the resident ones first.
    #[cold]
    #[inline(never)]
    pub(super) fn discard_past<P: Pages>(&self, pages: &P, sh: &Shard, keep: usize) {
        let mut s = sh.empty.load(Relaxed);
        for _ in 0..keep {
            let Some(slab) = s.checked_sub(1) else { return };
            s = rec_next(self.head_of(pages, slab)[R_HEAD].load(Relaxed));
        }
        let Some(slab) = s.checked_sub(1) else { return };
        let was = self.head_of(pages, slab)[R_HEAD].fetch_or(DISCARDED, Relaxed);
        if was & DISCARDED == 0 {
            self.discard_slab(pages, slab);
        }
    }
}
