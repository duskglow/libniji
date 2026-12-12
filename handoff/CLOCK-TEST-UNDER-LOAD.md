# CLOCK-TEST-UNDER-LOAD: handoff

Branch `task/clock-test-under-load`; head: see the report json (the commit after 0bc01cadb that adds this note).

## What failed and why

`plants::clock::tests::a_run_of_many_processes_is_charged_its_cpu_share_under_load` failed because of how the test
was set up, not because of the clock. The clock's load tests pin spinners to the first CPUs: the backstop test puts
39 on CPU 0, the starved test 19 and the spinning-hang test 16. They were kept apart by a `static` mutex, but nextest
runs each test in its own process, so the mutex did nothing. Other runs of the same tests on the host (other gates,
CI) also pin to the same CPUs.

Repro on the unchanged head (shiki, load 18 at the start, 75 at the end; job `clock-test-under-load-repro-base`,
nextest `--stress-count 20` over the five load tests): **0 of 20** passed. In every failure the run was ended
unjudged at its 30 s backstop, charged 1 to 2 s of its 3 s limit (the bound). Its worker on CPU 0 shared that CPU with
the backstop test's spinners, so it never got its 1.5 s of CPU. The clock charged what the run got, so it is not
changed (D-X.238 stands).

## Decisions in force

D-X.245: each load test holds an exclusive `flock` of `/var/tmp/niji-plants-clock-cpus.lock` while its load runs.
The file is in `/var/tmp` because `~/bin/gate` gives each gate a private `/tmp`. If another user made the file, it is
opened read-only. `the_cpus_loaded_by_one_test_process_are_held_from_every_other` checks with `flock(1)`, on a lock
file of its own, that another process cannot take the lock.

## Proof (final head)

- Repeats: `clock-test-under-load-repeat-2` (plain) and `clock-test-under-load-repeat-gated-2` (inside `~/bin/gate`,
  private `/tmp`), started together so that they contend for the lock as two gates on one host would. Each runs 20
  nextest iterations of the five load tests.
  Result: **20/20 and 20/20**, rc 0, at load 25 to 63 on 26 CPUs. Both logs show tests waiting for the other
  run's lock, across the private `/tmp`. The many-process test over 60 measured runs (two sources in the plain run;
  the gated run logged one per iteration, cause not checked): the starved run was charged 1.57 to 2.59 s of its 3 s
  limit in 4.6 to 16.6 s of wall time and exited 0. The spinning hang was ended at its 1 s limit in 2.0 to 5.0 s.
- Gate `clock-test-under-load-gate-2`: direct tier, 913 passed, 0 failed.
- Plants (handoff/CLOCK-TEST-UNDER-LOAD-plants.txt): `all-stalled-cap` (the per-thread charge reverted to the old
  cap) and `cpu-lock-not-taken`: 2 of 2 caught (`clock-test-under-load-plants-2`).
- No idle run: shiki was loaded throughout (load 18 to 75), and no idle host was in the role.

## Not to redo

- The first attempt at the lock test held the shared lock. The plant survived because a concurrent repeat run held
  the lock. Fixed in 0bc01cadb.

## Open

- Other test files use `static ... Mutex<()>` to keep tests apart. Most of them guard process-global state (env,
  cwd), which is fine under nextest. `xtask/src/bench.rs` `RUN_LOCK` may guard a host resource; not checked.

## Next step

None if the jobs are green; otherwise read the failing job's log.
