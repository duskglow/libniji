# PLANTS-TIMEOUT-PRESSURE: a plant is never counted CAUGHT because the host was busy

Branch `task/plants-timeout-pressure` (head: see the report). Decision D-X.232.

## Premise, checked on next (a1f8db999)
`run_logged` ran every plants command under `timeout(1)`, and a mutant command that came back with rc 124 was judged
`Verdict::Caught` ("caught by timeout"). A mutant starved of CPU on a busy host could therefore read as CAUGHT.

## What changed
- `xtask/src/plants/clock.rs` (new): runs one command. Every 200 ms the clock adds the wall time minus the time the run
  waited for a CPU. That wait comes from a child cgroup made for the run (`cpu.pressure` "full"), or, when no cgroup can
  be made (e.g. a root-owned session scope), from the process group's thread `schedstat` run delay, capped at the wall
  time the group did not run. This is the method of SLOTS-WATCHDOG-PRESSURE (ops branch, not merged yet). The command
  waits on a stdin gate until it has been moved into its cgroup, so its children start inside it. At the limit it gets
  TERM, then KILL 10 s later (as `timeout -k 10` did). Leftovers: group TERM/KILL, then `cgroup.kill` and rmdir.
- A wall-clock backstop at 10x the limit ends a run whose waits never let it reach the limit. That run is an error
  ("not judged ... rerun on a quieter host"), never a catch.
- `run_logged` uses the clock for every limit (`--timeout` and `--prepare-timeout`).
- New verdict `CAUGHT (timeout)` (exit 0, like CAUGHT), counted apart in the summary:
  `N plants: a CAUGHT, b CAUGHT (timeout), c SURVIVED, ...`. Docs: docs/plants.md.

## Proof
- Tests: `plants::clock::tests::*`, run under each source (the cgroup source is skipped, with a message, where no child
  cgroup can be made). A run needing 0.5 s of CPU, sharing its CPU with 19 spinners, ends normally (wall > its 5 s
  limit). A sleeping hang under that load and 4 spinning processes on one CPU are both ended at the limit.
  `plants::tests::a_plant_that_times_out_is_caught (extended)`.
- Plants: handoff/PLANTS-TIMEOUT-PRESSURE-plants.txt, 5 of 5 CAUGHT (keke plants-timeout-pressure-plants3); gate plants-timeout-pressure-gate3 green (844 tests).

## Open / not to redo
- Other wall-clock guards in the tree (nextest slow-timeout and so on) are not touched.
- D-X.232 is a record (records/decisions/D-X/D-X.232.toml); the generated view is restored to the merge base.
- PLANTS-TIMEOUT-PRESSURE-2 (branch `task/plants-timeout-pressure-2`): no code change; a fresh direct gate
  `plants-timeout-pressure-2-gate2` (keke, role synced with `--base origin/next`; against the parent branch it selects 0 tests) because the precheck read the inherited label `plants-timeout-pressure-gate3`
  as a plants job under the new story id (flag #10731). Plants proof stays `plants-timeout-pressure-plants3`.
- Next step: none beyond review and landing.
