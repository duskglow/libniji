# HEAP-START-FOOTPRINT handoff (after HEAP-START-FOOTPRINT-2)

Branch `task/heap-start-footprint-2` (continues `task/heap-start-footprint`). Merge base 6b761cb1e (next has moved
40 commits since; not merged). Role shiki:~/w/sh3. Spec: state/briefs/HEAP-START-FOOTPRINT.md "## The change" plus the
coordinator notes of HEAP-START-FOOTPRINT-2. Code head = ba3e3f254 (b7d4c84ab reverts the WIP 3611121e8 on top, same tree).
Decisions: D-3.35 (packing area), D-3.24 amended (later segment halves its first mapping under a limit). Differences
row docs/differences.d/behaviour/small-blocks-allocated-while-the-process-has-one-thread.md; release note
docs/release-notes.d/HEAP-START-FOOTPRINT.md.

## Done in leg 4 (do not redo)

* find red fixed (ruling #12706): maps at exit of find over 200000 entries, phase 4096, base/head x limit/none
  (shiki ~/work/HEAP-START-FOOTPRINT-2: findmaps.sh, need.sh, findtrace.sh, mapsdump.c). Under a limit the locale
  archive lands in the first segment's unreserved room (segment ends at 14 MiB) and the first reservation's prefix
  ends the second at 16128 KiB, so a third segment opens for the last ~512 KiB; it mapped META + 8 slabs (2304 KiB).
  Fix ba3e3f254: `map_later_segment` halves down to one slab, as growth does. Need at 4096: 43892 vs 43628 mapped
  (264 over, allowance 548; head6 1800 over, base 45424/45416). Test extended (a_segment_after_the_first_...).
* Empty main (shiki, hot_text_products, same host): base 11974, head6 11975 of 12492. The keke over-bound reading
  (13478 of 13467) is not this story's (+1 here); keke's base was not re-read.
* Profile (callgrind on keke, its base/head6 copies; shiki has no valgrind and no PMU sampling): ls --version en
  +2508: area path about +3900 (area_take ~2050, alloc_slow entry ~1435, rust_alloc_slow ~480) vs about -1750 of slab
  set-up avoided; ~30 area takes vs refills 9 -> 7: classes that take a slab anyway first pay up to 8 slow-path takes.
* Miss-path take (3611121e8, reverted by b7d4c84ab): `area_take` as the single entry (reads the mode), called after
  malloc's group search and from rust_alloc_slow. Instructions over base (en, loader-run, median 5): ls +2553 ->
  +1629, sed +2465 -> +1122, bash +2625 -> +1474, gawk +3561 -> +2334; with AREA_TAKES 3 as well: ls +276, sed +1272,
  bash +856, gawk +2182. du about +15K (+0.08%) in every variant (not the miss path). It breaks WINDOW-BIN-BYTES:
  mode tool runs 3 windows of 2 (textdomain, strtoul, getenv, bindtextdomain land in bin 1; bin 1 headroom 244).

## Open (bars not met)

1. Instructions: en start-up rows still above next (head = head6's area: ls +2553, sed +2465, bash +2625, gawk
   +3561; du +0.08%). Next: re-apply 3611121e8 (`git revert b7d4c84ab`) and fix the layout (keep tool mode in 2
   windows: the new bytes are area_take 406 B, malloc_general 398 B in bin 0); then pick AREA_TAKES from per-class
   take counts (3 helped ls/bash, cost gawk its faults); then find du's +15K (free path: `in_area` test in
   free_entry, the Loc::Large area checks).
2. Faults: about -2..-8 per start (counts in the gate log) vs the brief's ~-7; step 1 (first cache, segment head and
   bitmaps on already-touched pages) is not started.
3. Window bin 0 headroom: 56 bytes at head6 (824 at base) from the area code in free_entry/alloc_slow; not yet moved.

## Jobs (shiki)

Running on 57d49b992 (code = ba3e3f254 + the test's unwrap): heap-start-footprint-2-gate-3 (gate.sh: affected tier,
full-profile so + hot_text_products, cargo xtask test, then counts.sh base vs final) and heap-start-footprint-2-plants-3.
Superseded: heap-start-footprint-2-gate (clippy expect_used in the new test), -gate-2 and -plants-2 (killed: started
on an unsynced tree, sync was BUSY), -plants-1 (2/2 caught, before the unwrap fix). Measurement jobs: -prod-base
(baseline), -prod-head6, -variants, -variants-2 (miss8/miss3 products), -counts-ab (the A/B table above).

## Exact next step

`~/bin/jobwait heap-start-footprint-2-gate-3 heap-start-footprint-2-plants-3` on shiki; fix any red (find and
empty-main should now be green). Then item 1 above, measuring with ~/work/HEAP-START-FOOTPRINT-2/counts.sh and
variants.sh (shiki) for AREA_TAKES A/B.
