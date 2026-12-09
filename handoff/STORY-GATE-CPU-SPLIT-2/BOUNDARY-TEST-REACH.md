# BOUNDARY-TEST-REACH: measure which selected tests a boundary/core change actually reaches

Kind: planning (measurement; no selection change). Size: M. Proposed by STORY-GATE-CPU-SPLIT-2 for ruling #9714
(accepted: keep the wide Direct selection; measure a finer file->test map first, then bring any narrowing).
Premise: 12-08..09 story gates select 100-280 targets when a change touches crates/boundary, crates/core/src or
crates/rt (STATIC-MALLOC-INTERNAL-2 230, SCANF-INPUT-WINDOW 234, LIBM-LD-HEADS-ON-CORES 282); tests step +7 of +9
step-min per job (handoff/STORY-GATE-CPU-SPLIT.md).

## The change
1. Pick 8 design-series changes from the last week whose gate selected 50+ targets (list in
   handoff/STORY-GATE-CPU-SPLIT.md, sample.txt in its scratch).
2. For each: the functions the diff changes, and per selected test target whether it reaches one of them, by a
   method that runs the tests (coverage instrumentation of the test build, or a breakpoint-free counter in the
   changed functions; state which). Report selected / reached / step-min of the unreached.
3. Decision rule (state it before measuring): a narrowing is worth a ruling only if the unreached targets hold
   >= 30% of the tests step-min on the sample AND a file-level rule (not per-function) would have kept every
   reached target. Otherwise stop and say the wide selection stays.

Proof: the table per change; no code lands; any narrowing it recommends is RULING NEEDED with this evidence.
