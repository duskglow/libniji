# CI-INSTR-COUNT-ONE-PASS: handoff

Branch task/ci-instr-count-one-pass, base origin/next 74f575d95. Role shiki:~/w/sh2 (Haswell E5-2697 v3); count proof
on keke (EPYC 7551, the instr host CPU of all 32 cbench_hot limits) in ~/w/ci-instr-count-one-pass (flag #9200, as #9191).
Team: claim #21, finding #23 (filtered counted runs after clearenv print no counts; not fixed here).

## Change (one commit)
- bench/c/cbench_counters.h: `ctr_rounds(timing)` = 1 when counters on, else `timing`.
- bench/c/cbench_hot.c MEASURE: `rounds = ctr_rounds(7)`; `ctr_end(name, rounds * iters)`. Timing runs unchanged.
- bench/check_counted_pass.py: whole-process pinned instruction counter (ctypes perf_event_open, enable_on_exec),
  minus a no-row run; counted run must be 1 round, timing run 7. Uses the instructions column (user+kernel): the
  user-only column read 0 / 18.8 on shiki vs 28.0 true.
- docs/benchmarks.md paragraph; records/decisions/D-X/D-X.195.toml; plants file handoff/CI-INSTR-COUNT-ONE-PASS-plants.txt.

## Proof (keke job ci-instr-count-one-pass-proof1, script keke:~/work/ci-instr-count-one-pass/proof.sh)
Same products; 7-round (origin/next source) vs 1-round: 32 limited rows, max |delta| 0.1 instr/call, verdicts all
unchanged (getline_80 219.0 > limit 214 BOTH ways: an unchecked limit line, finding #18); COUNT-SPREAD ok both;
unlimited rows <= 0.17%; glibc side of limited rows <= 0.47%. bench/counters step 559.4 s -> 81.7 s; one counted
libniji run 75.6 s -> 10.8 s. Tables: keke:~/work/ci-instr-count-one-pass/proof1/{before,after}.tsv.

## Jobs (shiki unless noted)
- ci-instr-count-one-pass-plants1: 4/4 CAUGHT. ci-instr-count-one-pass-gate1: affected ok (xtask unit tests).
  Both ran on the tree of the final commit minus D-X.195.toml (records/ is prose for precheck).
- check1/check2: development runs of the checker (SUPERSEDED: earlier checker versions).

## Next step
precheck --jobs on the final head, push, handback-check, hand back COMPLETE.
