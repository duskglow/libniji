# SNAPVAL-TEST-ORPHAN: snapshot validation tests leave no process behind

Branch `task/snapval-test-orphan` (from next 611a2680a). Code commit d67162cc5; later commits are handoff files only.

## What changed

`tools/snapshot/test_validate.py`, `FirstFullRun.test_start_returns_while_the_job_runs`:

- The fake jobrun (`fake_jobrun(job)`) lives in its own dir `job/`. It writes its pid to `job/pid` (it leads its
  own process group, because the driver starts every job with `setsid`). It polls while `job/` exists, `job/go`
  is absent and fewer than 2400 polls have run. It runs the job only if `go` exists.
- The test removes `job/` itself (the race tearDown's rmtree used to win) and asserts the fake ends on its own
  within a 1200-poll budget ("leak: the fake jobrun outlived its directory"). The budget is a hang guard, not a
  timing assertion.
- `addCleanup(end_group, pid, script)` SIGKILLs the fake's process group however the test ends. It first checks
  in /proc that the pid is still the fake running this test's script and still leads its group.
- The other tests in tools/snapshot/ start no process: `FakeHosts` only records commands, and the kit scripts are
  only linted. This test was the only fake of that shape.

## Proof

- Plants (`handoff/plants/SNAPVAL-TEST-ORPHAN.plants`, results in `handoff/SNAPVAL-TEST-ORPHAN-plants.txt`):
  `unbounded-loop` (the old loop restored) and `no-dir-check` were both CAUGHT by the leak assertion. Afterwards
  no fake was left running on the build host.
- Direct gate: `cargo xtask affected --run` selected 0 test targets for this file (see the open question). So
  `cargo test -p xtask --test snapshot_validate` (the gate's runner of this suite) ran as its own job.

## Open questions

- `cargo xtask affected` does not map `tools/snapshot/*.py` to `xtask/tests/snapshot_validate.rs`, so a change to
  the suite or to the driver gates on nothing. This should be a follow-up in the affected map.
- Two old-style orphans were still running on the agent host when this run started. Both are `sh
  /tmp/snapval-*/jobrun.sh snap-t-a-1` processes whose tmp dirs are gone, 10 and 8 days old. This run did not kill
  them because they are not its own processes. They are listed in the report.

## Do not redo

Do not start the fake from the test with its own Popen. `v.tick` starts it through `Ssh(LOCAL)` with `setsid`,
which is what the test checks, so the test takes ownership through the pid file instead.

## Next step

Land. Optional follow-up: map tools/snapshot/ in the affected selector.
