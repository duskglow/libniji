# BOUNDARY-TEST-REACH-2: measure whether the name and section-reach rules select tests that reach the change

Id: BOUNDARY-TEST-REACH-2
Kind: planning (measurement; no selection change)
Priority: 78
Size: M
Host: -
Model: opus
Effort: high
BUDGET: 140 tool calls / 220k
Premise: Ruling #9714 (accepted 12-09): keep the wide Direct selection; measure a finer file->test map first.
STORY-GATE-CPU-SPLIT-2 wrote BOUNDARY-TEST-REACH for it, and it was never submitted. GATE-TREND-1210 (replays on next
611a2680a of the 120 story gates of 12-07..10) put numbers on it. Two Direct-tier rules carry most of the target
minutes:
* "names `X`": the test names the module or a one-hop user. 180.6 step-min/day selected, 106.9 selected by nothing
  else, at most 37.8 gate wall-min/day, 44 gates. The names carrying it are data 30.7, errno 28.2, heap 21.7,
  search 12.8 and cpu 12.5.
* "spec section N of a C entry the change reaches": 147.3 / 75.4 / ≤26.9, 37 gates.
The top files are crates/boundary/src/thread.rs (163 targets, 87.8 step-min/day), heap.rs (157, 74.9),
caller_alloc.rs (147, 41.7) and crates/legacy/src/stdio_compat.rs (152, 34.2). Example:
crates/core/tests/s12_stdio_clauses.rs `use niji_boundary::data` is selected by thread.rs and heap.rs because data is
their one-hop user.

## The change
1. State the decision rule first (from BOUNDARY-TEST-REACH): a narrowing is worth a ruling only if the targets the
   rule selects that do not reach the change hold ≥ 30% of the tests step-min on the sample. A file-level rule (not
   per-function) must also have kept every target that does reach it. Otherwise stop and say the rule stays.
2. Sample: thread.rs, heap.rs, caller_alloc.rs, stdio_compat.rs, plus two section-reach-heavy changes from the
   replays (scratch ~/w/.scratch/GATE-TREND-1210/replay/f). For each changed function, check per selected target
   whether running it executes the function. The method must run the tests: coverage instrumentation of the test
   build, or a counter in the changed functions. State which.
3. Per rule (names, section reach): selected / reached / step-min of the unreached, as a table with medians.
   Name which matched names (data, errno, heap, ...) the unreached targets come through.

**Deliverable:** handoff/boundary-test-reach-2.md. Any narrowing it recommends is RULING NEEDED with this evidence.
**JOBS:** the measurement jobs you run (name them).
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
