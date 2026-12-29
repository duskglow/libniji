//! The loader's address index (D-27.75, `records/decisions/D-27/D-27.75.toml`): which published
//! object holds an address, for
//! `_dl_find_object` ([`super::readers`]) and `dladdr` (`super::dlopen::dladdr`), in a binary search
//! instead of a walk over every object (the unwinders call `_dl_find_object` once per frame).
//!
//! * **Entries.** One per `PT_LOAD` segment of a published object, sorted by segment start:
//!   `[segment start, segment end, extent low, extent high, PT_GNU_EH_FRAME, object index]`, the
//!   extent being what `_dl_find_object` reports and `dladdr` matches (`readers::extent`): an
//!   object the loader mapped, its lowest to highest `PT_LOAD` address, gaps between its segments
//!   included (probe R-5 in `spec/behaviour/dynlink.md`: its reservation keeps them); the program the
//!   kernel started and `ld.so`, the run of segments that holds the segment (the kernel leaves the
//!   pages between runs unmapped and another object may be mapped there: probe R-6). Segments of
//!   one object that overlap are merged into one entry. Both callers ask for the object whose
//!   extent holds the address: the last entry starting at or below the address, when its extent
//!   holds it.
//! * **Flag.** [`NESTED`]: the extents of two objects overlap, so the last entry below an address
//!   need not be the object that holds it; the callers walk instead (`dladdr` takes the first
//!   object in chain order). It never happens when every object is mapped by its own reservation;
//!   it keeps the walk's result exact when a malformed or unusual layout does it.
//! * **The start-time objects** (never unloaded) get an immutable index built by the first reader
//!   or `dlopen` in a private mapping and published by one compare-and-swap ([`START`]); racing
//!   builders build the same index and the losers unmap theirs. No lock, nothing at start-up.
//! * **After the first `dlopen`** the index of every published object lives in two copies (a
//!   latch: Boehm, "Can seqlocks get along with programming language memory models?", MSPC 2012,
//!   for the fences). Only the writer changes them, under the loader's lock ([`added`],
//!   [`removed`]): [`SEQ`] odd sends readers to copy 1 while copy 0 is rewritten, even sends them to
//!   copy 0 while copy 1 is rewritten. A reader picks the copy by [`SEQ`], searches it with atomic
//!   loads, and keeps the answer only when [`SEQ`] did not move meanwhile; so it never acts on a
//!   torn entry, and a reader that interrupts the writer (a signal handler) always reads a
//!   complete copy. After [`TRIES`] moved attempts it walks the table instead.
//! * **Unloading.** `dlclose` removes an object's entries when it unpublishes it, before the grace
//!   period whose end lets its slot be reused: a reader that entered later cannot find it,
//!   and one that found it earlier is still counted, so the object stays mapped and its index
//!   means the same object while that reader runs.
//! * **Memory.** A copy that must grow moves to a new mapping twice its size; the old one stays
//!   mapped (a reader may still be searching it) and is never reused: at most twice the largest
//!   index per copy. A mapping that cannot be made disables the index for the process (the walks
//!   answer, as before).

use super::readers;
use crate::posix::s27_dynlink::{find_in, Extent};
use crate::raw;
use core::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use core::sync::atomic::{fence, AtomicUsize};
use niji_ld::map;

/// Words per entry and per region header (`[entries, flags, capacity]`).
const W: usize = 6;
const H: usize = 3;
const PT_LOAD: u64 = 1;
const PT_GNU_EH_FRAME: u64 = 0x6474_e550;
/// The ranges of two objects overlap.
const NESTED: usize = 2;
/// Validated attempts before a reader walks instead.
const TRIES: usize = 8;
/// Entries a copy starts with.
const MIN_CAP: usize = 64;

/// The start-time objects' index (a region address; 0: not built yet).
static START: AtomicUsize = AtomicUsize::new(0);
/// The latch's sequence (0: no `dlopen` has published yet; the start index answers).
static SEQ: AtomicUsize = AtomicUsize::new(0);
/// The two copies' regions.
static COPY: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
/// Nonzero once a mapping could not be made: the walks answer from then on.
static DISABLED: AtomicUsize = AtomicUsize::new(0);

