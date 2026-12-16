# HEAP-PARK-RELEASE handoff (plan item P2; current through HEAP-PARK-RELEASE-6 refresh leg 2)

Branch `task/heap-park-release-6` (continues `task/heap-park-release-5`). Role mei:~/w/s1.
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
  trim-push-on-top (trim's old push-back): 2/2 CAUGHT by the deterministic test (job heap-park-release-6-plants-2 on the final head).

## Numbers (refresh leg 2, mei, one build profile "fast", base = merge base 5ef914bd9, head built from 259c19602)
Job heap-park-release-6-shape (`shape.sh measure 5` on role s1, placed on CPUs 0-7, one NUMA node: job heap-park-release-6-nodes), medians of 5, kB Private_Dirty:
gui `8 0` after exit: base 28528, head 1344 (1320-1364), glibc 1268. Burst after exit: base 19320, head 1512 (1508-1544), glibc 1260;
burst delta: base 17964, head 1356 (1352-1384), glibc 1156.
Probe (taskset, 3 runs each; head gui / burst after): one node (0-7 or 12-19) 1312-1348 / 1496-1508; both nodes
(0-7,12-19 or 0-47) 2084-2168 / 2488-2504 (base 27156-27176 / 17524-17544). Head keeps one warm cache per shard, and a shard is a
NUMA node: threads on two nodes leave two warm caches (+1 MiB, the D-3.33 budget). That is the bound, not a race.
Spread: leg 11 (before the fix, shiki) head gui 6384-8484, burst 6608-7384; now under 100 kB per CPU set. The race was the spread,
and most of the level (gui 7704 -> 1344): the review's hypothesis holds.
Unexplained, base only: in the job base read burst "before" 1360 and gui 28528 kB; probe runs on the same CPUs 0-7: 140-148 and 26164. Not chased (next's code).

## Next step
1. Land (gate and plants green on 259c19602; a19c5b685 and later commits change only handoff/).
2. P3 (process-wide bound on kept large blocks, ruling #13044) follows in the same files.

## Not to redo
- The start-up fault investigation (#13159/#13160 settled it). The xtask build-tag flake is owned elsewhere.
- The shape re-measure (refresh leg 2 above); the scripts are in mei ~/work/HEAP-PARK-RELEASE-6/.
