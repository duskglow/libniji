# PLANTS-CLOCK-MT: the plants clock charges a starved multi-threaded run for its CPU share

Branch `task/plants-clock-mt`, from origin/next 949081c67. Decision D-X.238 (amends D-X.232). Plants:
handoff/PLANTS-CLOCK-MT-plants.txt (9 plants).

## Measurement (shiki, Haswell-EP, 26 CPUs; `cargo test -p xtask --bins -- plants::clock --nocapture`)
Workload: 4 processes, each pinned to its own CPU with 2 spinners on that CPU, each needing 1.5 s of CPU (so about
1.5 s of runnable time at full speed); 3 s limit.

| clock | source | wall s | charged s | end |
|---|---|---|---|---|
| old (D-X.232) | process group (schedstat, cap wall - summed run) | 3.29 | 3.09 | Limit (false timeout) |
| old (D-X.232) | cgroup (`cpu.pressure` full) | 6.26 | 1.60 | Exited(0) |
| new, no carry | process group | 4.60 | 1.66 | Exited(0) |
| new, no carry | cgroup | 6.02 | 1.71 | Exited(0) |
| new (final) | process group | 12.88 | 1.97 | Exited(0) (host also busy with other work) |
| new (final) | cgroup | 10.08 | 1.98 | Exited(0) |

Single process needing 0.5 s beside 19 spinners: old process group 1.0 s charged in 10.0 s; final 0.63 s in 11.3 s;
cgroup 0.66 s in 10.2 s. Four spinning processes each beside one spinner (hang): charged 1.0 s, ended at the 1 s
limit in 4.8 s (process group) and 4.1 s (cgroup).

Reading: the review was right about the process-group source and wrong about the cgroup one. `cpu.pressure` "full" is
combined per CPU by the kernel (on each CPU, every task of the run there waiting), so it charged the multi-process run
its CPU share. The coordinator approved keeping it (#10860).

## Decisions in force
- Cgroup source unchanged. Process-group source: per poll `charge(wall, ran, waited, cpus)` =
  `wall - min(waited, wall x (1 - ran / min(ran + waited, cpus x wall)))`, cpus = popcount of the union of the
  group's processes' `Cpus_allowed`. Per thread, booked run delay over (wall - its run) is carried to the next poll
  (`poll`), because run delay is booked when a wait ends. Without the carry, a single spinner with 1/40 of its CPU
  was charged about 1/7 of wall time.
- `clock::End` is `Exited(rc) | Limit`; the backstop and a run still alive 10 s after KILL are `Err` from
  `clock::run`. plants.rs passes `End` through (no rc 124); `past_limit()` is the one wording for the timeout verdict
  and catcher; a step ended at its limit prints wall and lost time.

## Shared core with TEST-TIME-BOUNDS (not landed when this was written)
task/test-time-bounds moves the old process-group method into `crates/spectest/src/elapsed.rs` (`Waits::sample`,
`group_tasks`, `full_total`, `schedstat`) and makes clock.rs use it. Whichever of the two lands second does this:
move `charge` and `poll` (pure functions, xtask/src/plants/clock.rs) into `spectest::elapsed`. `Waits::sample`
there then keeps a per-thread carry (run, delay, carried) and returns `charge(...)` with `cpus` read from the
followed threads' affinity. clock.rs's process-group arm calls it. Its `Span` "not too late" bound should use the
same charge: its current cap (wall - summed run) has the same multi-thread flaw for spans that follow two or more
threads (TTB's server-thread spans).

## Not done / open
- KILL bound path (run alive 10 s after KILL) has no test or plant: reaching it needs a task in uninterruptible
  sleep.
- Review notes not taken (not in this brief): the stale `plants-run-*` cgroup sweep after a SIGKILLed xtask; the
  backstop of 10 x 3600 s for `--prepare-timeout`; the process-group scan reads every `/proc/<pid>/stat` each poll.
- The multi-process tests need 4 CPUs (they skip and print why on fewer) and `taskset`.

## Not to redo
- Do not switch the cgroup source to the per-thread charge: "full" measured right and sees short-lived processes.
- Do not drop the carry or the cpus cap (plants carry-dropped, demand-uncapped, affinity-ignored).
