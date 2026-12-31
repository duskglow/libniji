#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::arithmetic_side_effects)]

use super::*;

/// Slab heads holding the given slots: (slab, first unit, length in units). Each slot word
/// also carries a whole slab's touched frontier (D-3.31), as a used slab's does: the
/// placement must read past it.
fn heads(slots: &[(usize, usize, usize)]) -> Vec<AtomicU64> {
    let h: Vec<_> = (0..SLABS * HEAD_WORDS).map(|_| AtomicU64::new(0)).collect();
    for &(s, u, len) in slots {
        h[s * HEAD_WORDS + R_BITS].store(with_front(w64(LOCALS + u * UNIT) | (w64(len) << 32), SLAB), Relaxed);
    }
    h
}

#[test]
fn a_bitmap_slot_takes_the_lowest_aligned_gap_or_a_whole_chunk() {
    // no spec clause (D-3.32: bitmap slot placement once a segment's upward step is spent)
    // The lowest run of the whole length, aligned to it: unit 1 is taken, so 2 units go at 2.
    assert_eq!(Tests::gap(&heads(&[(0, 1, 1)]), 5, 2), (2, 2));
    let h = heads(&[(0, 0, 16), (1, 16, 8)]);
    assert_eq!(Tests::gap(&h, 5, 8), (24, 8));
    assert_eq!(Tests::gap(&h, 5, 16), (CHUNK_UNITS, 16));
    // The slab being placed gives its own slot up.
    assert_eq!(Tests::gap(&heads(&[(3, 0, CHUNK_UNITS)]), 3, CHUNK_UNITS), (0, CHUNK_UNITS));
    // One small slot in each of the first 62 chunks: a short slot still finds a gap there,
    // a whole chunk is the last one.
    let one: Vec<_> = (0..SLABS - 1).map(|k| (k, k * CHUNK_UNITS, 1)).collect();
    assert_eq!(Tests::gap(&heads(&one), SLABS - 1, 4), (4, 4));
    assert_eq!(Tests::gap(&heads(&one), SLABS - 1, CHUNK_UNITS), ((SLABS - 1) * CHUNK_UNITS, CHUNK_UNITS));
    // The first 62 chunks full: a short slot never goes into the last chunk shorter than it,
    // so a whole-chunk view from its start stays inside the metadata.
    let full: Vec<_> = (0..SLABS - 1).map(|k| (k, k * CHUNK_UNITS, CHUNK_UNITS)).collect();
    assert_eq!(Tests::gap(&heads(&full), SLABS - 1, 1), ((SLABS - 1) * CHUNK_UNITS, CHUNK_UNITS));
}

#[test]
fn r_used_group_mask_round_trips_every_class_and_word() {
    // no spec clause (non-current slab R_USED live count and free-group mask encoding)
    for c in 0..NCLASSES {
        let n = blocks(c);
        let all = Heap::all_groups(c);
        assert_eq!(Heap::pack_used(0, all, c), all << 32, "class {c}: fresh R_USED mask");
        for used in [0usize, 1, n - 1, n] {
            let packed = Heap::pack_used(w64(used), all, c);
            assert_eq!(packed & USED_MASK, w64(used), "class {c}: used={used}");
            assert_eq!(Heap::unpack_free(packed, c), all, "class {c}: all groups");
            let empty = Heap::pack_used(w64(used), 0, c);
            assert_eq!(empty & USED_MASK, w64(used), "class {c}: empty mask used={used}");
            assert_eq!(Heap::unpack_free(empty, c), 0, "class {c}: empty mask");
        }
        let words = n.div_ceil(64);
        for j in 0..words {
            let g = j >> GROUP_SHIFT;
            let mask = Heap::unpack_free(Heap::used_group_bit(j, c), c);
            assert_ne!(mask & (1u64 << g), 0, "class {c} word {j}: group {g} must be set");
        }
    }
    // Class 0 folds adjacent group pairs (2k, 2k+1): verify both even and odd groups unpack.
    let mut combined = 0u64;
    for w in [0usize, 4, 127, 255] {
        combined |= Heap::used_group_bit(w, 0);
    }
    let unpacked = Heap::unpack_free(combined, 0);
    for w in [0usize, 4, 127, 255] {
        let g = w >> GROUP_SHIFT;
        assert_ne!(unpacked & (1u64 << g), 0, "class 0 word {w}: group {g} must be set");
    }
    assert_eq!(Heap::unpack_free(Heap::pack_used(42, (1u64 << 1) | (1u64 << 63), 0), 0), 0x3 | (0x3u64 << 62));
}

#[test]
fn registry_generation_indexing_is_contiguous_and_bounded() {
    // no spec clause (generation-0 and generation-1+ registry index mapping)
    for (c0, c1) in [(2, SEG_GEN1), (FIRST_SEGS, SEG_GEN1), (FIRST_CACHES, CACHE_GEN1)] {
        let mut next = 0usize;
        for g in 0..5usize {
            let len = gen_len_with(g, c0, c1);
            for o in 0..len {
                assert_eq!(gen_of_with(next, c0, c1), (g, o), "c0={c0} c1={c1} i={next}");
                next += 1;
            }
        }
        let (max_g, _) = gen_of_with(MAX_SEGS - 1, c0, c1);
        assert!(max_g < GENS, "c0={c0} c1={c1}: max_g={max_g}");
        assert_eq!(gen_of_with(usize::MAX - 1, c0, c1), (GENS, 0));
    }
}

