# CLOCK-CPU-SHARE-WAIT: the plants clock measures run-queue wait; its load tests judge only what they can

Branch `task/clock-cpu-share-wait`; head: see handoff/reports/CLOCK-CPU-SHARE-WAIT.json.

## What changed (D-X.275, amends D-X.238)

- `clock::run` returns `Run { end: Option<End>, source, wall, counted, waited, limit }`. `end: None` means the run
  was not judged: it reached the backstop before it was charged its limit. Only "could not run or end it" is still
  an error. `Run::judged()` gives the end or the not-judged message, which now includes the measured wait. The
  plants executor (`exec::run_logged`) calls it, so step verdicts are unchanged.
- For both sources the runner adds up the run's threads' `schedstat` run delay, with the D-X.238 carry. The threads
  come from the run's cgroup (`cgroup.threads`) or, without one, from its process group. `wall` is the measured
  window, up to the last sample.
- Tests: `until_judged` reruns a not-judged attempt at most 3 times (`RERUNS`). When none is judged, the failure
  lists each attempt's measured wait. `charged_its_share(n)` checks every attempt, judged or not:
  `n x counted + waited = n x wall` within a tenth of `n x wall`. The many-process test uses it on its spinning hang
  (n = 4), and the backstop test on its single spinner (n = 1). The starved-run tests use `until_judged`.

## Proof

- On idle mei: the equation is 0.1 % off with the process-group source and 1.1 % off with the cgroup source. The
  cgroup charge comes from `cpu.pressure` and is checked against schedstat, which is an independent reading.
- Plants (`clock-cpu-share-wait-plants`, handoff/CLOCK-CPU-SHARE-WAIT-plants.txt): 4 of 4 caught.
  - waits-unbounded and pressure-ignored break the charge, one plant per source.
  - wait-not-summed breaks the wait measurement.
  - not-judged-as-limit reports a not-judged run as ended at its limit.
- Gate `clock-cpu-share-wait-gate`: direct tier, 1009 passed, 0 failed.
- Under load, `clock-cpu-share-wait-repeat-loaded2`: 20 nextest stress iterations of the 9 clock tests. The job puts
  5 extra spinners on each of the 4 CPUs the tests pin, so the spinning-hang workers get a seventh of a CPU and run
  for 7.0 s to reach a 1 s limit. Result: 20/20 iterations passed, 0 not judged, 0 reruns. The four-process
  starved runs took 12.1-12.3 s and exited 0, and the spinning hangs were ended at their limit in 7.0 s.

## Superseded

- `clock-cpu-share-wait-repeat` passed 20/20, but its load (`-load`, `-load2`) ran in other jobs. Each job gets its
  own CPU slice, so that load sat on CPUs 8-11 and 12-15 and the spinning hang took 2.0-2.5 s: no extra load on the
  test's CPUs. To load a test's pinned CPUs, start the load inside the same job (`loaded-repeat.sh`).
- `-try1` failed to compile (a missed caller in plants/tests.rs). `-repeat-loaded` was refused because the script was
  not installed.

## Limits

- If something holds the pinned CPUs at a tenth of a CPU or less for the whole 4 x 10 s, the spinning hang still
  cannot be judged and the test fails with the measured waits. That is by design: a not-judged run is never a pass,
  and the backstop is not raised.

## Flake entry

The `ci_known_flakes` entry for this test moved from PLANTS-CLOCK-CPU-SHARE to CLOCK-CPU-SHARE-WAIT, so it expires
when this story lands. PLANTS-CLOCK-CPU-SHARE is closed (see the report json for the exact ops commands).

## Next step

None if the report's jobs are green.
