# HEAP-LARGE-KEEP-BOUND handoff (plan item P3, libniji#42; leg 1 of a refreshed run)

Branch `task/heap-large-keep-bound`, role keke:~/w/n2 (AMD EPYC 7551, Zen 1). Base = merge base f21d64706.

## Done (leg 1)
- The large keeper moved to `crates/rt/src/heap/large.rs` (heap.rs 2,989 -> ~2,770 lines). The two comments flagged
  by CR-HEAP-PARK-RELEASE-7-R2 note 1 are fixed: `cool` ("if ... fit in what is left") and `trim` (gives the warm slabs back).
- Bound (ruling #13044, D-3.13 amended): process keeps at most max(B, B/4 x live caches), B = 16 MiB
  (`niji.malloc.keep_large_bytes`, config.rs, boundary `tunables_from_start`, `ld.so --list-tunables`, docs/tunables.md).
  The live count is changed at `first_cache` and `park_cache`; `reset_large_bound` caches the bound in `large_bound`.
  Aging: the cache's large word (`C_LARGE_N`) holds the count below bit 8 and a clock of large operations above it.
  Each entry's length word holds a 12-bit stamp below PAGE. Aged blocks go at a free (`keep_beside`) or a miss
  (`large_miss`). Dropping uses munmap, never MADV_FREE.
- Tests: heap_and_sync `kept_large_blocks_stay_within_the_process_bound_and_age_out` (new fn in an existing file);
  config unit `keep_large_bytes`; conformance `s03_keep_empty_tunable.c` extended (keep_large_bytes=0: the freed 1 MiB
  block is unmapped); ld `--list-tunables` test extended. Plants: handoff/HEAP-LARGE-KEEP-BOUND-plants.txt (8; plants-2
  caught 8/8 on 8c9fed811). Gate-2 green on 8c9fed811.
- Bench rows: cbench_malloc `malloc_free_1m` and `large_burst_3x12m` (budgets.tsv, informational ratio_host).
- Counts harness: handoff/HEAP-PARK-RELEASE/counts.sh + large.c + summary.py (base libs in
  ~/work/HEAP-LARGE-KEEP-BOUND/shape/base on keke, built by job hlkb-base-libs, kind baseline).

## Numbers (keke, NUMA node 0, medians of 5 [min-max], per pair; job hlkb-counts-3 on the fast-path head)
| row | base | head | glibc |
|---|---|---|---|
| hot 1 MiB pair, user instr | 422.5 [422.5-422.5] | 461.5 [461.5-461.5] (first try 477.5) | 369.5 |
| hot 1 MiB pair, faults | 0 | 0 | 0 |
| thread churn, user instr | 14,265.7 | 14,294.7 | 15,919.8 |
| thread churn, all instr | 115,726 [115,285-116,524] | 115,361 [113,242-116,460] | 98,168 [97,767-98,804] |
| thread churn, faults | 1.0 | 1.0 | 0.0 |
| burst 3 x 12 MiB written then freed, kB Private_Dirty kept | 36,872 | 12,296 | 0 |

## Leg 2: hot loop fixed (part 1 acceptance), parts 2 and 3 measured
- Cause of the +39 (callgrind, `large hot 20000`, per pair): `Kept::take` (24) and `Kept::push` (19) were out-of-line
  calls. The Kept methods are now `#[inline]`, and `reuse_large`'s search returns the entry it matched, so `remove`
  (was `take`) does not re-read and re-mask it. Callgrind per pair over base: +39 before, +5.2 after (8,715,659 vs
  8,611,996 over 20,000 pairs). Commit 2736d2fdb. Final counts, job hlkb-counts-4 (keke node 0, medians of 5
  [min-max], per pair): hot user instr base 422.5, head 427.5 [427.5-427.5] (1.012x; target 1.02x met), glibc 369.5;
  faults 0/0/0. Churn user instr 14,265.6 / 14,302.6 / 15,918.2; all instr 114,307 [111,874-114,874] / 114,373
  [114,232-114,818] / 95,813 [95,383-95,912]; faults 1/1/0. Burst kB kept 36,872 / 12,296 / 0.
- Gate hlkb-gate-3 green (precheck, then `NIJI_SO_CACHE=0 cargo xtask so`, then affected --run). Plants hlkb-plants-3:
  9/9 CAUGHT. New plant `empty-keeper-unbounded` (the empty-keeper path's bound check, added after plants-2 ran); it
  failed on "nothing is kept with the bound at 0", while its `msg:` names only the test: sharpen it if it is rerun.
- Part 2 (thread churn), probes on keke node 0, `large churn`: per pair, user instructions head 14.4k vs glibc 16.0k
  (ours is already lower); kernel instructions head 111.3k vs glibc 90.4k (+20.9k); faults 1.05 vs 0.04. strace -c over
  1000 pairs: libniji mmap 1020 and munmap 1005 (a new stack mapped and unmapped per thread) where glibc makes 11 mmaps
  and one madvise per thread (it reuses stacks). The kernel excess and the fault are the stack's map, first touch and
  unmap. The cut is a stack cache in the thread code (`crates/boundary/src/thread.rs`), outside this story's Touches:
  recommended as its own story (RULING NEEDED in the hand-back). The touched-frontier probe (keep=16) was not re-measured.
- Part 3 (GTK-like start; `gtk-query-settings`, no display, stopped at exit by snap.py; owners by strace -k): glibc
  1320 kB, libniji 2144 kB. Ranked in docs/plans/MEM-FOOTPRINT.md section 3.1. Top: the loader's per-object records,
  two page-sized mappings per object (`image_view` 68 x 4 KiB, `image_spans` 70 x 4 KiB) = 552 kB, two thirds of the
  gap; then the heap segment 224 kB (glibc's whole [heap] 144), the dlopen area 68, stack 64 (glibc 12), loader .bss 52,
  libc .bss 32. Scripts and outputs: keke ~/work/HEAP-LARGE-KEEP-BOUND/p3 (snap.py copy, attr.py, own.txt).

## Next step
Land (gate hlkb-gate-3, plants hlkb-plants-3, counts hlkb-counts-4). Follow-ups for the coordinator: a thread stack
cache (part 2's kernel excess) and packing the loader's per-object records (part 3's rank 1, ~400 kB per GTK process).

## Not to redo
- `bench_heap` is not a C bench: `--compare` takes the bench/c names (cbench_malloc).
- Plants: no `|` anywhere in a plant line (it is the field separator).

---

# HEAP-PARK-RELEASE handoff (plan item P2; current through HEAP-PARK-RELEASE-7)

Branch `task/heap-park-release-7` (continues `task/heap-park-release-6`; code unchanged since -6). Role keke:~/w/n2.

## HEAP-PARK-RELEASE-7 (rerun on the fixed sync, no code change)
- One sync of the final head against origin/next (23:01:56Z): record content_tree 631e294ea = the head's tree; `.issued`
  is not in it. Every job below ran on that sync; no sync after it (coordinator note: precheck's role_skip still
  counts `.issued`, #13262, story XTASK-ROLE-SKIP-ISSUED).
- precheck GREEN (static, clippy, msrv). Health notes on crates/rt/src/heap.rs: long_lines 30 -> 33, huge_files 2007
  code lines (bound 2000). Not fixed here (no code change in this leg): wrap the lines or split heap.rs in P3, which
  edits the same file.
- Plants heap-park-release-7-plants: 2/2 CAUGHT (handoff/HEAP-PARK-RELEASE-7-plants.txt).
- Shape heap-park-release-7-shape (`shape.sh head 5`, keke EPYC 7551, measure pinned to CPUs 0-7 = NUMA node 0,
  NIJI_SO_CACHE=0; base from baseline job heap-park-release-7-shape-base at 5ef914bd9). Medians, kB Private_Dirty:
  gui `8 0` after exit base 26180, head 1340 (1224-1364), glibc 1268; burst after exit base 16516, head 1520
  (1508-1524), glibc 1264; burst delta base 16360, head 1364, glibc 1156. Matches -6's mei numbers below.
- Gate heap-park-release-7-gate (NIJI_SO_CACHE=0 cargo xtask so, then affected --run).
Earlier legs (1-11) are in this file's git history; what still holds is summarised here.

## Decisions in force
- Rulings #13082, #13117, #13121 (option a), #13155, #13159/#13160 (the start-up fault red is layout jitter, not this change).
- Design (D-3.33): at park, after `drop_large` and `collect`, `Heap::cool(k, keep_empty * SLAB)` keeps each empty current
  slab current, in class order, if its touched bytes fit in what is left of the budget; other empty ones go to the shard;
  one with live blocks is listed with the parked cache. `live_bits` counts only the searched words (`K_END`).
- Warmth is settled under the pool's lock (HEAP-PARK-RELEASE-6, review CR-HEAP-PARK-RELEASE-5-R1 blocking 1):
  `push_parked` puts a warm cache at the head and returns a warm head it displaces (taken out, cooled, parked again
  cold); a cold cache goes below a warm head. `trim` puts its caches back through `push_parked`, so a cache parked
  warm while the pool is detached stays the head. Invariant: only a pool's head is `PARKED_WARM`.
- Race points `RacePoint::Parking` (between cooling and the push) and `RacePoint::PoolDetached` (trim) let tests force
  both interleavings. `parked_holding` (self-test) walks each pool under its lock and also flags a warm cache below the head.

## Tests (this leg)
- `heap_and_sync.rs::caches_parked_together_or_during_a_trim_leave_only_the_head_warm`: deterministic, both race points.
- `heap_threads.rs::threads_exiting_together_leave_only_their_pools_head_warm`: 8 real threads on CPU 0 released from one
  barrier to park at once, 20 rounds; `selftest::parked_heap_caches_holding` must be 0.
- Plants `handoff/HEAP-PARK-RELEASE-6.plants`: park-decision-split (decide before the push, push trusts it) and
  trim-push-on-top (trim's old push-back): 2/2 CAUGHT by the deterministic test (job heap-park-release-6-plants-3 on the final head).

## Numbers (refresh leg 2, mei, profile "fast", base = merge base 5ef914bd9, medians of 5, kB Private_Dirty)
Job heap-park-release-6-shape-3 (`shape.sh head 5` on s1 at d291c3c5a, CPUs 16-23 = one NUMA node; base from baseline job
heap-park-release-6-shape-base-2): gui `8 0` after exit: base 26180, head 1328 (1256-1340), glibc 1264. Burst after exit:
base 16516, head 1512 (1500-1528), glibc 1264; burst delta: base 16360, head 1356 (1348-1376), glibc 1156.
Probe (taskset, 3 runs each; head gui / burst after): one node 1312-1348 / 1496-1508; both nodes (0-7,12-19 or 0-47)
2084-2168 / 2488-2504 (base 27156-27176 / 17524-17544). One warm cache per shard, and a shard is a NUMA node: threads on
two nodes leave two (+1 MiB, the D-3.33 budget). That is the bound, not a race.
Spread: leg 11 (before the fix) head gui 6384-8484, burst 6608-7384; now under 100 kB. The race was the spread and most of
the level (gui 7704 -> 1328): the review's hypothesis holds.
Harness fix: a libc.so.6 copied seconds before a run still has dirty page-cache pages, counted as the process's Private_Dirty
(+1.2 MB before threads, +2.3 MB after, on whichever build was copied last: jobs heap-park-release-6-shape and -shape-2 are
void). shape.sh now `sync`s the libraries before measuring.
Thread churn (the cost D-3.33 records; row `cbench_malloc thread_churn`): user instructions per thread create+exit pair,
measured at 6cc2363dc: base 5,277, head 13,895, glibc 15,597 (plan/reviews/REVIEW-HEAP-PARK-RELEASE.md). Not re-measured
on the final head.

## Next step
1. Land (gate heap-park-release-7-gate, plants heap-park-release-7-plants, shape heap-park-release-7-shape-2 on keke; -shape has no tested record, same medians).
2. P3 (process-wide bound on kept large blocks, ruling #13044) follows in the same files.

## Not to redo
- The start-up fault investigation (#13159/#13160 settled it). The xtask build-tag flake is owned elsewhere.
- The shape re-measure (refresh leg 2 above); the scripts are in mei ~/work/HEAP-PARK-RELEASE-6/.
- After building another commit in a role, gate with `NIJI_SO_CACHE=0 cargo xtask so` first: a product cache hit does not
  restore target/niji-test (gate-2..4 went red on stale or missing iconv/gencat test links).
