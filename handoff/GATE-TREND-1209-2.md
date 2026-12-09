# GATE-TREND-1209-2 handoff

Branch: task/gate-trend-1209-2 (continues task/gate-trend-1209 at d08f73dbe). Planning only. JOBS: none.

## What this run did
* Step 0 on the inherited head d08f73dbe, on the build role: `cargo xtask static` rc 0 and `cargo xtask clippy` rc 0.
  The previous run's two reds were private-paths (already fixed by d08f73dbe) and a precheck run against an
  unsynced role (fixed by syncing). Neither was in the content.
* Synced the role to the branch head before the hand-back check.
* `ops planning-check GATE-TREND-1209 --sha HEAD`: every brief has a story (GATE-HOST-QUIET, NEXTEST-TAIL-SHARD,
  GATE-VARIANT-BUILD-OVERLAP, STORY-GATE-CPU-SPLIT).
* docs/plans/GATE-TREND-1209.md has a new "Status" section. It records the ruling state and reads the clock state
  on the CI gate host (no_turbo=1, max 3.4 of 4.0 GHz). It adds a caveat: the per-test ratio of 1.00 is smaller than
  a 4.0→3.4 GHz cap would give CPU-bound work (up to 1.18×). That suggests the all-core clock under gate load was
  already near 3.4 GHz before the change. This is an inference; no frequency history exists.

## Decisions in force
Unchanged from handoff/GATE-TREND-1209.md: the clock costs at most 0.3 min per train, the gate rise comes from
train mix plus a shared gate host, and plants have not grown since 11-27.

## Open questions
* Plants trend anchor (#9614): the owner decides.
* No CPU frequency samples are recorded in the ops metrics (an ops change, not made here).
* origin/next has a clippy warning: clippy.toml msrv "1.85" against Cargo.toml rust-version "1.95.0" (commit
  3943bc863). handback-check failed GATE-HOST-QUIET at 08:03Z with this warning listed. It is not from this branch.

## Do not redo
The per-test extraction and the splits in handoff/gate-trend-1209/. The briefs have already been dispatched.

## Exact next step
None for this chain. When this lands, GATE-TREND-1209 closes. The savings belong to the four briefed stories.
