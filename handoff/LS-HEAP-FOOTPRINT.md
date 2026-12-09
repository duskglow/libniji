# LS-HEAP-FOOTPRINT: where `ls -lR tree`'s extra heap pages came from, and the largest parts cut

Branch `task/ls-heap-footprint`. Premise: docs/plans/WL-KITS-RED-CAUSES.md proposal 5 (G2): the static ls-l-enUS
row (1.139x glibc on the Zen 1 host) touches about 42 more heap pages per run.

## Commits on the branch (base 2b0454594)

1. adf306f48 D-3.30: a mid-size block whose x4 growth forecast passes 64 KiB becomes a large block (ls's file table
   no longer leaves a 64 KiB slab block resident: -16 pages per run).
2. 7c3a2e649 D-3.32 (HEAP-DESIGN-ANALYSIS design M, owner D3 (a)): slab bitmaps sized by class and packed, still out
   of band; slot recorded in head word 7 (`R_BITS`), placed by `place_bits` under the home shard's lock; remote free
   rechecks the slot after its pin. heap_meta_products BOUND 9 -> 3.
3. 0ab0c5325: a slab that outgrows its slot gets a whole chunk (moves once at most).
4. 5f3cdcd30: `Loc::Small` carries the slab's index (`rec_at(pages, ra, i)`).
5. b6faa1db5 (leg 3): the segment free path (`free_seg`) takes its current slab's bitmap from the cache's `K_REC`
   instead of loading `R_BITS` (`locate_in` split: `block_in` = the descriptor half). This was du's +0.20%
   instructions:u and heap_mix_real's +0.2 instr/call. Plant `seg-wrong-slot`.
6. 49fdcf54c: D-3.32 text: the fast paths read no slot.

## Counts (wl_count static, mei; faults per 10 runs; base 2b0454594; head 5f3cdcd30, before leg 3's cut)

| row | base | head 5f3cdcd30 | glibc | head/glibc |
|---|---|---|---|---|
| ls-l-enUS faults | 3004 | 2764 | 2654 | 1.0414 |
| ls-lR faults | 2784 | 2554 | 2754 | 0.9274 |
| du faults | 2934 | 2884 | 3094 | 0.9321 |
| tar-c faults | 430 (noisy) | 425 | 400 | 1.0625 |
| sed-s faults | 237 | 227 | 215 | 1.0558 |
| du instructions:u | 79242175 | 79399504 (+0.20%, cut in b6faa1db5: see counts-static6) | | |

cbench_malloc (percall2, before = adf306f48's heap.rs, after = 5f3cdcd30): every row equal in instructions except
heap_mix_real 144.0 -> 144.2 (cycles 90.9 -> 90.8); percall3 re-counts after b6faa1db5.
Fault price on mei (scratch fault.c, 2000 fresh pages, perf stat -r 50 x3): 6.6k cycles:k + 0.8k cycles:u per fault.

## Jobs (mei, role s4)

Head 5f3cdcd30: gate6 green (2495 passed), plants7 9/9 CAUGHT, cycles (du and ls not slower), percall2.
Head 49fdcf54c (tree 9260ebafa): ls-heap-footprint-gate7 GREEN (2495 passed), ls-heap-footprint-plants8 (10 plants, adds seg-wrong-slot),
ls-heap-footprint-counts-static6 (5 workloads, WL_LINK=static), ls-heap-footprint-percall3 (bench-after3.txt and
after/target/niji/bench/counters-cbench_malloc.tsv in mei:~/work/LS-HEAP-FOOTPRINT/; compare with
before/target/niji/bench/counters-cbench_malloc.tsv, every row's niji_instr <= before).

## Open

- Zen 1 row and the start-up rows on the instr host: not measured (no booking). Estimate from mei: -24 faults per run;
  Zen 1 3613 -> about 3373 of 3132 (about 1.077), under 1.10.
- Residual about 11 pages per run on mei: per-class pages of segregated storage plus the file table's first block
  (HEAP-DESIGN-ANALYSIS F3).

## Exact next step

Collect gate7, plants8 (commit results.txt as handoff/LS-HEAP-FOOTPRINT-plants.txt), counts-static6 (du instructions:u
back to base level expected), percall3 (no row above before). Fix any red, else done.
Do not redo: per-class attribution (leg 1), design M, the fault-price probe.
