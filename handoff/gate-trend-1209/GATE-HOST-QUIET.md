# GATE-HOST-QUIET: keep story jobs off the CI gate host while a train gates

Id: GATE-HOST-QUIET
Kind: ops
Priority: 85
Size: S
Host: -
Model: opus
Effort: high
BUDGET: 40 tool calls / 120k
Premise: GATE-TREND-1209 (docs/plans/GATE-TREND-1209.md) measured that the CI gate host's turbo change costs ≤0.3
min per train. Per-test ratios after/before are 1.00 (main nextest) and 0.94 (native). The wider gate times come from
sharing the host. Mean running slots during a train were about 1.0 on 12-01..03 and 2–5 after 12-08; mean load1
correlates with nextest run wall at r=0.58 (n=54, ≈5.6 s per unit of load). Quiet light trains after 12-08 take
18.1–18.6 min, against a median of 23.5 for all light trains after. Quiet heavy trains take 24.5–26.9 min, against
up to 40.2 loaded. **RULING NEEDED before dispatch**: this changes dispatch on a host (the owner's/coordinator's
setting).

## The change

1. In the dispatcher, a CI gate holds the CI gate host. While a `ci-gate` job runs there, no new story job (gate,
   plants, probes) starts on it: they go to the other build hosts or wait. Running jobs finish. Alternative if the
   owner prefers: cap story slots on that host to N while a gate runs (measure N = 1, 2).
2. Record the decision and its rollback as an infra change (`ops infra-change`), with a canary train.
3. Measure over the next 10 Full trains, light and heavy reported separately: gate wall, CPU, and nextest run wall
   (the `Summary` line). Compare with the GATE-TREND-1209 tables. Also report the story-queue wait this adds on the
   other hosts (minutes per story), so the trade is visible.

## Proof that coverage is unchanged

Only placement changes. The gate's selection, commands and tests are unchanged; compare the nextest
`N tests run` counts and the step list of a train before and after.
