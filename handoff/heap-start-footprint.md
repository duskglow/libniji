# HEAP-START-FOOTPRINT handoff (after HEAP-START-FOOTPRINT-2, leg 5)

Branch `task/heap-start-footprint-2` (continues `task/heap-start-footprint`). Merge base 6b761cb1e (next has moved
since; not merged). Role shiki:~/w/sh3. Spec: state/briefs/HEAP-START-FOOTPRINT.md "## The change" plus the
coordinator notes of HEAP-START-FOOTPRINT-2. Code head = 5baeecfde (gated); later commits are handoff-only.
Decisions: D-3.35 (packing area) and D-3.24 amended, now records in records/decisions/D-3/ (the s03 view is
restored to the base: the train generates it). Differences row
docs/differences.d/behaviour/small-blocks-allocated-while-the-process-has-one-thread.md; release note
docs/release-notes.d/HEAP-START-FOOTPRINT.md.

## Done (do not redo)

* Leg 4: find red fixed (ruling #12706; `map_later_segment` halves to one slab under a limit). Affected tier on
  ba3e3f254 was `affected: ok` (gate-3, stopped after it: superseded).
* Leg 5: miss-path area take re-applied (8400a5135): `area_take` is the one entry, called after `malloc`'s group
  search and by `rust_alloc_slow`, and by `alloc_slow` (a thread's first block). `alloc_slow` and `rust_alloc_slow`
  no longer repeat its tests (854247acf).
* Leg 5, layout (coordinator item 4): the WINDOW-BIN-BYTES red was not the area code alone. Those members are 64-byte
  aligned (hot library paths), so +19..+27 bytes each cost bin 0 +128 bytes in the planner's units; the free group
  (`__libc_free`, `free_area`, `area_free`: 528 B, signature `locale` only) then left bin 0 for bin 2 and pushed the
  tool groups (textdomain, strtoul, getenv, bindtextdomain: 5448 B) into bin 1 (tool 3 of 2 windows). Fix
  222887e7e: `Caller::new` (1089 B, run once at start-up by the first allocation's debugging entry, returning at
  once unless mtrace traces) keeps its test inline and its capture cold. Bin 0 headroom 56 -> 1080 (base 824); tool
  2/2; bins 1 and 2 as at the base. Inlining `take_slab` was tried and dropped (LLVM outlined `new_segment`; +12 B).
* Test: the packing-area test now checks a class with a slab takes no area block (even its freed latest one).
  Plants: handoff/HEAP-START-FOOTPRINT-2-plants.txt (4: 2 segment, 2 area-take).

## Counts (shiki, counts.sh, perf stat median of 5 through the products' loader; base = merge base products)

Head 222887e7e (= 5baeecfde code) vs base, faults / user instructions:
ls --version en 208->207 / +1606; C 187->185 / -1256. sed en 209->209 / +1160; C 195->187 / -1347.
bash en 209->206 / +1441; C 188->184 / -1712. gawk en 271->267 / +3387; C 244->240 / +172.
du -s 345->334 / +16985 (+0.09%). ls -lR 410->404 / +0.01%. sort 527->521 / -0.00%.
(Leg 4 head6, same tool: ls en +2553, sed +2465, bash +2625, gawk +3561.) Gate-5's log has the final table.

## Open (bars not met: do not land)

1. Instructions: the en start-up rows are still above the base (+1.2K..+3.4K) and du +0.09%. Next: AREA_TAKES from
   per-class take counts (leg 4's A/B: AREA_TAKES 3 gave ls +276, sed +1272, bash +856, gawk +2182 on the
   miss path, gawk en faults back to the base's); then du's +17K (free path: the `in_area` test in free_entry, the
   Loc::Large area checks); profile with callgrind on keke (shiki has none).
2. Faults: -0..-11 per start vs the brief's ~-7 on the start-up rows; step 1 (first cache, segment head and bitmaps
   on already-touched pages) is not started.
3. heap.rs health note: crates/rt/src/heap.rs over the huge-files bound and grown (2068 -> 2081 code lines; precheck
   note, not red).

## Jobs (shiki)

heap-start-footprint-2-gate-5 (gate.sh: affected tier, full-profile so + hot_text_products, cargo xtask test, counts
base vs final) and heap-start-footprint-2-plants-5 on 5baeecfde. Measurement jobs this leg: -prod-miss2 (854247acf:
layout red, counts), -h6layout (head6's release layout for the planner diff), -prod-miss3 (222887e7e: layout green,
the counts above). Superseded: gate-3 (ba3e3f254, stopped after its affected tier passed), gate-4/plants-4
(222887e7e, stopped to add the decision records). Scripts and saved layouts: ~/work/HEAP-START-FOOTPRINT-2 on shiki
(prod2.sh, h6layout.sh, *-layout/).

## Exact next step

Read gate-5 and plants-5 (`~/bin/jobwait heap-start-footprint-2-gate-5 heap-start-footprint-2-plants-5`); fix any
red. Then item 1: set AREA_TAKES from data (a variants run of 3/4/8 through prod2.sh-style builds, checking the
layout line each time), then du's free path.