/// The object holding an address: its range, `PT_GNU_EH_FRAME` and index.
#[derive(Clone, Copy)]
pub(super) struct Hit {
    pub(super) lo: usize,
    pub(super) hi: usize,
    pub(super) eh: usize,
    pub(super) i: usize,
}

/// A lookup's answer: the object, none, or the index cannot tell (the caller walks).
pub(super) enum Found {
    Hit(Hit),
    Miss,
    Unknown,
}

/// The words of the region at `at` (its header and capacity's entries).
fn region(at: usize) -> &'static [AtomicUsize] {
    // UNSAFE(slice): the header of an index region this module mapped.
    #[allow(unsafe_code)]
    // SAFETY: `at` is a region `alloc` mapped (read-write, never unmapped once published, see the
    // module documentation) whose header (H atomic words) was written before the Release store
    // that made it reachable; atomics are valid for any bit pattern.
    let head = unsafe { core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<AtomicUsize>(at), H) };
    let cap = head.get(2).map_or(0, |w| w.load(Relaxed));
    // UNSAFE(slice): the whole region (header and `cap` entries).
    #[allow(unsafe_code)]
    // SAFETY: as above; `alloc` mapped H + cap * W words and wrote `cap`, which never changes.
    unsafe { core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<AtomicUsize>(at), H.wrapping_add(cap.wrapping_mul(W))) }
}

/// Word `k` of entry `e`.
#[inline(always)]
fn word(r: &[AtomicUsize], e: usize, k: usize) -> usize {
    r.get(H.wrapping_add(e.wrapping_mul(W)).wrapping_add(k)).map_or(0, |w| w.load(Relaxed))
}

fn set(r: &[AtomicUsize], e: usize, k: usize, v: usize) {
    if let Some(w) = r.get(H.wrapping_add(e.wrapping_mul(W)).wrapping_add(k)) {
        w.store(v, Relaxed);
    }
}

fn entry(r: &[AtomicUsize], e: usize) -> [usize; W] {
    core::array::from_fn(|k| word(r, e, k))
}

fn put(r: &[AtomicUsize], e: usize, v: [usize; W]) {
    for (k, x) in v.into_iter().enumerate() {
        set(r, e, k, x);
    }
}

// TIER(none; list accessor): reads bucket k chain head in the loaded-object range index.
fn head(r: &[AtomicUsize], k: usize) -> usize {
    r.get(k).map_or(0, |w| w.load(Relaxed))
}

// TIER(none; list accessor): writes bucket k chain head in the loaded-object range index.
fn set_head(r: &[AtomicUsize], k: usize, v: usize) {
    if let Some(w) = r.get(k) {
        w.store(v, Relaxed);
    }
}

/// The object whose range holds `a`. Called inside a read section.
pub(super) fn find(a: usize) -> Found {
    for _ in 0..TRIES {
        let s = SEQ.load(Acquire);
        if DISABLED.load(Relaxed) != 0 {
            return Found::Unknown;
        }
        let at = if s == 0 {
            match start() {
                Some(at) => at,
                None => return Found::Unknown,
            }
        } else {
            COPY.get(s & 1).map_or(0, |c| c.load(Acquire))
        };
        if at == 0 {
            return Found::Unknown;
        }
        let r = region(at);
        let answer = search(r, a);
        if s == 0 {
            // The start index never changes once published.
            return answer;
        }
        fence(Acquire);
        if SEQ.load(Relaxed) == s {
            return answer;
        }
    }
    Found::Unknown
}

