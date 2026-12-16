# HEAP-PARK-RELEASE handoff (plan item P2; current through HEAP-PARK-RELEASE-6)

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
  trim-push-on-top (trim's old push-back): 2/2 CAUGHT by the deterministic test (job heap-park-release-6-plants).

## Numbers carried (leg 11, shiki, base = next 5ef914bd9, medians of 5, kB Private_Dirty)
gui `8 0` after exit: base 26180, head 7704 (6384-8484), glibc 1272. Burst after exit: base 16520, head 6688 (6608-7384), glibc 1268.
Head numbers predate the race fix; the review thinks the race causes head's spread.

## Next step
1. Re-measure with `handoff/HEAP-PARK-RELEASE/shape.sh` (base = next vs this head, one host with no other load, medians of 5,
   gui `8 0` and burst) and report head's spread against leg 11's. Not done in HEAP-PARK-RELEASE-6 (call budget).
2. Then land. P3 (process-wide bound on kept large blocks, ruling #13044) follows in the same files.

## Not to redo
- The start-up fault investigation (#13159/#13160 settled it). The xtask build-tag flake is owned elsewhere.
