# STORY-GATE-CPU-SPLIT-2 handoff (planning; continues STORY-GATE-CPU-SPLIT)

Branch task/story-gate-cpu-split-2 (handoff files only; nothing in the product changes). Role keke:~/w/n1.
Scratch: ~/w/.scratch/STORY-GATE-CPU-SPLIT-2/ (xt.py runs on a host over ~/logs/<label>.log; an.py, an2.py;
xt-<host>.jsonl side B, xa-<host>.jsonl side A; an.txt, an2.txt). Population: STORY-GATE-CPU-SPLIT's jobs_fig.tsv
(affected-full logs, B 55, A 27). Do not redo the extraction.

## Why the last verify was red
story-gate-cpu-split-hbc-pre-b6d482f79-1 (mei) rc 1: `precheck: head RED`: the role held e0eb6cee9 (synced 12:04),
not the final head b6d482f79; the two handoff commits were never synced. Every other check was ok. Fix: this run
syncs its final head before the hand-back check. No product or test cause.

## The xtask step, per gate (new figures)
| side | host (run CPUs) | n | "xtask tests that run no products" median s (min..max) | products median s |
|---|---|---|---|---|
| B | keke (4) | 20 | 1540 (1032..2083) | 630 |
| B | mei (6) | 20 | 612 (344..1244) | 297 |
| B | shiki (12) | 11 | 584 (324..1003) | 575 |
| A | keke (4) / mei (6) / shiki (12) | 8 / 12 / 3 | 1461 / 681 / 669 | - |
Same allotments and step times on both sides: a fixed cost, not the trend's cause (as the last run found: 14.8 ->
15.1 step-min). keke runs get 4 CPUs ("N of the run's 4 CPUs free"; 0 free in 11 of 55 B gates on all hosts).

Why the step is selected (B, 55 full gates): record-only (`records/` or view input, "the xtask unit tests and
`cargo xtask static`") 25, of which 19 not FULL; xtask code 23; other 3; not selected 4. Record-only gates: step
median 1032 s, longer than the products build in 22 of 25: it is the gate's critical path. The 19 non-FULL
record-only gates spent 349 step-min (median 1071 s) on the whole xtask suite for one to four record files.

Why sharding (#9713, accepted) recovers little: GATE-XTASK-TESTS-PATH (landed 12-08, D-X.192) measured the step as
all run (build 0.1 s warm), led by single long tests in the xtask unit binary (s12 header_check 271 s; s19
attribute probes 189/166 s), compiler-subprocess bound; the step is `cargo test` (binaries in turn), so a shard per
binary does not split those tests, and in a 4-CPU run more parallel steps contend for the same CPUs.

## Rulings in force / open
- #9713 accepted: shard first (tooling). Brief: STORY-GATE-CPU-SPLIT-2/XTASK-STEP-CPU-LINE.md measures first, with
  a stated stop rule (the step must leave run CPUs idle for a shard to pay).
- #9714 accepted: keep the wide Direct selection; measure first. Brief: STORY-GATE-CPU-SPLIT-2/BOUNDARY-TEST-REACH.md.
- #9761 (flagged this run; ACCEPTED 14:08Z with two conditions): narrow the xtask tests on a records/-only change
  to the reader modules plus every xtask test that reads records/. Conditions: (1) the readers come from a
  path-reader scan at selection time, never a hand-kept list; (2) plants both ways (a broken reader in the set is
  caught; a NEW reader test is selected by the scan). Report minutes saved on the next 10 record-only gates.
  Brief: STORY-GATE-CPU-SPLIT-2/XTASK-RECORD-READERS.md.

## Open (not done here)
- Why the 0-target bin rose 48 -> 80 CPU-min: not the host mix (keke's share of full logs 10/27 = 37% A,
  22/55 = 40% B); not split further.
- keke's 4-CPU gate allotment doubles the xtask step against mei/shiki: a capacity question for the coordinator.

## Exact next step
Coordinator: submit XTASK-RECORD-READERS first (the largest measured saving), then BOUNDARY-TEST-REACH and
XTASK-STEP-CPU-LINE (or fold the latter into GATE-XTASK-TESTS-PATH's "next").