/// [`find`] in one region.
#[inline(always)]
fn search(r: &[AtomicUsize], a: usize) -> Found {
    if head(r, 1) & NESTED != 0 {
        return Found::Unknown;
    }
    // The last entry whose segment starts at or below `a`.
    let (mut lo, mut hi) = (0usize, head(r, 0).min(head(r, 2)));
    while lo < hi {
        let mid = lo.wrapping_add(hi.wrapping_sub(lo) / 2);
        if word(r, mid, 0) <= a {
            lo = mid.wrapping_add(1);
        } else {
            hi = mid;
        }
    }
    let Some(e) = lo.checked_sub(1) else { return Found::Miss };
    let [_, _, o_lo, o_hi, eh, i] = entry(r, e);
    if o_lo <= a && a < o_hi {
        Found::Hit(Hit { lo: o_lo, hi: o_hi, eh, i })
    } else {
        Found::Miss
    }
}

/// The start-time objects' index, built at the first call.
fn start() -> Option<usize> {
    let at = START.load(Acquire);
    if at != 0 {
        return Some(at);
    }
    build_start()
}

/// Build the start-time index in a private region and publish it unless another thread did.
#[cold]
#[inline(never)]
fn build_start() -> Option<usize> {
    let n = readers::start_count();
    let m = (0..n).map(segments).fold(0usize, usize::wrapping_add);
    let at = alloc(m.checked_mul(2)?)?;
    let r = region(at);
    let tail = head(r, 2).wrapping_sub(m);
    let filled = fill(r, tail, 0..n);
    sort(r, tail, filled);
    let mut out = Out::new(r);
    for e in tail..tail.wrapping_add(filled) {
        out.push(entry(r, e));
    }
    out.finish();
    match START.compare_exchange(0, at, Release, Acquire) {
        Ok(_) => Some(at),
        Err(other) => {
            // Never published: no reader can be reading it.
            let _ = raw::munmap(at, bytes(head(r, 2)));
            Some(other)
        }
    }
}

/// The number of `PT_LOAD` entries object `i` gives (0: not live).
fn segments(i: usize) -> usize {
    readers::live(i).map_or(0, |(_, phdr, phnum)| readers::headers(phdr, phnum).filter(|h| h.0 == PT_LOAD).count())
}

/// Write the entries of the objects `objs` (unsorted) at entries `from..` of `r`: how many.
fn fill(r: &[AtomicUsize], from: usize, objs: core::ops::Range<usize>) -> usize {
    let mut k = from;
    for i in objs {
        let Some((bias, phdr, phnum)) = readers::live(i) else { continue };
        let at = |v: u64| bias.wrapping_add(usize::try_from(v).unwrap_or(0));
        let loads = || readers::headers(phdr, phnum).filter(|h| h.0 == PT_LOAD);
        let lo = loads().map(|h| at(h.1)).min().unwrap_or(0);
        let hi = loads().map(|h| at(h.1).wrapping_add(usize::try_from(h.2).unwrap_or(0))).max().unwrap_or(0);
        let eh = readers::headers(phdr, phnum).find(|h| h.0 == PT_GNU_EH_FRAME).map_or(0, |h| at(h.1));
        let extent = readers::extent(i);
        for h in loads() {
            let s = at(h.1);
            let e = s.wrapping_add(usize::try_from(h.2).unwrap_or(0));
            // A kernel-mapped object's entry carries the run that holds its segment.
            let (o_lo, o_hi) = match extent {
                Extent::Whole => (lo, hi),
                x => find_in(phdr, phnum, bias, s, x).map_or((s, e), |(a, b, _)| (a, b)),
            };
            put(r, k, [s, e, o_lo, o_hi, eh, i]);
            k = k.wrapping_add(1);
        }
    }
    k.wrapping_sub(from)
}

/// Small-run threshold for [`sort`]: insertion sort handles small sets in place with minimal
/// overhead before falling back to bottom-up merge sort.
const INSERTION_MAX: usize = 16;

/// Insertion-sort entries `from..from + n` of `r` by segment start (stable).
fn insertion_sort(r: &[AtomicUsize], from: usize, n: usize) {
    for j in 1..n {
        let e = entry(r, from.wrapping_add(j));
        let mut k = j;
        while k > 0 && word(r, from.wrapping_add(k).wrapping_sub(1), 0) > e[0] {
            put(r, from.wrapping_add(k), entry(r, from.wrapping_add(k).wrapping_sub(1)));
            k = k.wrapping_sub(1);
        }
        put(r, from.wrapping_add(k), e);
    }
}

