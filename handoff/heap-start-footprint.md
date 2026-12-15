# HEAP-START-FOOTPRINT handoff (after leg 3)

Branch `task/heap-start-footprint`; code at a90ee03ef (gate-4 head), docs/handoff commits on top. Merge base 6b761cb1e.
Role keke:~/w/n1. Brief: state/briefs/HEAP-START-FOOTPRINT.md. Decision D-3.35 (plan/07-decisions/s03-memory-allocation.md),
differences row docs/differences.d/behaviour/small-blocks-allocated-while-the-process-has-one-thread.md, release note
docs/release-notes.d/HEAP-START-FOOTPRINT.md.

## What is built (do not redo)

* Packing area (step 2 of the brief): 8 KiB, carved only while `Alone`, classes <= 1 KiB, alignment <= 16, at most
  8 takes per class; map out of band (table page's last 512 B). Details: D-3.35.
* Leg 3 (a90ee03ef): the area moved out of slab 0 of the first segment into the first reservation, between its tables
  and its first cache chunk (`first_reservation` maps `tables + AREA + CACHE_CHUNK` before the segment and sets
  `area`). Why: in slab 0 it cost the first segment a usable slab, and under an address-space limit `find` over 200000
  entries needed 1800 KiB more than it maps without one at layout phase 4096 KiB (gate-3,
  heap_meta_products::find_over_200000_entries_bounds_its_address_space). Now it costs 8 KiB of address space. The cold
  claim (`area_claim`, `area_claim_slab`) and the slab-0 skip in `take_slab` are gone; a heap without a first
  reservation has no area. Tests: the three first-reservation layout tests include the 8 KiB; the area test writes
  every area block it gets (the thread cache past it must stay intact). Plant `area-slab0` replaced by
  `area-placement` (cache chunk overlapping the area).
* Leg 2: free of an area block from `free_entry` after the slab-hint miss (`HEAP.in_area` -> `free_area`); reuse slot
  written at take. Layout contract WINDOW-BIN-BYTES green on head6 (bin 0 headroom 56 bytes).
* Step 1 of the brief (first thread cache, segment head and bitmap pages on already-touched pages): NOT done.

## Measured (job heap-start-footprint-counts-3, keke, median of 5; base vs head6 = 751107f6c, area in slab 0)

Faults: ls en/C 171/150 -> 170/146; sed 172/152 -> 167/146; bash 196/175 -> 194/173; gawk 215/191 -> 213/188;
du 447 -> 437; ls -lR 419 -> 409; sort 41443 -> 41439. instr:u: C rows -1.6K..-1.8K (gawk C +191); en rows +1.8K..+2.5K;
du +44562 (+0.40%); ls -lR +3933; sort -1811. counts-4 (base vs head7 = a90ee03ef) re-measures after the move.

## Open (bars not met)

1. en_US start-up instructions above next (+0.25..0.42%); du +0.40%; gate-3's empty-main bound 13478 of 13467 (+11 in
   1/10000, about 105 instructions). Cause, by reasoning (not profiled): every area block runs the whole malloc slow
   chain (`malloc_general` -> `alloc_group` -> `alloc_slow` -> `cache` -> `mode::now` -> `area_take`), where a class's
   2nd..8th block on next is a fast-path hit; a class that passes 8 pays its slab set-up too. Leg 3 removed the claim
   call only. Next: `perf record -e instructions:u` of `ls --version` en, base vs head7, to split the chain's cost;
   option: take area blocks in `alloc_group` (the fast-path miss, before the slow chain), which needs the area state
   reachable without `&self` (e.g. in the own cache's class word K_AREA plus a base word), or a lower AREA_TAKES chosen
   from per-class take counts of the four programs.
2. Faults -1..-6 vs the brief's ~-7: step 1 (metadata placement) is the rest.
3. Bin 0 headroom 56 bytes.

## Jobs

Leg 3: heap-start-footprint-gate-4 (gate4.sh: affected, full-profile so + copy to ~/work/HEAP-START-FOOTPRINT/head7,
hot_text_products, `cargo xtask test`), heap-start-footprint-plants-6 (9 plants, 9 caught), heap-start-footprint-counts-4
(counts4.sh: waits for head7, then faults.sh base head7). plants-5 refused (directory pre-created; no run).
Earlier: so-head6, counts-3, gate-3 (red: the two tests above), plants-4 (9/9 caught).

## Exact next step (continuation)

Read gate-4 (`grep -E "FAIL|panicked|WARN" ~/logs/heap-start-footprint-gate-4.log`), plants-6 and counts-4. If the
find test is green and the empty-main bound still red, do item 1 (profile, then the area take at the fast-path miss),
rebuild with gate4.sh/counts4.sh (new labels), plants on the changed lines.
