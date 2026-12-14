# CLOCK-SHARE-UNDER-LOAD: the plants clock tests judge the spinning hang under the load that caused its flake

Branch `task/clock-share-under-load`, stacked on `task/clock-cpu-share-wait`. Code head 0b65d0d51; the later commits
change only handoff/.

## What changed (D-X.278, amends D-X.275)

- The runner takes the backstop as a parameter (`run_until`). `clock::run` keeps `BACKSTOP` = 10 for plants steps.
  `Run` carries the backstop it used, and the not-judged message names it.
- The tests' runs that may be rerun while not judged (`until_judged`: the starved run, and both parts of the
  many-process test) use `LOADED_BACKSTOP` = 40. They are judged down to a fortieth of a CPU, four times below the
  recorded load (a tenth). A not-judged attempt is still never a pass. The test of the plants backstop itself still
  uses `BACKSTOP`.
- `charged_its_share` used to allow a tenth of `n x wall`. It now allows `(n + 1)` polls plus a tenth of
  `n x counted`. Under the recorded load, a tenth of `n x wall` was larger than the whole charge (5.6 s against 4 s),
  so a run charged nothing passed the share check. The first plants run showed this: the zero-charge plant failed only
  as "not judged" (WARN-NO-MSG, plants-1).

## Proof (mei, role s1, 12 extra spinners on each of the 4 CPUs the tests pin; worker share a fourteenth)

- Gate `clock-share-under-load-gate2` (direct tier): 1009 passed, 0 failed.
- Plants `clock-share-under-load-plants2`, run under that load: 3 of 3 caught (handoff/CLOCK-SHARE-UNDER-LOAD-plants.txt).
  - `charge-waits-unbounded` (charge zero) and `charge-halved` are caught by the share check. The halved charge was
    4.07 s off with 1.40 s allowed; the old bound (11.3 s) would have passed it.
  - `backstop-not-raised` (tests back on `BACKSTOP`) is caught as "not judged in 4 runs". This shows the old
    threshold cannot judge the hang at this load.
- Measured error of the share equation at this load (repeat jobs, `--no-capture`): four processes 0.07 s (process
  group) and 0.15 s (cgroup), allowed 1.40 s; one spinner at a fifty-second of a CPU 0.000 s (process group) and
  0.15 s (cgroup), allowed 0.42 s.
- Repeat `clock-share-under-load-repeat2`: 20 nextest stress iterations of the 9 clock tests, 20/20 passed, no attempt
  left unjudged and no rerun. Every spinning-hang attempt (40) ended at its limit in 14.0-14.3 s. The many-process
  test took 74-139 s per iteration (nextest time, including waits for the shared CPU lock); the whole job took
  2861 s. On an idle host its wall time is unchanged: the backstop matters only when it is reached.

## Flake entry

The `ci_known_flakes` entry for `a_run_of_many_processes_is_charged_its_cpu_share_under_load` is owned by this story
(context page), and ops drops an entry once its story lands. No ops command was run.

## Not to redo

- A load started in another jobrun job does not reach the test's CPUs. Start the load inside the same job
  (`loaded-repeat.sh` / `loaded-plants.sh`, job scripts in the story's work directory on mei).
- Passing tests' output is captured, so a plants baseline log holds no Run lines. Use the repeat job (`--no-capture`).

## Next step

None if the report's jobs are green.