/// Bottom-up iterative stable merge sort of entries `from..from + n` of `r` by segment start,
/// using `0..n` of `r` as scratch (`from >= n`). Zero allocation and zero recursion.
#[cold]
#[inline(never)]
fn merge_sort(r: &[AtomicUsize], from: usize, n: usize) {
    let mut i = 0usize;
    while i < n {
        let run = n.wrapping_sub(i).min(INSERTION_MAX);
        insertion_sort(r, from.wrapping_add(i), run);
        i = i.wrapping_add(run);
    }
    let mut width = INSERTION_MAX;
    let mut src_base = from;
    let mut dst_base = 0usize;
    while width < n {
        let step = width.saturating_mul(2);
        let mut lo = 0usize;
        while lo < n {
            let mid = lo.saturating_add(width).min(n);
            let hi = lo.saturating_add(step).min(n);
            let (mut a, mut b, mut out) = (lo, mid, lo);
            while a < mid && b < hi {
                if word(r, src_base.wrapping_add(a), 0) <= word(r, src_base.wrapping_add(b), 0) {
                    put(r, dst_base.wrapping_add(out), entry(r, src_base.wrapping_add(a)));
                    a = a.wrapping_add(1);
                } else {
                    put(r, dst_base.wrapping_add(out), entry(r, src_base.wrapping_add(b)));
                    b = b.wrapping_add(1);
                }
                out = out.wrapping_add(1);
            }
            while a < mid {
                put(r, dst_base.wrapping_add(out), entry(r, src_base.wrapping_add(a)));
                a = a.wrapping_add(1);
                out = out.wrapping_add(1);
            }
            while b < hi {
                put(r, dst_base.wrapping_add(out), entry(r, src_base.wrapping_add(b)));
                b = b.wrapping_add(1);
                out = out.wrapping_add(1);
            }
            lo = hi;
        }
        core::mem::swap(&mut src_base, &mut dst_base);
        width = step;
    }
    if src_base != from {
        for k in 0..n {
            put(r, from.wrapping_add(k), entry(r, k));
        }
    }
}

/// Sift index `root` down in the max-heap `from..from + len` keyed by segment start.
fn sift_down(r: &[AtomicUsize], from: usize, mut root: usize, len: usize) {
    let e = entry(r, from.wrapping_add(root));
    loop {
        let left = root.wrapping_mul(2).wrapping_add(1);
        if left >= len {
            break;
        }
        let right = left.wrapping_add(1);
        let child = if right < len && word(r, from.wrapping_add(right), 0) > word(r, from.wrapping_add(left), 0) {
            right
        } else {
            left
        };
        if word(r, from.wrapping_add(child), 0) <= e[0] {
            break;
        }
        put(r, from.wrapping_add(root), entry(r, from.wrapping_add(child)));
        root = child;
    }
    put(r, from.wrapping_add(root), e);
}

/// In-place zero-recursion heapsort fallback for `from..from + n` when `0..n` scratch is unavailable.
#[cold]
#[inline(never)]
fn heapsort(r: &[AtomicUsize], from: usize, n: usize) {
    let mut start = n / 2;
    while start > 0 {
        start = start.wrapping_sub(1);
        sift_down(r, from, start, n);
    }
    let mut end = n;
    while end > 1 {
        end = end.wrapping_sub(1);
        let top = entry(r, from);
        let last = entry(r, from.wrapping_add(end));
        put(r, from, last);
        put(r, from.wrapping_add(end), top);
        sift_down(r, from, 0, end);
    }
}

/// Sort entries `from..from + n` of `r` by segment start. Uses insertion sort for small sets and
/// iterative stable merge sort (or in-place heapsort when `from < n`) for larger sets.
fn sort(r: &[AtomicUsize], from: usize, n: usize) {
    if n <= INSERTION_MAX {
        insertion_sort(r, from, n);
    } else if from >= n {
        merge_sort(r, from, n);
    } else {
        heapsort(r, from, n);
    }
}

