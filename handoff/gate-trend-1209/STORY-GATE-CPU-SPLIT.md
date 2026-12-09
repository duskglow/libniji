# STORY-GATE-CPU-SPLIT: why story gate CPU per job doubled since 12-08

Id: STORY-GATE-CPU-SPLIT
Kind: planning
Priority: 65
Size: S
Host: -
Model: opus
Effort: high
BUDGET: 40 tool calls / 120k
Premise: GATE-TREND-1209 measured story gate jobs (Direct tier on both sides) going from 13.0 to 24.7 min median
wall, and from 53 to 100 CPU-min median, between 11-27..12-03 and 12-08..09. Every host got slower, including
the two whose clock did not change (+37%, +33%); the gate host +87% (shared with CI gates). The host mix moved toward the
slowest host (33%→43% of jobs). Story gate logs on the hosts do not print per-test lines in the CI log format, so
selection size versus recompiles was not split.

## The change

1. For 10 story gates on each side (ops.db jobs, label like '%gate%', not ci-gate), from each host's `~/logs/<label>*`,
   extract: the tier and selection summary (tests selected, per tier), the time spent compiling (`Finished` lines,
   `Compiling` counts) and the time running tests. If the log lacks a needed figure, say so and propose the one
   log line that would add it (a tooling story).
2. Report medians and distributions of tests selected, compile seconds and run seconds per side, and the story
   ids whose selection grew most (with the changed paths that pulled them in).
3. Brief fixes ranked by minutes per story, as in GATE-TREND-1209. Anything that changes what is tested is
   RULING NEEDED.

## Proof that coverage is unchanged

Planning only: reading logs and the ops store; nothing changes.
