# CR-POST-PLANTS-TIMEOUT-PRESSURE: after-the-fact code review of PLANTS-TIMEOUT-PRESSURE

Branch `task/cr-post-plants-timeout-pressure`. This is review only; no code changed. It reviews next's merge
d87f8641b of task/plants-timeout-pressure-2 (commits d0f48d3d8..be2639bbe), following
backlog/CODE-REVIEW-TEMPLATE.md in liella-ops.
The full record (verdict, summary, findings) is in `cr-post-plants-timeout-pressure-review.json`, next to this file.
`ops code-review record CR-POST-PLANTS-TIMEOUT-PRESSURE --file ...` refused it: "ops: no code review
CR-POST-PLANTS-TIMEOUT-PRESSURE". The command seems to take only reviews the dispatcher generated, so the record is
filed here for the coordinator instead.

## Verdict: CHANGES (1 blocking, 8 notes)

The design is sound for what it proves:
- the run starts held by a stdin gate until it is in its own cgroup;
- `cpu.pressure` "full", else a capped `schedstat` delay;
- a typed `End`, a hang still ended at the limit, and a backstop that reports an error instead of a catch.

The plants are meaningful (5/5, each one breaks a distinct property).

**Blocking: docs/plants.md:9** (the same claim is in D-X.232.toml:8 and clock.rs:2-3). The docs say "a busy host
cannot turn a surviving plant into a timeout catch". That holds only for a run with one thread waiting.
- Cgroup source: "full" counts only the time when every non-idle task of the run is stalled at once (kernel PSI
  definition). N test threads that each share a CPU with other work are almost never all waiting together.
- Schedstat source (clock.rs:179): the wait is capped at wall minus the summed run time of all threads. Two threads
  each running half of a poll make that cap 0.

Multi-threaded commands therefore still count most of their starved time, and those are the usual plants commands
(cargo build/test). This comes from reading the code and the PSI definition; it was not measured. The tests
(clock.rs:266-285) cover one single-threaded run only.

**Notes** (non-blocking; details in the record):
1. plants.rs:73 is a stale comment: it still says timeout(1). `End::Limit` is turned back into rc 124, so a command
   that exits 124 by itself reads as CAUGHT (timeout) or as a build timeout.
2. The backstop path is untested and has no plant.
3. The grace loop (clock.rs:96) has no upper bound and spawns kill(1) every 50 ms.
4. The schedstat fallback scans all of /proc every 200 ms.
5. The clock is private to plants and duplicates the method of SLOTS-WATCHDOG-PRESSURE. It is a candidate for one
   shared primitive with the other wall-clock guards.
6. The backstop is 10x the limit for the prepare build: 10 h.
7. A SIGKILLed xtask leaves its plants-run-* cgroup and the processes in it behind.
8. The ONE_CPU mutex serializes only within the xtask test binary; flake risk is low.

## Follow-up brief (draft, for the coordinator to submit)

    # PLANTS-TIMEOUT-MULTITHREAD: the plants clock's claim holds for multi-threaded commands, or says where it does not

    Id: PLANTS-TIMEOUT-MULTITHREAD
    Kind: code
    Size: S
    Premise: The after-the-fact review CR-POST-PLANTS-TIMEOUT-PRESSURE (verdict CHANGES) found that
    docs/plants.md:9, D-X.232 and xtask/src/plants/clock.rs:2-3 claim a busy host cannot turn a surviving plant
    into a timeout catch. Both wait sources only pause the clock while every thread of the run waits ("full";
    the schedstat cap of wall minus summed run time). Multi-threaded commands (cargo build/test) therefore still
    count most of their starved time. Not yet measured.

    ## The change
    0. Measure first (decision rule stated before running): on shiki, with clock::run, compare a single-threaded
       and a 4-8-thread CPU-bound command that each need a fixed amount of CPU, alone and on a loaded set of
       CPUs (taskset plus spinners). Record counted vs wall vs starved for both sources. If counted/wall for the
       multi-threaded run under load stays above ~0.8, the claim is false in practice: go to step 1. If not,
       record the numbers and only fix the wording where it overstates.
    1. Either (a) correct the claim in docs/plants.md, D-X.232 (a new record that supersedes it) and the clock.rs
       module doc, and label the multi-threaded gap; or (b) give multi-threaded runs a sound measure that still
       ends a spinning hang with more threads than CPUs at its limit. One option: count the run's progress as
       wall minus "some" scaled by its CPU share. Recommend (b) only if step 0 shows real false catches and the
       hang plants (no-cap, idle-as-wait) still CAUGHT.
    2. Tests: a multi-threaded starved run, under each source, with the expected outcome of the chosen option.
       Plants for any new code.
    3. In passing (same file, cheap): carry clock::End through run_logged instead of the in-band rc 124
       (plants.rs:73 comment rot, plants.rs:1033). Add a test and a plant for the backstop path (End::Backstop,
       the "not judged" error).
    Not in scope: sharing the clock with other wall-clock guards (a separate story if the coordinator wants it).
    JOBS: gate, plants.

## Not to redo
- The review itself; the findings are in the record next to this file.
- The 124-sentinel risk: no current plants file has a command that wraps timeout(1); only `--timeout N` run lines
  were found.

## Exact next step
The coordinator submits PLANTS-TIMEOUT-MULTITHREAD (above), and decides whether
`ops code-review record` should accept after-the-fact (planning) review stories.
