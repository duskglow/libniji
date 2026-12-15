# HEAP-START-FOOTPRINT handoff (after leg 3)

Branch `task/heap-start-footprint`; code = a77289378 (gate-3's head; the leg-3 move a90ee03ef was reverted by
0f5231946), docs/handoff commits on top. Merge base 6b761cb1e. Role keke:~/w/n1. Brief: state/briefs/HEAP-START-FOOTPRINT.md.
Decision D-3.35 (plan/07-decisions/s03-memory-allocation.md), differences row
docs/differences.d/behaviour/small-blocks-allocated-while-the-process-has-one-thread.md, release note
docs/release-notes.d/HEAP-START-FOOTPRINT.md.

## What is built (do not redo)

* Packing area (step 2 of the brief): 8 KiB at slab 0 of the first reservation's segment, carved only while `Alone`,
  classes <= 1 KiB, alignment <= 16, at most 8 takes per class; map out of band (table page's last 512 B). D-3.35.
* Leg 2: free of an area block from `free_entry` after the slab-hint miss; reuse slot written at take. Layout contract
  WINDOW-BIN-BYTES green on head6 (bin 0 headroom 56 bytes).
* Step 1 of the brief (first thread cache, segment head and bitmap pages on already-touched pages): NOT done.

## Tried in leg 3, do not redo

Area moved into the first reservation's prefix (between tables and cache chunk; a90ee03ef, gate-4 red, reverted):
find's +1800 KiB unchanged (44696 vs 42896), and the area's own 8 KiB put two address-space bounds over by 8
(`the_heap_keeps_address_space_near_its_use` 31052 > 31044, `the_heap_bounds_address_space_after_a_node_change`
33356 > 33348). Empty-main ratio 13478 -> 13475 only. Plants on it: 9/9 caught (plants-6).

## The find red, diagnosed (heap_meta_products::find_over_200000_entries_bounds_its_address_space)

keke `~/work/HEAP-START-FOOTPRINT/findneed.sh <phase> <tags>` (the test's find_need method, ADDR_NO_RANDOMIZE,
en_US, 200000 entries on /dev/shm; products copies base and head6), phase 4096 KiB:
merge base needs 44416 KiB under a limit, maps 44408 without one (over 8); head6 needs 44420, maps 42620 (over 1800).
At phase 0 head6 needs 42620 against base 44152. So the change does not raise the need under a limit (+4 KiB); it
lowers what the run without a limit maps by 1788 KiB, and at phase 4096 the limited run does not get that saving
(a placement step under the limit). The test's rule (need <= mapped without a limit + 548) is red for that reason.
RULING asked (hand-back): fix the limited placement so it matches (recommended: compare /proc/self/maps of the two
runs at phase 4096, a VmSize-at-exit preload variant that also dumps maps), or accept with the base's need as the
reference for this test.

## Open (bars not met)

1. Instructions. Empty main (gate-3/4 test): 13478/13475 of 13467. em.sh (keke, median of 7, empty main via the
   products' loader): base 131229, head6 131287 (+58). Other branches read 13462 on 12-14, so the merge base's own
   reading is not known: run the test at the base before calling the whole excess ours. en_US start-up rows +1.8K..+2.5K
   instructions over next (+0.25..0.42%), du +0.40% (counts-3). Cause, by reasoning (not profiled): every area block
   runs the whole slow chain (`malloc_general` -> `alloc_group` -> `alloc_slow` -> `cache` -> `mode::now` ->
   `area_take`) where a class's 2nd..8th block on next is a fast-path hit, and a class past 8 also pays its slab
   set-up. Next: `perf record -e instructions:u` of `ls --version` en, base vs head6; options: take area blocks at the
   fast-path miss (`alloc_group`), which needs the area base reachable without `&self`, or a lower `AREA_TAKES` chosen
   from per-class take counts of the four programs.
2. Faults -1..-6 vs the brief's ~-7: step 1 (metadata placement) is the rest.
3. Bin 0 headroom 56 bytes.

## Measured (counts-3, keke, median of 5; base vs head6 = 751107f6c, same code as now)

Faults: ls en/C 171/150 -> 170/146; sed 172/152 -> 167/146; bash 196/175 -> 194/173; gawk 215/191 -> 213/188;
du 447 -> 437; ls -lR 419 -> 409; sort 41443 -> 41439. instr:u: C rows -1.6K..-1.8K (gawk C +191); en rows +1.8K..+2.5K;
du +44562 (+0.40%); ls -lR +3933; sort -1811.

## Jobs

Leg 3: heap-start-footprint-gate-4 (a90ee03ef, red: find, two +8 KiB bounds, empty main), heap-start-footprint-plants-6
(a90ee03ef, 9/9 caught), heap-start-footprint-counts-4 (stopped: it waited for gate-4's full-profile products, which
were never built). plants-5 refused (directory pre-created, no run). For the current code: gate-3 (red: find, empty
main), plants-4 (9/9), counts-3, so-head6 (layout green). Scripts on keke ~/work/HEAP-START-FOOTPRINT: gate4.sh,
counts4.sh, em.sh, findneed.sh, faults.sh, prod.sh.

## Exact next step (continuation)

Get the ruling on the find test; meanwhile do item 1 (profile, then the area take at the fast-path miss) and run the
empty-main test at the merge base for its reading; then gate4.sh/counts4.sh under new labels, plants on changed lines.
