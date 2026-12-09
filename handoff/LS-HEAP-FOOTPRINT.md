# LS-HEAP-FOOTPRINT: where `ls -lR tree`'s extra heap pages came from, and the largest parts cut

Branch `task/ls-heap-footprint`. Premise: docs/plans/WL-KITS-RED-CAUSES.md proposal 5 (G2): the static ls-l-enUS
row (1.139x glibc on the Zen 1 host) touches about 42 more heap pages per run.

## Commits on the branch (base 2b0454594)

1. adf306f48 D-3.30: a mid-size block whose x4 growth forecast passes 64 KiB becomes a large block (ls's file table
   no longer leaves a 64 KiB slab block resident: -16 pages per run). Leg 1.
2. 7c3a2e649 D-3.32 (HEAP-DESIGN-ANALYSIS design M, owner D3 (a)): slab bitmaps sized by class and packed, still out
   of band. Slot = power of two of 64-byte units (64 B..2 KiB), aligned, recorded in head word 7 (`R_BITS`), handed
   out upward from the region start (`SEG_BITS_TOP`, line 0 word 2) under the home shard's lock (`place_bits`);
   past the top `find_gap` (63-chunk pigeonhole: a whole chunk is always free). Remote free rechecks the slot after
   its pin (new `RacePoint::RemoteChecked`, test `a_remote_double_free_whose_slab_moved_its_bitmap_is_refused`; the
   record states what stays uncaught). Unit test `a_bitmap_slot_takes_the_lowest_aligned_gap_or_a_whole_chunk`;
   heap_meta_products BOUND 9 -> 3 (measured 2, was 7).
3. 0ab0c5325: a slab that outgrows its slot gets a whole chunk (moves once at most). Did NOT change du's count.
4. 5f3cdcd30 (head): `Loc::Small` carries the slab's index; `rec_at(pages, ra, i)` (was `s % 63` per slow free).

## Counts (wl_count static, mei = Skylake-SP build host; faults per 10 runs; base 2b0454594)

| row | base | D-3.30 (adf306f48) | head 5f3cdcd30 | glibc | head/glibc |
|---|---|---|---|---|---|
| ls-l-enUS faults | 3004 | 2834 | 2764 | 2654 | 1.0414 |
| ls-lR faults | 2784 | 2614 | 2554 | 2754 | 0.9274 |
| du faults | 2934 | 2934 | 2884 | 3094 | 0.9321 |
| tar-c faults | 430/433/422 (noisy) | 427 | 425 | 400 | 1.0625 |
| sed-s faults | 237 | 237 | 227 | 215 | 1.0558 (was FAIL 1.1023) |
| du instructions:u | 79242175 | equal | 79399504 (+0.20%) | | |

Other rows' instructions:u within 0.01% of base. Verdict PASS (job ls-heap-footprint-counts-static5).
du's +0.20% is OPEN: was +0.83% at 7c3a2e649 (the `s % 63`, fixed in 5f3cdcd30); the rest is probably the `R_BITS`
load in `locate_in` (free_seg / free_slow) or `place_bits` per take. Not yet attributed.

## Jobs (mei, role s4)

On the head 5f3cdcd30: gate ls-heap-footprint-gate6, plants ls-heap-footprint-plants7 (handoff/LS-HEAP-FOOTPRINT-plants.txt,
9 plants), counts ls-heap-footprint-counts-static5 (PASS), cycles ls-heap-footprint-cycles (perf stat -r 20 cycles:u,
cycles:k for du and ls-l-enUS, base vs head; ~/work/LS-HEAP-FOOTPRINT/cyc.sh), percall ls-heap-footprint-percall2
(cbench_malloc `bench --compare --counters` in ~/work/LS-HEAP-FOOTPRINT/{before = adf306f48 heap.rs, after = head};
results bench-before.txt, bench-after.txt there). Superseded: gate4 (7c3a2e649, green), plants5 (7c3a2e649: 8 CAUGHT,
keep-short-slot WARN-NO-MSG, msg fixed since), counts-static3/4 (older heads), gate5/plants6 (killed, 0ab0c5325),
percall (killed: stale after tree).

## Exact next step

1. `jobwait` gate6, plants7, cycles, percall2 on mei. Fix any red.
2. du +0.20% instructions:u: decide with cycles (cycles:u + cycles:k du base vs head). If the head is not faster
   overall, attribute (perf record -e instructions:u on the static du kit, base vs head, `free_slow`/`locate_in`/
   `place_bits`) and cut it; else record it as an accepted cost with the cycles evidence (ratchet: no workload slower
   overall). Check cbench_malloc before/after rows (no row slower).
3. Zen 1 row not measured (no booking). Estimate: -24 faults per run from base on mei; Zen 1 3613 -> about 3373 of
   3132 (about 1.077), under the 1.10 acceptance. Residual (about 11 per run on mei) = per-class pages inherent to
   segregated storage plus the file table's first block (HEAP-DESIGN-ANALYSIS F3).
4. Hand back: report json handoff/reports/LS-HEAP-FOOTPRINT.json, `ops handback-check`.
Do not redo the per-class attribution (leg 1: classes 16..1536 32 pages, 3072..14336 9, metadata 14 -> 13 after
D-3.30; M cuts the bitmap pages: heap_meta 7 -> 2). Scratch probes in mei:~/work/LS-HEAP-FOOTPRINT/ (hm.sh BIN OUT).
FIRST_BOUND (heap_meta_products, first malloc 12) measured 4 at this head: base value unknown, not tightened.
