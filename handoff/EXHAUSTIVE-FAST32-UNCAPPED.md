# EXHAUSTIVE-FAST32-UNCAPPED handoff

Branch `task/exhaustive-fast32-uncapped` (from next 1ff4cfa16). Code head c27be2d55. Later commits change only the handoff.

## What capped the row (established before any change)
- On shiki, `weekly-exhaustive-20261209-r43` (`fast32::tests::fast_path_agrees_exhaustively`) ran from 12-09 15:19Z
  to 12-10 03:20Z. jobs.tsv shows rc 124 after 43,212 s, about 648k CPU-s (about 15 cores). Its log is empty
  because cargo test captures output until the test ends.
- 43,212 s is the slots no-progress watchdog's **runaway backstop**, `SLOT_MAX_MIN` (default 720 min). It was not the
  stall clock (the row kept using CPU), not a wall-time cap in the sweep, and not a sample cap in the test (the test
  had none). `weekly_exhaustive.sh` labels rc 124 as "capped".
- Cause: one job ran all 23 fast32 functions × 2^32 operands × 4 modes (about 2^36 calls) against the plain accurate
  path. That included erff and erfcf on the 384-bit path (about 2·10^5 instructions per call). Each thread had a fixed
  slice, so cheap ranges left threads idle. The run's cost is in the function count, not the per-call speed.

## Change (systemic: one job per function, enforced by a test)
- 14 of the 23 functions already had their own exhaustive rows: asinf..tanf, plus erff/erfcf against the tiered
  oracle, a superset of `eval`. sincosf stays covered: the sinf row checks it against sinf/cosf in `agree_in`.
- The omnibus test (and `FAST32_SWEEP`) is removed. Nine per-function tests replace it (`expf`, `exp2f`, `exp10f`,
  `logf`, `log2f`, `log10f`, `log1pf`, `expm1f`, `cbrtf` `_fast_path_agrees_exhaustively`). They use the existing
  chunked work-sharing `exhaustive()`. Each is registered as a Group::Exhaustive row with STRIDE1.
- New unit test `every_fast_function_has_its_own_exhaustive_sweep`: fails if any name in `NAMES` has no
  `<name>_fast_path_agrees_exhaustively` in tests.rs or erf.rs. A new function added to ALL can no longer slip back
  into a shared job.
- No cap remains on these rows other than the slots backstop. Measured need per row on shiki: 446–726 s wall (r1–r5),
  so the 720-min backstop has more than 50× margin.

## Proof
- keke: `exhaustive-fast32-uncapped-gate` (affected --run) rc 0: 19 suites, 2,726 passed, 0 failed.
  `exhaustive-fast32-uncapped-plants` rc 0: 2/2 caught. `exhaustive-fast32-uncapped-check` rc 0: the new test, xtask
  longsweeps tests incl. `the_tables_match_the_tree`, and `--list`.
- shiki run of the nine rows (labels `exhaustive-fast32-uncapped-r1..r9`, runner
  `~/work/EXHAUSTIVE-FAST32-UNCAPPED/rows.sh`, SCHED_IDLE + nice 19 through slots, the yield file honoured):
  r1 expf ok 726 s (3,347,011,924 calls taken of 2^34); r2 exp2f ok 501 s (3,358,135,324); r3 exp10f ok 510 s
  (3,352,471,272); r4 logf ok 467 s (8,556,339,296); r5 log2f ok 446 s (8,556,330,716). No mismatch so far.
  r6–r9 (log10f, log1pf, expm1f, cbrtf) were PENDING at hand-back: each waits up to about 1 h for an L slot on a
  shiki loaded by role gates. The runner deletes `~/w/exhaustive-fast32-uncapped` and writes
  `~/logs/exhaustive-fast32-uncapped-done` when it ends.

## #292 (yields on a shared host): does it still apply to this row?
- The frozen part of #292 was that a yielding row spends its time cap. That no longer applies here. A yield kills the
  row's process group, and the row reruns under a new label (`-yN`), so each attempt gets a fresh backstop. Rows are
  about 8 min, so a yield costs at most one row's 8 min, not 12 h.
- What still applies: the backstop and stall clocks count wall time. A row starved at SCHED_IDLE on a saturated host
  (CPU below 2 s per 30 s poll for 30 min) is ended as "stalled", rc 124. Fix (ops, slots `watch_job`): pause both
  clocks while the job's cgroup is runnable but not running. Read that from `cpu.pressure` (some) or from
  `cpu.stat` throttling, so starvation never counts as no progress. Not done here (ops repo, not this branch).

## Informational
- `~/w/exhaustive` from the 12-09 run is still on shiki (58 rows done). The grant requires deletion after a run, so
  `cleanup_remote`'s 300 s `rm -rf` likely did not finish. Not touched by this story.
- The grant asks for a start/end notice in the coordination repo for each run. Not posted for this run, because
  posting needs `git pull --rebase` there, outside this brief. Coordinator: post it, or rule that one-off rows need
  none.

## Next step
Check shiki r6–r9 in `~/logs/jobs.tsv` (rc 0 and a `long-sweep: ... ok` line each). Any mismatch is an assert with
(f, mode, bits): send it to the owner as a finding. Then land; the next weekly run lists 66 rows (58 − 1 + 9).