/// The sorted output of a build: merges a segment overlapping the previous one of the same
/// object and sets the flags.
struct Out<'a> {
    r: &'a [AtomicUsize],
    n: usize,
    flags: usize,
    /// The highest object end seen so far, and its object.
    reach: usize,
    reach_i: usize,
}

impl<'a> Out<'a> {
    fn new(r: &'a [AtomicUsize]) -> Self {
        Self { r, n: 0, flags: 0, reach: 0, reach_i: usize::MAX }
    }

    fn push(&mut self, e: [usize; W]) {
        let [seg_lo, seg_hi, _, o_hi, _, i] = e;
        if let Some(last) = self.n.checked_sub(1) {
            let l_hi = word(self.r, last, 1);
            if seg_lo < l_hi {
                if word(self.r, last, 5) == i {
                    if seg_hi > l_hi {
                        set(self.r, last, 1, seg_hi);
                    }
                    return;
                }
                self.flags |= NESTED;
            }
        }
        // A segment that starts inside another object's range: the ranges overlap.
        if seg_lo < self.reach && i != self.reach_i {
            self.flags |= NESTED;
        }
        if o_hi > self.reach {
            self.reach = o_hi;
            self.reach_i = i;
        }
        put(self.r, self.n, e);
        self.n = self.n.wrapping_add(1);
    }

    fn finish(self) {
        set_head(self.r, 0, self.n);
        set_head(self.r, 1, self.flags);
    }
}

/// Bytes of a region of `cap` entries.
fn bytes(cap: usize) -> usize {
    H.wrapping_add(cap.wrapping_mul(W)).wrapping_mul(size_of::<usize>())
}

/// Map a region of at least `cap` entries (its capacity written): its address.
fn alloc(cap: usize) -> Option<usize> {
    let cap = cap.max(1);
    let at = raw::mmap(0, bytes(cap), map::PROT_READ | map::PROT_WRITE, super::MAP_PRIVATE_I32 | super::MAP_ANONYMOUS_I32, -1, 0).ok()?;
    // UNSAFE(slice): the header of the region just mapped (private to this thread until published).
    #[allow(unsafe_code)]
    // SAFETY: a fresh read-write anonymous mapping of at least H words, zero-filled.
    let head = unsafe { core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<AtomicUsize>(at), H) };
    set_head(head, 2, cap);
    Some(at)
}

/// The writer's copy `c` with room for `cap` entries: its region (a new, larger one when needed).
fn room(c: usize, cap: usize) -> Option<&'static [AtomicUsize]> {
    let slot = COPY.get(c)?;
    let at = slot.load(Relaxed);
    let have = if at == 0 { 0 } else { head(region(at), 2) };
    if at != 0 && have >= cap {
        return Some(region(at));
    }
    let new = alloc(cap.max(have.wrapping_mul(2)).max(MIN_CAP))?;
    slot.store(new, Release);
    Some(region(new))
}

/// The writer's update: copy 0 becomes `src`'s entries (less those of object `gone`) and the
/// entries of objects `objs`; then copy 1 the same. Under the loader's lock.
fn update(gone: Option<usize>, objs: core::ops::Range<usize>) {
    if DISABLED.load(Relaxed) != 0 {
        return;
    }
    if update_with(gone, objs).is_none() {
        DISABLED.store(1, Relaxed);
        SEQ.fetch_add(2, Release);
    }
}

