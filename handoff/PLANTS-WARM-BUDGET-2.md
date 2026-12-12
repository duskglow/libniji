# PLANTS-WARM-BUDGET-2: evict warm copies only when the eviction makes room

Branch `task/plants-warm-budget-2` (continues `task/plants-warm-budget`; base handoff `handoff/PLANTS-WARM-BUDGET.md`).
The change is commit `b882611a8`; the head adds only this note, the report and the plants results.

## What changed (review CR-PLANTS-WARM-BUDGET-R1, blocking finding 1)

- `fit_budget` (xtask/src/plants/copies.rs) first locks the free copies, least recently used first, each by its own
  non-blocking `flock`, until what they free makes room for the run's copy. It keeps those locks and removes the copies
  only when they make the take fit.
- When even all of them cannot make room, the run's copy goes (cold) and the locked free copies go only as far as
  the pool without the run's copy exceeds the budget. The review's case: 2 held 7 GB, 1 free 6 GB, own at 10 GB,
  budget 21 GB. The free copy now stays (pool 20 GB without the run's copy).
- Test: `a_held_warm_copy_is_never_evicted_and_a_run_over_budget_goes_cold` is extended (no new test). One held, one
  free and a 2 MiB own copy that cannot fit: the free copy survives. The last phase now has a free copy too, and the
  pool without the run's copy is over the budget, so that copy is trimmed.
- D-X.246 and docs/plants.md describe the new order. `.max(own_bytes)` was dropped (review note 3) because the
  rewritten line no longer needs it.

## Not done (review notes, out of this leg's scope by coordinator note)

- Note 1: an error on one copy (opening its lock file, a lock error, a removal failure) still aborts fit_budget.
- Note 2: the lstat walk is still paid on every take, and no paired wall-time run was done.
- Note 4: the `take_warm(..).and_then(..)` line in plants.rs and the long println are unchanged.
- Note 5: story ids in the helper doc comments and docs/plants.md are unchanged.

## Measured

- mei warm pool at 20:55Z: 6 copies of 0.9-4.0 GiB, 17 GiB in total, on a 126 GiB /mnt/zram (budget 42 GiB, no
  budget-gib file). Shiki's numbers were not re-measured: this run's host is mei.
- Gate `plants-warm-budget-2-gate` (mei): 10 suites, 920 passed, 0 failed (direct tier). Plants
  `plants-warm-budget-2-plants`: 6 of 6 CAUGHT, run warm in both copies under the new code (pool under budget).

## Next step

Code review round 2. After that, notes 1, 2 and 4 are candidates for a follow-up story if the coordinator wants them.
