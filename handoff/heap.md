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