fn update_with(gone: Option<usize>, objs: core::ops::Range<usize>) -> Option<()> {
    let s = SEQ.load(Relaxed);
    let first = s == 0;
    let src = if first { region(start()?) } else { region(COPY.get(1)?.load(Relaxed)) };
    let n_src = head(src, 0);
    let m = objs.clone().map(segments).fold(0usize, usize::wrapping_add);
    if !first {
        // Readers to copy 1 (the old state) before copy 0 changes or moves; a reader still on
        // copy 0 sees `SEQ` move.
        SEQ.store(s.wrapping_add(1), Relaxed);
        fence(Release);
    }
    // The new entries go at the end of copy 0's room and are merged forward into its start.
    let dst = room(0, n_src.checked_add(m.checked_mul(2)?)?)?;
    let tail = head(dst, 2).wrapping_sub(m);
    let filled = fill(dst, tail, objs);
    sort(dst, tail, filled);
    let mut out = Out::new(dst);
    let (mut a, mut b) = (0usize, 0usize);
    loop {
        let from_src = a < n_src && (b >= filled || word(src, a, 0) <= word(dst, tail.wrapping_add(b), 0));
        if from_src {
            let e = entry(src, a);
            a = a.wrapping_add(1);
            if Some(e[5]) != gone {
                out.push(e);
            }
        } else if b < filled {
            out.push(entry(dst, tail.wrapping_add(b)));
            b = b.wrapping_add(1);
        } else {
            break;
        }
    }
    let len = out.n;
    out.finish();
    // Readers to copy 0 (the new state) before copy 1 changes or moves (the first update: no
    // reader uses either copy before `SEQ` is 2).
    if !first {
        SEQ.store(s.wrapping_add(2), Release);
        fence(Release);
    }
    let Some(other) = room(1, len) else {
        if first {
            SEQ.store(2, Release);
        }
        return None;
    };
    let words = H.wrapping_add(len.wrapping_mul(W));
    for (k, (w, v)) in other.iter().zip(dst).enumerate().take(words) {
        // The capacity word stays the region's own.
        if k != 2 {
            w.store(v.load(Relaxed), Relaxed);
        }
    }
    if first {
        SEQ.store(2, Release);
    }
    Some(())
}

/// A `dlopen` published objects `base..len` (`readers::publish`, under the loader's lock).
pub(super) fn added(base: usize, len: usize) {
    update(None, base..len);
}

/// `dlclose` unpublished object `k` (`readers::unpublish`, under the loader's lock).
pub(super) fn removed(k: usize) {
    update(Some(k), 0..0);
}

#[cfg(test)]
pub(super) fn search_region(r: &[AtomicUsize], a: usize) -> Found {
    search(r, a)
}

#[cfg(test)]
pub(super) fn build_region_for_test(entries: &[[usize; W]]) -> std::vec::Vec<AtomicUsize> {
    let m = entries.len().max(1);
    let cap = m.saturating_mul(2);
    let total = H.saturating_add(cap.saturating_mul(W));
    let r: std::vec::Vec<AtomicUsize> = (0..total).map(|_| AtomicUsize::new(0)).collect();
    set_head(&r, 2, cap);
    let tail = cap.saturating_sub(entries.len());
    for (k, &e) in entries.iter().enumerate() {
        put(&r, tail.wrapping_add(k), e);
    }
    sort(&r, tail, entries.len());
    let mut out = Out::new(&r);
    for e in tail..tail.wrapping_add(entries.len()) {
        out.push(entry(&r, e));
    }
    out.finish();
    r
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::as_conversions
)]
mod tests {
    use super::{build_region_for_test, entry, head, put, search, set_head, sort, Found, H, NESTED, W};
    use core::sync::atomic::AtomicUsize;

    fn make_region(cap: usize) -> std::vec::Vec<AtomicUsize> {
        let r: std::vec::Vec<AtomicUsize> = (0..H + cap * W).map(|_| AtomicUsize::new(0)).collect();
        set_head(&r, 2, cap);
        r
    }

