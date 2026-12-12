# PLANTS-CLOCK-CPU-SHARE: the CPU-loading clock tests get a gate step no CPU-loading step overlaps

Branch `task/plants-clock-cpu-share` (base next a9905c0ed). Role keke:~/w/n4. Decision D-X.265 (reserved, record
written: `records/decisions/D-X/D-X.265.toml`, amends D-X.257).

## Decisions in force

- Each bounded-run step declares `CpuUse` (`Loads` default, `Light`, `Quiet`). A `Quiet` step starts only when every
  running step is `Light`; only `Light` steps start beside it (`may_start`, `Busy` in xtask/src/affected/run.rs).
- `xtask_steps` builds the whole-suite xtask steps (with or without products). The unit tests that call the clock's
  CPU lock (`own_the_cpus()`, found by `cpu_unit_tests` via `unit_tests_where`, the scan `product_unit_tests_at` now
  shares) are skipped in the main step and run in "xtask tests that load pinned CPUs" (`Quiet`). The main step is
  `Light`, because the clock tests ran inside it in every gate before. A test that both reads products and loads CPUs runs
  once, in the products units step.
- Why not a cross-process lock: the gate is pinned to its slot's CPUs, so the contention is the run's own steps. A host
  lock would also wait for other roles' builds, and it could starve.
- `mutant_tests` (plants' xtask args) is unchanged: plants still run the clock tests in their one command, as before.
- Not covered: the narrowed xtask path (XTASK-RECORD-READERS, `sel.xtask_narrowed()`) still runs any selected clock
  test without the quiet rule (INFORMATIONAL).

## Evidence so far

- `plants-clock-cpu-share-unit` (keke): clippy -p xtask --all-targets -D warnings clean; `affected:: plants::clock`
  155 passed (head 8120d9844; 8b932d18d only extends the split test's fixture and adds the plants file).
- `plants-clock-cpu-share-repro` (killed, superseded): its `cargo test` waited on cargo's build lock held by
  `xtask so`, so the test hardly overlapped the build (3 of 3 passed; walls 6-10 s against about 4.5 s expected).
- `plants-clock-cpu-share-pair` (keke, started 23:35Z, queued for a slot): `~/work/PLANTS-CLOCK-CPU-SHARE/pair.sh 50`.
  Phase A runs the share test from its built binary, over and over, beside `cargo xtask so` after touching core and
  kernel: this is the reproduction. Phase B runs it 50 times beside the looped light xtask unit tests (quiet tests skipped),
  the only load the fix still lets overlap it. Last line: `RESULT phase A ...: x of n failed; phase B ...: y of 50
  failed`. Exit 0 iff A > 0 and B == 0.

## Exact next step

1. `ssh keke '~/bin/jobwait plants-clock-cpu-share-pair'` until it ends; read the RESULT line. If phase A shows 0
   failures, the reproduction did not trigger at this host's load: report the walls and charged values, and note that
   the gate's known-red was 1 in 106. Do not loop forever.
2. Sync: `bash ~/src/liella-ops/tools/sync_role.sh --story PLANTS-CLOCK-CPU-SHARE --base origin/next
   /home/claude/w/PLANTS-CLOCK-CPU-SHARE keke n4` (rc 4 = busy).
3. Start both, detached:
   gate `plants-clock-cpu-share-gate` (developer-flow §2 command) and plants
   `plants-clock-cpu-share-plants` with `cargo xtask plants handoff/PLANTS-CLOCK-CPU-SHARE-plants.txt --dir
   /dev/shm/claude/PLANTS-CLOCK-CPU-SHARE/plants-1 --timeout 600` (9 plants; each site checked unique).
4. Gate timeline: compare the step times in `~/w/n4/target/affected.log` (and the `affected-steps` logs) with a
   recent xtask-touching gate (memstream-freading-gate-6). The new step "xtask tests that load pinned CPUs" must not
   lengthen the wall time. Report its start, end and length.
5. Report `handoff/reports/PLANTS-CLOCK-CPU-SHARE.json`; `ops handback-check PLANTS-CLOCK-CPU-SHARE --head <sha> --jobs
   "plants-clock-cpu-share-gate, plants-clock-cpu-share-plants"`. JOBS: gate, plants (and the pair job as evidence).

Do not redo: the design choice, the scheduler change, or the tests (green).
