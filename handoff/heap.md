# HEAP-PARK-RELEASE handoff (leg 5: churn cost cut, waits for the layout fix; HEAP-PARK-RELEASE-2)

Branch `task/heap-park-release-2` (continues `task/heap-park-release`). Role mei:~/w/s1.
Code head 6cc2363dc (`live_bits` bounded by `K_END`); later commits: this note, the report, the plants results.

## Decisions in force
- Rulings #13082, #13117, #13121 (option a) and the coordinator note: the fix-forward is done in this story.
- Design (D-3.33): at park, after `drop_large` and `collect`, `Heap::cool(k, keep_empty * SLAB)` keeps each
  empty current slab current, in class order, while the bytes below the touched frontiers fit in the budget;
  other empty ones go to the shard; one with live blocks is retired and listed. Only a shard's pool head is
  `PARKED_WARM`; `trim` cools every warm cache. `park_cache` and `cool` are `#[cold] #[inline(never)]`.
- `live_bits` (every caller asks about a cache's current slab) counts only the searched words, `K_END`:
  the words past it hold no live block. That removed the 256-word software popcount per small class per exit.

## Numbers (mei; cbench_malloc thread_churn, static niji row, per create+join pair)
| | user instr | all instr | minor faults |
|---|---|---|---|
| merge base 08de4d432 | 5,277 | 83,972 | 1.0 |
| head before this leg (9b9981554) | 29,046 | 107,473 | 1.0 |
| head 6cc2363dc | 13,895 | 92,528 | 1.0 |
| glibc (host-static) | 15,597 | 80,348 | 0.001 |
Probe churn.c (dynamic, perf stat, n=3000-1000): default 14.1k user/pair; keep_empty_slabs=16: 9.0k.
8-thread burst Private_Dirty delta after exit: base ~950 kB, head 592-768 kB (3 runs), glibc 292 kB.
Profile before the fix (default keep): refill 43%, cool 23.5%, free 21%; with keep 16: cool 45%.

## Remaining cost (next)
- Default keep (4 slabs = 1 MiB budget): `touched()` charges K_END*64 blocks, so the 4096..32768 classes each
  charge a whole SLAB and are retired; the next thread refills them (~5k user). A block-precise frontier
  would keep them warm (keep=16 shows the gain: 9.0k). All instructions +8.5k over base: not profiled
  (kernel side; faults unchanged).
- The thread_churn `flt` line is not in xtask's compare table (tooling follow-up).

## Start-up page-fault red (dynamic `true` 48 > 47): layout jitter (§9, ruling #4347)
Base `.text`+`.plt` ends 128 bytes short of the page the `.niji_ro_lead` fills; the cold heap code crosses
it. No new code runs at start-up. Still red on 6cc2363dc; the story waits for the layout fix.

## Jobs on code head 6cc2363dc (mei)
- heap-park-release-2-final2: clippy 0, static 0, gate (affected: only the hot_text red above;
  tests-interposed rc 0), counts and probe above.
- heap-park-release-2-plants-4: 7/7 CAUGHT (handoff/HEAP-PARK-RELEASE-2-plants.txt).
- Superseded: gate2 (gencat/iconv reds: stale target/niji-test after the base/head role switch; gate3 on
  67942f5f9 passed them), gate3, counts2, final (rc 126: script not executable).

## Next step
Land after the layout fix (§9). Then P3: a block-precise touched frontier for the warm budget, the
process-wide bound on kept large blocks (#13044).
## Not to redo
Heap design, tests, plants (7/7), the base and head measurements above.
