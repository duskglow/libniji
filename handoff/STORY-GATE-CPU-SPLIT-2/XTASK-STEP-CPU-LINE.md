# XTASK-STEP-CPU-LINE: a per-step CPU line, then shard the xtask step only where it leaves CPUs idle

Kind: code (tooling). Size: S. Proposed by STORY-GATE-CPU-SPLIT-2 for ruling #9713 (accepted: shard the xtask tests
first, coverage unchanged).
Premise: "xtask tests that run no products" runs median 1540 s on keke (4-CPU runs), 612 s on mei (6), 584 s on
shiki (12), 12-08..09 story gates (handoff/STORY-GATE-CPU-SPLIT-2.md); it outlasts the products build in 22 of 25
record-only gates. GATE-XTASK-TESTS-PATH (D-X.192) found it all run, no build, led by s12 header_check (271 s) and
s19 attribute probes (189/166 s) inside one unit binary.

## The change
1. In `run_steps` (xtask/src/affected.rs), print one line per step when it ends:
   `step: <label> wall <s> cpu <s> tests <n>` (cpu: the step's child rusage user+sys). Same for the gate summary.
   Plant: a step whose cpu figure is dropped or taken from the parent.
2. Measure (decision rule stated first): on a record-only replay (e.g. ld-start-table-walks at its gate head) in a
   4-CPU and a 12-CPU role, the step's cpu/wall. If cpu/wall >= 0.8 x the CPUs the step had, the step is
   CPU-bound: stop, report, no shard (the gain would be zero). Otherwise split the step so its long tests run
   beside each other (nextest per test, or s12/s19 as their own steps) and re-measure the same replay.
3. Coverage unchanged: the same test list before/after (`--list` diff in the hand-back).

Proof: the before/after table (wall and cpu of the step and the gate, both roles); direct gate; plants.
