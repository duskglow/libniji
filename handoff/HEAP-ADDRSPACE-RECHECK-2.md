# HEAP-ADDRSPACE-RECHECK-2 (issue #21: the cross-class spill, ruling #7493): handoff

Branch `task/heap-addrspace-recheck-2` (continues `task/heap-addrspace-recheck`, whose handoff holds the probe table and the
mapping-by-mapping accounting; not redone). Build role keke `~/w/n2` (Zen 1, two nodes). Scratch on keke:
`~/work/HEAP-ADDRSPACE-RECHECK-2/{base,head}/` (`measure.sh TAG`: so, layout bins, the #21 tests, malloc/startup counters).

## What was done

- Step 0: clippy + static green on the inherited head (job heap-addrspace-recheck-2-lint0, rc 0).
- The spill (D-3.34, `records/decisions/D-3/D-3.34.toml`): `Heap::spill` (cold, out of line), called from `refill` only
  where a new slab would be taken. Class c takes a written free block of c+1 or c+2 when that class has a partial slab
  and its size is a multiple of the request's alignment: its current slab's lowest free block, else its partial slab
  made current. `refill` returns `Option<Option<Block>>`, and `alloc_small` takes `align`. `retire_current` and `take_current`
  are the shared code of refill and alloc_small (always inlined).
- Test: `freed_blocks_are_reused_before_a_new_slab` (rt) extended with the cross-class cases. AS_STEPS refill/realloc and
  AS_HEADROOM tightened to the measured levels. The MOVE_STEPS comment notes those bounds predate D-3.34. Release note added.

## Measured (keke, #21 probe through the products test, pinned to one node, fixed layout)

| step (heap KiB over start) | base (next) | spill | glibc 2.39 ref |
|---|---|---|---|
| refill | 39236 | 32836 | 29568 |
| realloc | 41288 | 34888 | 28052 |
| need under RLIMIT_AS | 41288 | 34888 | 29568 |

Node-change runs: refill/realloc fall by 4096..6400 KiB at every point (MOVE_STEPS not tightened: unmeasured on Skylake-SP).
Gate on the head code (job heap-addrspace-recheck-2-head, `affected --run`): 12 suites ok, 2405 passed, 0 failed,
conformance 10/10. rc 1 came only from clippy `needless_range_loop`, fixed in 002204a5f. rt heap tests 40/40 (job -rt).
Plants (job -plants1, old loop form, 5 rt plants): 5 CAUGHT, 0 SURVIVED. Layout bins (fast profile) base -> head: no
start-up bin grew (bin 0 61318 -> 61317).

## Open: the head's bench build broke WINDOW-BIN-BYTES, so there are NO head counts yet

`cargo xtask bench --compare --counters cbench_malloc` (and cbench_startup) on the head failed in its build: "layout: 1
of 14 contracts broken: WINDOW-BIN-BYTES". The head's counters files in scratch are the base's, stale: ignore them. Cause
(from the fast-profile bins): every class's first refill called `spill`, so the tracer put it in the hot group (bin 0,
1578 B, signature float,fork,locale,...). The last commit (UNTESTED) gates the call in `refill` on a cheap inline test
that a class above has a partial slab, which never holds at a class's first refill, so `spill` stays cold.
Not measured: the per-spilled-malloc slow-path cost (coordinator note c). No cbench row spills; it needs a probe that
counts instructions of the refill step base vs head (e.g. perf stat on the #21 oracle's refill loop).

## Exact next step

1. Sync, then rerun `measure.sh head` (it also runs clippy, static and the gate). It must build the bench without a
   layout break. Compare counters vs `base/counters-*.tsv`: the bar is no row worse.
2. Measure the per-spilled-malloc cost (above). Then run the §9 start-up checks (`cargo xtask test`; full-profile so +
   hot_text_products) and plants on the final head: `handoff/HEAP-ADDRSPACE-RECHECK-2-plants.txt` (6, with the
   products plant).
3. Land only if no bench row and no start-up count is worse; otherwise DO NOT LAND with the numbers.
