# HOT-TEXT-TRACE-SPLIT: run the long layout test's four traces as their own tests, so nextest runs them in parallel

Id: HOT-TEXT-TRACE-SPLIT
Kind: tooling (test file only; nothing checked less)
Priority: 70
Size: S
Host: -
Model: opus
Effort: medium
BUDGET: 80 tool calls / 150k
Stacked on: HOT-TEXT-COUNTS-ON-PASS (same file, crates/core/tests/hot_text_products.rs)
Premise: HOT-TEXT-PRODUCTS-COST (handoff/hot-text-products-cost.md): `init_data_clusters_hold_at_every_text_phase` is
147 s main / 94 s native (CI medians, 10 runs) and strictly serial (1.00 CPUs). 75.6 s of its 88.5 s on keke is the
traced tail (4 gdb traces of 18.5-22.1 s each, plus a link and canon_host.sh); the pad matrix is 12.8 s. In small story
gates this one test is the `test -p niji` step (mei 1-target gate: 116 s step). Splitting cuts no test-seconds (the
GATE-TREND step-min model sees nothing). It cuts the step's tail, ≈ -2.9 min per gate where the test is the tail of
both passes. If the coordinator does not accept tail wall as the measure (open question in that handoff), do not
start this.

## The change
1. Keep `init_data_clusters_hold_at_every_text_phase` as the pad matrix only: all 14 padded links, the `.rodata1`
   and `.data1` checks, the cross-pad fault-count equality at the lbss/data pads and the FORK_BOUND check (these
   compare ACROSS pads, so they stay in one test).
2. Move `startup_text_outside_the_hot_group`'s per-mode trace into one test per mode of `TRACED_STARTUP_MODES`
   (true, locale, tool, fork): each does its own unpadded link, runs `canon_host.sh` only when its mode needs the
   archive redirect (locale, tool), traces its mode and asserts no libc.a function outside the hot group. Keep the
   per-mode "functions ran" line. The names follow the file's `init_` convention and each doc comment keeps the
   decision ids (D-X.64, #8133, #8323). No spec clause (layout of the products).
3. Rules: no bound, pad or mode checked less. A function outside the hot group in any mode still fails a test.
   Update the bounds-table or harness self-tests only if they list test names (check
   `harness_bounds_table_holds_exactly_the_bounds_the_tests_read`).
4. Plants (`cargo xtask plants`): a plant that moves one start-up function out of the hot group must fail the
   matching mode's test. A plant that breaks the cross-pad equality must fail the pad-matrix test.
5. Counts: the direct gate's `test -p niji` per-test lines, before and after, on the same host: the new tests' sum
   (test-s) within +10% of the old test, and the longest part ≤ 35% of the old test's time.

**Deliverable:** the split, plants, before/after per-test seconds and test-s sum.
**JOBS:** gate, plants.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
