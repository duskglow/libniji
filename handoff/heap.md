# HEAP-PARK-RELEASE handoff (leg 1 → refresh)

Branch `task/heap-park-release`, head 5ceab3a58 (pushed). Role keke:~/w/n2.

## Decisions in force
- Ruling #13082 (coordinator, 12-16): large-block drop at park already exists (D-3.13), test-only. P2 = retire each
  class's current slab at park: empty → `release_slab` (D-3.33 discards past 4), partial → listed with the parked cache.
- Code: `Heap::retire_all` (cold) called from `park_cache` after `drop_large` and `collect`; self-test accessor
  `Heap::parked_holding`. D-3.11, D-3.13, D-3.33 amended (D-3.33 records retire-at-park and the new tests).
- Counts can't come from `cbench_counters.h`: it counts the calling thread only (no inherit), so a create/join row
  misses the child's park. Counts use a scratch program with an inherited user-instructions counter:
  keke `~/work/HEAP-PARK-RELEASE/{gui.c,run.sh}` (before = same tree minus the `retire_all` line, built in a
  private copy `~/work/HEAP-PARK-RELEASE/tree`, not in ~/w/n2).

## Jobs (keke)
- `heap-park-release-plants`: 3/3 CAUGHT (park-skip-release, park-skip-large, park-releases-live-slab), on head
  f18939bdd. The tests only changed since then by freeing one more block: rerun plants on the final head.
- `heap-park-release-gate` on f18939bdd: RED, two items:
  1. clippy: unused `own` in the new test → fixed in 5ceab3a58.
  2. `niji-products::image mallocdbg_products::mallocdbg_equals_the_reference`: 1 line differs from glibc. NOT YET
     DIAGNOSED. Full output: keke `~/w/n2/target/affected-steps/015.log` (grep `glibc ` / `niji ` around the
     `line N (` header; my grep for `^line` found nothing, so the header is indented). Likely cause: mallocdbg's output
     (statistics after threads exit?) now differs because exited threads' empty slabs moved to the shard. Check
     whether the test also fails on origin/next (run that single test on a base-synced role) before changing anything.
- `heap-park-release-counts` (started 13:05Z): still running at hand-off; read `~/logs/heap-park-release-counts.log`:
  `before/after/glibc burst` lines (Private_Dirty kB before threads / after exit; acceptance number), `pairs` lines
  (user instructions per create+exit pair), and two `cbench_malloc --compare --counters` tables (after first, then
  before): the malloc/free rows must match.

## Exact next step
1. Diagnose the mallocdbg diff (above), fix or report it as INFORMATIONAL if next fails the same way.
2. Sync, then rerun gate + plants (`--dir /dev/shm/claude/HEAP-PARK-RELEASE/plants-2`) on the final head.
3. Fill `handoff/reports/HEAP-PARK-RELEASE.json` from the counts log, hand back with JOBS: gate, plants, counts.