#[test]
fn slab_meta_matches_classes_and_keeps_in_place_across_all_classes() {
    // no spec clause (SLAB_META division, bounds, and keeps_in_place lower bound)
    for (c, &size) in CLASSES.iter().enumerate() {
        let meta = SLAB_META[c];
        let (m, csize, min_keep, limit16) = (meta & 0xffff, (meta >> 12) & 0x1fff0, (meta >> 32) & 0xffff, meta >> 48);
        assert_eq!(uz(csize), size, "class {c}: unpacked size");
        let n = blocks(c);
        assert_eq!(uz(limit16), n * (size >> 4), "class {c}: limit16");
        for q in [0, 1, 63, 64, n / 2, n - 1] {
            if q >= n {
                continue;
            }
            let off = w64(q * size);
            let off16 = off >> 4;
            assert!(off16 < limit16, "class {c} q={q}: below limit16");
            let prod = off16 * m;
            assert_eq!(uz(prod >> 14), q, "class {c} q={q}: exact quotient");
            assert_eq!(uz(prod >> 20), q >> 6, "class {c} q={q}: exact bitmap word");
            assert_eq!((prod >> 14) * csize, off, "class {c} q={q}: exact offset");
            // Misaligned offsets must fail exact-offset check.
            for mis in [1u64, 8u64] {
                let moff = off + mis;
                let mq = ((moff >> 4) * m) >> 14;
                assert_ne!(mq * csize, moff, "class {c} q={q} mis={mis}: rejected");
            }
            if size > ALIGN {
                let ioff = off + w64(ALIGN);
                let iq = ((ioff >> 4) * m) >> 14;
                assert_ne!(iq * csize, ioff, "class {c} q={q}: interior aligned offset rejected");
            }
        }
        if n * size < SLAB {
            assert!(w64((n * size) >> 4) >= limit16, "class {c}: past-last-block offset rejected");
        }
        for req in [1, 8, 9, 16, 17, 24, 32, 48, 128, 1024, 1025, 2048, 3584, 3585, 4096, 8192, 10240, 14336, 14337, 65536] {
            let via_meta = req <= size && req > uz(min_keep);
            assert_eq!(via_meta, Heap::keeps_in_place(c, req), "class {c} ({size} B) req={req}");
        }
    }
    for (c, &meta) in SLAB_META.iter().enumerate().skip(NCLASSES) {
        assert_eq!(meta, 0, "padding slot {c} is zero");
    }
}

struct TopologyPages {
    nodes: usize,
    shard: usize,
}

impl Pages for TopologyPages {
    type General = Self;
    fn general(&self) -> &Self {
        self
    }
    fn map(&self, _len: usize, _align: usize, _node: Option<u32>) -> Option<usize> {
        None
    }
    fn unmap(&self, _addr: usize, _len: usize) {}
    fn discard(&self, _addr: usize, _len: usize) {}
    fn remap(&self, _addr: usize, _old_len: usize, _new_len: usize) -> Option<usize> {
        None
    }
    fn map_room(&self, _head: usize, _len: usize, _room: usize, _align: usize, _node: Option<u32>) -> Option<usize> {
        None
    }
    fn grow(&self, _addr: usize, _len: usize, _node: Option<u32>) -> bool {
        false
    }
    fn wipe(&self, _addr: usize, _len: usize) {}
    fn no_huge(&self, _addr: usize, _len: usize) {}
    fn huge(&self, _addr: usize, _len: usize) {}
    fn words(&self, _addr: usize, _n: usize) -> &[AtomicU64] {
        &[]
    }
    fn shard(&self) -> usize {
        self.shard
    }
    fn allowed_nodes(&self) -> usize {
        self.nodes
    }
    fn cache_slot(&self) -> Option<&AtomicUsize> {
        None
    }
}

#[test]
fn decide_topology_and_set_numa_publish_consistently_across_threads() {
    // no spec clause (D-3.20: topology publication uses Release/Acquire so readers of topology
    // observe the published numa flag).
    let threads = 4usize;
    for _ in 0..200 {
        let heap = Heap::new();
        let barrier = std::sync::Barrier::new(threads);
        std::thread::scope(|s| {
            for t in 1..=threads {
                let (heap, barrier) = (&heap, &barrier);
                s.spawn(move || {
                    let pages = TopologyPages { nodes: 2, shard: t };
                    barrier.wait();
                    assert_eq!(heap.shard_of(&pages), t);
                    assert_eq!(heap.node_for(t), Some(u32::try_from(t).unwrap()));
                });
            }
        });
        assert!(heap.topology.load(Acquire));
        assert!(heap.numa.load(Relaxed));
    }

    for _ in 0..200 {
        let heap = Heap::new();
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            let (heap, barrier) = (&heap, &barrier);
            s.spawn(move || {
                barrier.wait();
                heap.set_numa(true);
            });
            s.spawn(move || {
                let pages = TopologyPages { nodes: 1, shard: 3 };
                barrier.wait();
                while !heap.topology.load(Acquire) {
                    core::hint::spin_loop();
                }
                assert_eq!(heap.shard_of(&pages), 3);
                assert_eq!(heap.node_for(3), Some(3));
            });
        });
    }
}

struct Tests;
impl Tests {
    fn gap(h: &[AtomicU64], i: usize, need: usize) -> (usize, usize) {
        Heap::find_gap(h, i, need)
    }
}
