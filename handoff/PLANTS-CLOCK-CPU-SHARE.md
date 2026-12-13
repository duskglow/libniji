# PLANTS-CLOCK-CPU-SHARE: premise not reproduced; the step rule on this branch does not land

Branch `task/plants-clock-cpu-share` (base next a9905c0ed). Role keke:~/w/n4. Verdict: DO NOT LAND (evidence only).
Challenge #12110 was accepted by the coordinator (00:26Z): not reproduced, and the cause is host load outside the run.

## What the branch holds (kept for the record, not to land)

8120d9844 / 8b932d18d: bounded-run steps declare `CpuUse` (`Loads`, `Light`, `Quiet`). The clock tests that call
`own_the_cpus()` run in a `Quiet` step that no `Loads` step overlaps (D-X.265, reserved, record written). Unit tests
green (`plants-clock-cpu-share-unit`, 155 passed, clippy clean). It is not worth its complexity: there was no
measured gain (below).

## Evidence (keke, 6-CPU slot, test binary xtask-c2b31d337bf7461a, test
`a_run_of_many_processes_is_charged_its_cpu_share_under_load`; backstop 10 s)

| job | load beside the test | runs | failed | spinning-hang wall mean / max |
|---|---|---|---|---|
| plants-clock-cpu-share-pair, phase A | `cargo xtask so` after touching core and kernel (6 jobs) | 56 | 0 | 2.33 / 3.38 s |
| plants-clock-cpu-share-pair2, A2 | the products build + the step's other xtask unit tests looped (3 threads), the gate's pre-fix overlap | 21 | 0 | about 3.0 / 3.14 s |
| plants-clock-cpu-share-pair, phase B | the light xtask unit tests only (what the fix still lets overlap) | 50 | 0 | 2.80 / 3.90 s |

Both pair jobs exit 1 by design ("a reproduction was expected"). They are evidence, not verification jobs.
The products build adds nothing measurable: phase B (no build) is slower than phase A. The failing gate
(mei s1, next-keeper-shift-12122140-gco2-gate, 22:52Z) logged "3 of the run's 8 CPUs free on the host"
(host loadavg about 45 of 48), so the workers waited behind host load from outside the run. Neither a step rule nor
an in-run lock can prevent that.

## Recommendation (for the follow-up story; the known-flake entry stays until it lands)

1. Make "not judged" decidable, not inferred. The runner says "the rest lost waiting for a CPU" without measuring it.
   It can measure it the way it already sums CPU per process: the run-queue wait of each process
   (`/proc/<pid>/schedstat` field 2; Documentation/scheduler/sched-stats.rst), or the run cgroup's `cpu.pressure`
   (PSI, Documentation/accounting/psi.rst) for the Cgroup source. It would then return a typed not-judged result
   `{counted, wall, waited}` instead of a String.
2. With that in place, the test asserts a property that holds at any host load: counted + waited is about
   workers x wall (every worker's time is either charged or spent waiting). A counting regression (one process
   charged instead of four, or none) breaks that identity whether or not the host is busy, so it is never hidden.
   When the run was not judged and the identity holds, the test reruns, at most 3 attempts. If every attempt is not
   judged it fails, and its message names the measured wait, so host starvation and a regression read differently.
   Not judged never becomes a pass, and the backstop stays.
3. Not recommended: reserving CPUs. Load from outside the run can only be kept off the CPUs with an exclusive cpuset
   partition, which needs root and would starve other roles. The step rule on this branch is also not recommended:
   it had no measured gain in 127 runs, and it adds a step kind.

## Not done
- Final-head check: `plants-clock-cpu-share-unit3` (keke; clippy -p xtask -D warnings, 155 passed). Superseded: `-unit2` (an earlier head, before the record named no host).
- Gate and plants on this branch were not run: it does not land, so they would have spent about an hour of host time
  for no decision.
- Not done here: the recommended runner and test change (the follow-up story).
