# LS-HEAP-FOOTPRINT: where `ls -lR tree`'s extra heap pages came from, and the largest parts cut

Branch `task/ls-heap-footprint` (continued as `task/ls-heap-footprint-2`, LS-HEAP-FOOTPRINT-2; same commits). Premise: docs/plans/WL-KITS-RED-CAUSES.md proposal 5 (G2): the static ls-l-enUS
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

## Counts (wl_count static, mei (Skylake-SP); page faults = lowest of 5 runs; base 2b0454594; final code 49fdcf54c)

From ls-heap-footprint-2-counts2 on the final head (counts-static6 on 49fdcf54c gave the same within 1 fault):

| row | base | final | glibc | final/glibc |
|---|---|---|---|---|
| ls-l-enUS faults | 3004 | 2764 | 2654 | 1.0414 |
| ls-lR faults | 2784 | 2554 | 2754 | 0.9274 |
| du faults | 2934 | 2884 | 3094 | 0.9321 |
| tar-c faults | 422 (422..433) | 426 (423..426 over two jobs) | 400 | 1.0650 (inside base's spread) |
| sed-s faults | 237 | 227 | 215 | 1.0558 |
| du instructions:u | 79242175 | 79111249 (-0.17%; leg 3's cut removed 5f3cdcd30's +0.20%) | 101364582 | 0.7805 |
| ls-l-enUS instructions:u | 883312569 | 883317230 (+0.0005%) | | 0.6429 |

cbench_malloc, percall3 (after = 49fdcf54c's heap.rs, sha256 checked; before = adf306f48's heap.rs, percall2): no row
above before in libniji instructions per call (heap_mix_real 144.0 -> 143.8, lifo_batch64 8212.1 -> 8210.7, the
malloc_free rows 121.1 = 121.1).
ls-heap-footprint-2-percall (final head, same heap.rs, host load 30-37): every row within +0.0..+0.4 instr/call of
before except realloc_grow_x2 +1.1, lifo_batch64 +3.7, realloc_grow_16step +4.4; and glibc's column (unchanged library) moved the same way
against percall3 (+0.1..+11.2: lifo_batch64 11342.2 -> 11353.4): a load shift in the counting, not the code;
niji/glibc ratios unchanged.
Fault price on mei (scratch fault.c, 2000 fresh pages, perf stat -r 50 x3): 6.6k cycles:k + 0.8k cycles:u per fault.

## Start-up layout (§9; LS-HEAP-FOOTPRINT-2)

- The direct gate (gate7, gate2) ran products, hot_text_products, cold_bss_products, heap_meta_products: green.
- ls-heap-footprint-2-fullprof (mei, role s1): `NIJI_FULL_PROFILE=1 cargo xtask so` + `hot_text_products`: 40 passed.
- layout-bins.tsv, base 2b0454594 (ls-heap-footprint-2-binsbase) vs head (ls-heap-footprint-2-binshead): heap sections in
  bin 0 +697 B (place_bits new 508 B, refill +174, collect +59, make_current +1, take_held -29, run_thread_dtors -16),
  outside bin 0 resize_slow +223 (bin 6), free_words -16, rust_dealloc -20, rust_realloc -22. These run on each class's
  first slab at start-up (place_bits keeps its rare path, find_gap, cold). Bin 0 holds 60984 B (1534 B filler)
  vs 60768 (8 filler). Other section changes (getopt, locale find_named, intl) are codegen partitioning: no file outside
  the heap changed since the base.
- `cargo xtask test` (whole workspace) not run: that is the FULL run, the train's (owner 11-19).

## Jobs

Final head, LS-HEAP-FOOTPRINT-2 (mei, role s1, synced with base origin/next = merge base 2b0454594):
ls-heap-footprint-2-gate2 GREEN (2495 passed, conformance 9/9), ls-heap-footprint-2-plants 10/10 CAUGHT,
ls-heap-footprint-2-counts2 (static, 5 workloads: the table above, identical to counts-static6 within 1 fault except
tar-c 426 vs 423, inside base's 422..433), ls-heap-footprint-2-percall (cbench_malloc; compare with
mei:~/work/LS-HEAP-FOOTPRINT/before/target/niji/bench/counters-cbench_malloc.tsv), ls-heap-footprint-2-fullprof.
Evidence only (script jobs, no tested-content record): ls-heap-footprint-2-binsbase, ls-heap-footprint-2-binshead
(mei:~/work/LS-HEAP-FOOTPRINT-2/layout-bins-{base,head}.tsv).
Superseded: LS-HEAP-FOOTPRINT's gate7, plants8, counts-static6, percall3 (role s4, same code 49fdcf54c, green, but
precheck cannot match their content to this role); ls-heap-footprint-2-gate (synced with base
origin/task/ls-heap-footprint: only handoff files changed, no tests ran); ls-heap-footprint-2-counts (started without
the cargo env, killed while queued).

## Decisions in force

D-3.30, D-3.32 (design M). Zen 1 ruling (#9569, restated for #9587): land on the Skylake-SP evidence; the first nightly
after landing measures the Zen 1 row (owe #362); over 1.10 there reopens the story. Estimate from mei's -24 faults per
run: Zen 1 3564 -> about 3324 of 3130 (about 1.06).

## Open

- Residual about 11 pages per run on mei: per-class pages of segregated storage plus the file table's first block
  (HEAP-DESIGN-ANALYSIS F3). HEAP-RELEASE-EMPTY stacks on this branch.
- FIRST_BOUND (heap_meta_products, first malloc 12) measured 4 at 5f3cdcd30; base value unknown, not tightened.

## Exact next step

None for this story: land. After landing, the Zen 1 nightly row (owe #362).
Do not redo: per-class attribution (leg 1), design M, the fault-price probe, the leg-3 free_seg cut, the bins diff.
