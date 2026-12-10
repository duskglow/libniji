# RELEASE-STEP-NEXTEST: the CI release start-up step runs its tests the way the full run does

Id: RELEASE-STEP-NEXTEST
Kind: ops
Priority: 64
Size: S
Host: -
Model: opus
Effort: medium
BUDGET: 60 tool calls / 100k
Premise: backlog #211 (RELEASE-STEP-EXEC-FAIL #8180) is still true (BACKLOG-G1-TRIAGE, 12-10; the 12-08 triage listed it as done, but the live setting says otherwise). The live `ci_gate_cmd` (ops.db settings) runs the release step as `NIJI_FULL_PROFILE=1 cargo test -p niji --test hot_text_products`, all tests in one process, beside `cargo xtask affected --tier full --run`, which uses nextest (one process per test). A race between tests in the harness shows up only in the release step. Trains 1164-1167 went red on that step tonight (real headroom; see HOT-TEXT-COUNTS-ON-PASS), so its verdicts must be trusted.

## The change

Decision rule first: switch the release step to the runner the full run uses (`cargo xtask nextest`, or `cargo nextest run` on the same test target), unless that costs more than ~30 s per product train or changes a verdict on next. Measure on the CI host's sibling tree (or a copy on a story role): wall time and per-test verdicts for both runners, 3 runs each on next. Then change the setting through `ops infra-change`, with a canary, and record the decision in LOG.md.

**Deliverable:** the measured table, the settings change recorded as an infra change, a green canary.

**JOBS:** none (Kind: ops: name the ops test command and its result).
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
