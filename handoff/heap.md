# HEAP-PARK-RELEASE handoff (leg 3: warm parked slabs, HEAP-PARK-RELEASE-2)

Branch `task/heap-park-release-2` (continues `task/heap-park-release`). Role mei:~/w/s1.
Code head 6046fe3ee (gate ran on it); later commits: plants file and this note only.

## Decisions in force
- Rulings #13082, #13117, #13121 (option a) and the coordinator note: the fix-forward is done in this story.
- Design (D-3.33 rewritten): at park, after `drop_large` and `collect`, `Heap::cool(k, keep_empty * SLAB)`
  keeps each empty current slab current, in class order, while the bytes below the touched frontiers
  (`Heap::touched`) fit in the budget. Other empty ones go to the shard (`release_slab`); one with live blocks
  is retired and listed, as P2 did (a test needs the next thread to collect and reuse freed blocks).
  The cache parks as `PARKED_WARM` (C_PARKED = 2). Only a shard's pool head may be warm: `park_cache` first
  `take_warm`s the head (pops it as `unpark` would), cools it with budget 0 and re-parks it `PARKED`.
  `trim` cools every warm cache in its pool walk (it reverses the pool order, so none may stay warm).
- `parked_holding` (self-test): flags a parked cache with a large block, or empty touched bytes above
  0 (cold, or not the pool head) or above the budget (warm head).
- Bench row `cbench_malloc thread_churn` (budgets.tsv row added): create+join of a thread that mallocs 25 sizes
  and 1 MiB. Counted run: its own inherited counters, `ctr` line (all + user instructions) plus a
  `flt<TAB>thread_churn<TAB>minor faults per pair` line on stderr. xtask's table does not show `flt`
  lines yet (tooling follow-up).
- Boundary test `a_new_thread_takes_over_a_parked_cache`: logic unchanged, comment says the block must match
  because the last parked cache's emptied slab stays warm. NOTE: in plain mode it cannot tell warm from
  released (the shard's LIFO list hands the same slab back; plant park-no-warm survived it), so the warm
  plant is proven by `heap_and_sync::exited_threads_leave_no_empty_slab...` (trim gives warm slabs back).

## Results so far (mei)
- `heap_and_sync`: 45/45 pass. Plants: 6/6 CAUGHT (job heap-park-release-2-plants-2,
  /mnt/zram/claude/HEAP-PARK-RELEASE-2/plants-2). Superseded: heap-park-release-2-plants (5/6, park-no-warm
  pointed at the boundary test).
- Gate heap-park-release-2-gate (affected --run + test-step tests-interposed) on 6046fe3ee: ONE red,
  `hot_text_products::init_dynamic_startup_only_program_stays_within_its_page_fault_bound`: dynamic program,
  fast products, 48 page faults > DYN_TRUE_BOUND 47 (exact row in tests/data/hot_text_bounds.tsv). The last
  leg noted 0 headroom on this bound. Likely a text layout shift from the larger `park_cache`
  (`take_warm`/`push_parked` are inlined into it; `cool` is cold). Not analysed yet. Did tests-interposed run?
  Check the gate log (it is chained after affected, so it did not run because affected failed).
- Counts job heap-park-release-2-counts (queued after the gate: `cargo xtask bench --compare --counters
  --runs 1 --rows thread_churn cbench_malloc` in ~/w/s1, log ~/logs/heap-park-release-2-counts.log):
  read its result; the `flt` lines are in the raw stderr if xtask keeps it.

## Next steps, in order
1. Fix the start-up fault red (§9 of developer-flow-reference: layout keys). First check whether it reproduces
   on the merge base / on 17f170040 (the bound may be flaky at 0 headroom, or P2 itself moved it). Try making
   `park_cache` `#[cold] #[inline(never)]` and moving `take_warm`/`push_parked` out of line. Never loosen the
   bound without a ruling.
2. Counts: thread_churn instructions and faults on this head, on 17f170040 (P2 only) and on the merge base
   08de4d432 (copy bench/c/cbench_malloc.c in; a baseline job on a role synced with --base from a clean tree).
   Expect after ~15.9k toward the old 15899, before 53559 (glibc 58020; numbers from keke).
3. 8-thread burst private dirty after exit: a scratch program (8 threads, each like `churn_body`, join, read
   /proc/self/smaps_rollup Private_Dirty) against libniji and glibc. P2 leg: 1.1 MB (glibc 1.25 MB) on keke.
4. Gate again with tests-interposed run (it is where CI found the red), precheck, hand back with the bench
   row before/after and the private-dirty number.

## Not to redo
The heap design and tests above; the plants (6/6 on the code at 6046fe3ee).