    /// no spec clause (internal address-index sort): small and boundary sizes (0, 1, 2, 15, 16,
    /// 17, 32, 33) sort ascending by segment start and preserve tie-breaking order on equal starts.
    #[test]
    fn index_sort_small_and_boundary_sizes_are_sorted_and_stable() {
        for n in [0usize, 1, 2, 15, 16, 17, 32, 33] {
            let cap = (n * 2).max(1);
            let r = make_region(cap);
            let from = cap - n;
            let mut expected = std::vec::Vec::with_capacity(n);
            for i in 0..n {
                // Reverse buckets of 4 identical keys to verify both ordering and stability.
                let key = ((n - 1 - i) / 4) * 0x1000;
                let row = [key, key + 0x100, key, key + 0x100, 0, i];
                put(&r, from + i, row);
                expected.push(row);
            }
            sort(&r, from, n);
            expected.sort_by_key(|e| e[0]);
            for (k, want) in expected.iter().enumerate() {
                assert_eq!(entry(&r, from + k), *want, "n={n} pos={k}");
            }
        }
    }

    /// no spec clause (internal address-index sort): large reverse-sorted and duplicate-key inputs
    /// (M >= 128) sort accurately and stably via bottom-up merge sort (`from >= n`) and accurately
    /// via the in-place heapsort fallback (`from == 0`).
    #[test]
    fn index_sort_large_reverse_and_duplicate_keys_merge_and_heap() {
        for n in [128usize, 256, 513] {
            let cap = n * 2;
            let r = make_region(cap);
            let from = cap - n;
            let mut expected = std::vec::Vec::with_capacity(n);
            for i in 0..n {
                let key = if i % 5 == 0 { 0x4000 } else { (n - i) * 0x1000 };
                let row = [key, key + 0x800, key, key + 0x800, i, i];
                put(&r, from + i, row);
                expected.push(row);
            }
            sort(&r, from, n);
            expected.sort_by_key(|e| e[0]);
            for (k, want) in expected.iter().enumerate() {
                assert_eq!(entry(&r, from + k), *want, "merge_sort n={n} pos={k}");
            }

            // Heapsort fallback when `from < n`.
            let r2 = make_region(n);
            for i in 0..n {
                let key = (n - i) * 0x1000;
                put(&r2, i, [key, key + 0x800, key, key + 0x800, 0, i]);
            }
            sort(&r2, 0, n);
            for k in 1..n {
                assert!(entry(&r2, k - 1)[0] <= entry(&r2, k)[0], "heapsort n={n} pos={k}");
            }
            assert_eq!(entry(&r2, 0)[0], 0x1000);
            assert_eq!(entry(&r2, n - 1)[0], n * 0x1000);
        }
    }

    /// no spec clause (internal address-index search): binary search matches exact boundaries,
    /// rejects gaps, merges same-object overlapping segments, and flags cross-object overlaps.
    #[test]
    fn index_search_boundaries_gaps_and_nested_overlap() {
        let mut segs = std::vec::Vec::new();
        for i in (0..64usize).rev() {
            let base = 0x10_0000 + i * 0x4000;
            segs.push([base, base + 0x1000, base, base + 0x2000, base + 0x100, i]);
            segs.push([base + 0x1000, base + 0x2000, base, base + 0x2000, base + 0x100, i]);
        }
        let r = build_region_for_test(&segs);
        assert_eq!(head(&r, 1) & NESTED, 0);
        for i in 0..64usize {
            let base = 0x10_0000 + i * 0x4000;
            assert!(matches!(search(&r, base), Found::Hit(h) if h.i == i));
            assert!(matches!(search(&r, base + 0x1fff), Found::Hit(h) if h.i == i));
            assert!(matches!(search(&r, base - 1), Found::Miss));
            assert!(matches!(search(&r, base + 0x2000), Found::Miss));
        }

        // Overlapping extents across two objects must set NESTED -> Found::Unknown.
        let overlap = [
            [0x20_0000, 0x20_1000, 0x20_0000, 0x20_5000, 0, 1],
            [0x20_2000, 0x20_3000, 0x20_2000, 0x20_3000, 0, 2],
        ];
        let r_nested = build_region_for_test(&overlap);
        assert_ne!(head(&r_nested, 1) & NESTED, 0);
        assert!(matches!(search(&r_nested, 0x20_2500), Found::Unknown));
    }
}
