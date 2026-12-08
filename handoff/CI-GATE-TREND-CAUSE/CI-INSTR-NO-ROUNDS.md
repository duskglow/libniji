# CI-INSTR-NO-ROUNDS: the CI instruction check runs no timing rounds it does not gate

Kind: tooling (xtask + liella-ops ci.py)
Size: S
Premise: the CI instr job (`cargo xtask bench --counters --runs 1 --only cbench_memref,cbench_hot,cbench_startup`)
spends 410-419 s per train in `bench/rounds` plus a 12 s settle (instr host logs `ci-instr-9ee980d0d-*`,
`ci-instr-c356487b9-*`, `step: bench/rounds`). Of those rows, 138 ratio_host rows print "not gated": host_limits.tsv
has no rows for the instr host's CPU and these benches. Only 8 cbench_startup `max_ns` rows (bounds 5-8 ms, measured
0.4-1.0 ms) are gated by timing. On the Skylake-SP host one round costs memref 6.9 s, hot 357.2 s and startup 14.0 s
(CI-GATE-TREND-CAUSE, docs/plans/CI-GATE-TREND-CAUSE.md). ci-instr ended after the gate on 86% of W49 trains.

## The change
1. xtask bench: let the counted-only path (`--counters-only`) also apply `check_instr_limits` and `check_counted`.
   Today it runs `check_counted` and COUNT-SPREAD only (xtask/src/bench.rs, the `if counters_only` branch). Then
   either add a selection of timed benches (e.g. `--time-only cbench_startup`) or run two invocations.
2. liella-ops `ops/ci.py` `instr_cmd`: counters and limits for the three benches, timing only for cbench_startup.
   This is the coordinator's change; the story supplies the exact command and its test.
3. Test: a planted over-limit count fails the new path (plants), as the old path did.

## Proof
Before/after `step:` lines on the instr host, from a CI-shaped run of the old and the new command at one head. Same
"all N budgets met" / limit verdicts. Expected: the job is ~395 s shorter.

RULING NEEDED (recommend yes): CI stops timing 137 ungated rows; the merge bench keeps them.
