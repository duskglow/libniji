# STEP-TIMEOUT-GRANDCHILD (handoff)

Branch `task/step-timeout-grandchild`; head: see the report JSON (`handoff/reports/STEP-TIMEOUT-GRANDCHILD.json`).

## What changed
- `xtask/src/plants/clock.rs`: `end_group(pgid)` now returns only once no live process of the group remains. It reads
  the members from `/proc` (`alive_in_group`, zombies count as ended), sends TERM, then KILL after 300 ms, re-sent at
  every 20 ms poll. It returns `Err` naming the survivors 10 s after KILL, and `run` passes that error on. It used to
  send KILL only if the TERM `kill(1)` reported success, and never checked the result.
- `xtask/src/plants/tests.rs`: `a_timed_out_step_leaves_no_process_of_its_group` checks at once (the 5 s wall-clock poll
  is gone). It runs the step twice: through `run_logged` (a cgroup where the host gives one) and through
  `clock::run` with `Source::ProcessGroup`, the gate's only path. On failure it prints the survivor's State/PPid/signal
  masks, its stat line and its cgroup. The first version used `run_logged` alone: on keke outside the gate, cgroup.kill
  covered for a disabled group walk (plant `no-group-walk` SURVIVED in `step-timeout-grandchild-plants`).
- Decision D-X.261. Plants file: `handoff/STEP-TIMEOUT-GRANDCHILD-plants.txt` (KILL disabled; group walk disabled).

## Cause (what is known)
- The failing gate (keke, one log: `headers-alias-kernel-spelling-gate.log`, 17:17Z) runs under `~/bin/gate`: a
  root-owned systemd scope, so `Cgroup::make` fails and the process-group path is the only cleanup.
- Not reproduced on the old code: 0/200 single-test runs under 120 spinners (load ~100), 0/40 runs of the plants
  module (4 in parallel) inside `~/bin/gate`. A full-suite repro (3 parallel full xtask unit suites) was stopped
  after 11 min (too slow for the budget).
- Old code had two ways to leave the grandchild: KILL depended on the TERM `kill(1)` spawn reporting success, with no
  check afterwards; and the test gave the kill 5 s of wall time. The new code closes the first and turns the second
  into a condition inside the code under test. If it recurs, the run now fails with the survivor's pid, and the
  test prints its state, which names the cause.

## Not to redo
- Pure CPU load does not trigger it (above). The full xtask suite run standalone takes over 30 min per round.

## Open
- INFORMATIONAL: in the plants-module repro, 2 of 40 runs had one other plants test fail (not this one). The logs
  were in the gate's private /tmp, so which test is not known. The later repro writes its logs to `~/work/<story>/out-*`.

## Next step
- None if `step-timeout-grandchild-gate-2`, `-plants-2` and `-load200-2` (200 runs, 120 spinners, in the gate) are green.
