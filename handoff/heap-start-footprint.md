# HEAP-START-FOOTPRINT handoff (after leg 2)

Branch `task/heap-start-footprint`; code at 751107f6c (gated head), docs/handoff commits on top. Merge base 6b761cb1e.
Role keke:~/w/n1. Brief: state/briefs/HEAP-START-FOOTPRINT.md. Decision D-3.35 (plan/07-decisions/s03-memory-allocation.md),
differences row docs/differences.d/behaviour/small-blocks-allocated-while-the-process-has-one-thread.md, release note
docs/release-notes.d/HEAP-START-FOOTPRINT.md.

## What is built (do not redo)

* Packing area (step 2 of the brief): 8 KiB at slab 0 of the first reservation's segment, carved only while `Alone`,
  classes <= 1 KiB, alignment <= 16, at most 8 takes per class; map out of band (table page's last 512 B). Details: D-3.35.
* Leg 2 changes (all for the start-up layout contract WINDOW-BIN-BYTES, which was red `tool 3/2`):
  - `area_claim` keeps only the spare-segment branch; the shard-slab fallback is the cold `area_claim_slab`.
  - Reuse slot written at take (the class's latest area block, reused when the map shows it freed); `area_free` writes
    no cache word.
  - Cause of the red: at the base every start-up free took the slab-hint path, so `free_general`/`free_slow` were not
    start-up text; area frees ran them (+3.9 KB in the locale/rebind modes). `free_entry` (crates/boundary/src/heap.rs)
    now tests `HEAP.in_area(p)` after the hint miss and tail-calls `free_area`. Result: bins 1 and 2 identical to the
    base, tool 2/2; bin 0 headroom 824 -> 56 bytes (WARN near edge; the next start-up text growth will hit it).
* Step 1 of the brief (first thread cache, segment head and bitmap pages on already-touched pages): NOT done.

## Measured (job heap-start-footprint-counts-3, keke, median of 5; base vs head6 = 751107f6c)

Faults: ls en/C 171/150 -> 170/146; sed 172/152 -> 167/146; bash 196/175 -> 194/173; gawk 215/191 -> 213/188;
du 447 -> 437; ls -lR 419 -> 409; sort 41443 -> 41439. instr:u: C rows -1.6K..-1.8K (gawk C +191); en rows +1.8K..+2.5K
(ls +2478, sed +1836, bash +2008, gawk +2421); du +44562 (+0.40%); ls -lR +3933; sort -1811.
Probe malloc(24),(100),(16): glibc 32/112 apart, head 32/112, base 262144.
First version (leg 1, no cap, scan reuse) had -3..-7 faults but gawk +74K instructions.

## Open (bars not met)

1. en_US start-up instructions above next (+0.25..0.42%); du +0.40%. Cause, by reasoning (not profiled): every area
   block runs the malloc slow path (`malloc_general` -> `alloc_group` -> `alloc_slow` -> `area_take`), and a class
   that passes 8 blocks then pays its slab set-up too; frees of area blocks pay `in_area` + `free_area`. Next: profile
   `ls --version` en with `perf record -e instructions:u` base vs head to split slow-path mallocs from frees; options:
   an area fast path in `malloc_entry`'s miss (bump/reuse inline), or a smaller cap for classes that churn.
2. Faults -1..-6 vs the brief's ~-7: step 1 (metadata placement) is the rest.
3. Bin 0 headroom 56 bytes.
4. Gate heap-start-footprint-gate-3 (a77289378) RED, two product tests (static's two hits, a host name in D-3.35 and a
   home path here, are fixed on the head after it; clippy is clean there):
   - `hot_text_products::init_dynamic_empty_main_stays_within_its_instruction_bound`: 13478 of 13467 (+11). An empty
     main's few allocations now run `area_take`/`area_claim` on the slow path. Same root as item 1.
   - `heap_meta_products::find_over_200000_entries_bounds_its_address_space` (heap_meta_products.rs:462): under an
     address-space limit find needs 44688 KiB vs 42888 without one (+1800 > 548 allowed). Not diagnosed. Suspect: the
     first segment skips slab 0 for the area, or `area_claim_slab` takes a shard slab when the limit changes the first
     reservation; compare the segment/slab layout with and without the limit.
   The §9 steps (full-profile so + hot_text_products, `cargo xtask test`) did not run (the gate stops at affected).
   Full-profile so itself was green on head6 (job so-head6).

## Exact next step (continuation)

Fix item 4's two tests and item 1's instruction cost together (an inline area take at `malloc_entry`'s fast-path miss
would serve both), rebuild with `prod.sh`, re-count with `faults.sh base <tag>` (scripts in the story's work directory
on the role), then the gate script (affected, full-profile so + hot_text_products, `cargo xtask test`) and the plants file.

## Jobs

heap-start-footprint-so-head6 (build, green layout), heap-start-footprint-counts-3 (counts), heap-start-footprint-gate-3
(affected + full-profile so + hot_text_products + xtask test), heap-start-footprint-plants-4 (9 plants, 9 caught). Superseded:
so-head2..5 (layout red), so-base2 (baseline bins), counts-2, plants, plants-2, plants-3, gate and gate-2 (clippy red, fixed). Layout files: keke ~/work/HEAP-START-FOOTPRINT/lay-base,
lay-head5. Merge-base worktree: `base/` in the story's scratch directory (remove with `git worktree remove`).

## For leg 3 (run deadline 2026-12-15T04:50Z)

About 70 minutes remain at this refresh. First the two red product tests of item 4 (a gate run is ~15 min on keke),
then re-gate; the en_US instruction bar (item 1) needs design work a continuation run should own. Hand back
INCOMPLETE naming the last gate if the red cannot be fixed in time (handback-check is red while gate-3 is the last gate).
