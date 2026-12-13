# GATE-CI-OVERLAP: the CI gate's FULL run starts each step once what it needs has ended

Branch `task/gate-ci-overlap`, head: see the report (`handoff/reports/GATE-CI-OVERLAP.json`). Decision: D-X.260.

## What changed

- `cargo xtask test`'s steps are named once (`GATE_STEPS` in `xtask/src/main.rs`) and run one at a time by name
  (`gate_step`; hidden command `cargo xtask test-step <name>`). `cargo xtask test` alone still runs them serially, with
  the same stop rule (`run_serial`: a red first pass still runs its doctests, then stops; any other red stops at once).
- The escalated FULL run (`affected --tier full --run`, i.e. the CI gate) no longer runs clippy, then `cargo xtask
  test`, then the validation self-tests, one after another. `full_plan` (`xtask/src/affected/run.rs`) hands every step
  to the existing bounded runner `run_steps`, up to `step_slots` at a time (2 on the 12-thread CI pin). There is no
  second scheduler. Dependencies:
  - products ‖ workspace test build (`cargo test --workspace --no-run`; new step `test/tests-build`) ‖ clippy ‖
    validation self-tests ‖ status: these need nothing but the cheap steps when the run has them (`cheap`);
    a red cheap step leaves them not run
  - pass 1 (`tests-nextest`) needs products and the test build; the native pass needs the same two;
  - doc, test-sets, interposed, conformance, native-examples, rust-dylib, symgap (and long-sweeps on nightly) need
    products only.
- With more than one slot, only the steps that run no test (clippy, status, the validation self-tests:
  `LOW_PRIORITY_STEPS`) run at `nice -n 19` (leg 3; before, every step off the critical path did). Every step runs `own_image()` (`/proc/<pid>/exe` of the xtask process), directly or as nice's
  program: `/proc/self/exe` under nice is nice itself (rc 127; review CR-GATE-CI-OVERLAP-R1, fixed in
  GATE-CI-OVERLAP-2). Those steps use the CPUs pass 1 leaves idle, and no step's test threads are cut
  (`share_test_threads` is not applied, because it would halve pass 1's threads for its whole run).
- `RunStep::needs_ok`: a step whose needed step failed is not run. It gets a `== <label>` log section and a
  `not run` console line, and no FAIL line (the red belongs to the other step). Before, `run_steps` started a step
  once its needs had *ended*.
- The clippy step's whole output is still written to `target/clippy.log` (`log_section`).

## Nothing lost (bars)

- **Check set.** The reference CI gate `ci-gate-458f0910e-1797093389` (mei, the current next) ran these steps:
  `clippy-workspace`, the 7 validation scripts, and under `test/`: products, tests-nextest, tests-doc,
  tests-native-{setup,copies,unchanged-scan,nextest}, test-sets, tests-interposed-{niji,niji-boundary,doc},
  conformance, native-examples, rust-dylib, symgap, status. The plan runs exactly these steps through the same
  functions with the same arguments, plus `test/tests-build`, which is a build, not a check. A unit test checks this
  (`the_full_plan_runs_every_gate_step_once_after_what_it_needs`: plan = GATE_STEPS ∪ PLAN_STEPS ∪ validation, each
  once). The log-level diff (test names of pass 1, native and interposed, before vs. after) is **owed by the first CI
  train with this change**: no FULL gate in an agent story (coordinator, #11797).
- **Plants:** 7 of 7 caught (`handoff/GATE-CI-OVERLAP-plants.txt`). The earlier FULL-gate plants are not rerun. Their
  steps run the same commands, so what they caught is still caught, unless the not-run rule now skips a step after a
  red products build (before, such a red stopped the gate anyway).
- **Exit code and attribution.** A red step still makes the gate red (`ok &= o == Outcome::Ok`, then `affected:
  FAILED`, exit 1). The console FAIL line and `STEP FAILED:` now name the step (`cargo xtask test-step tests`,
  `clippy --workspace`, ...) instead of `cargo xtask test --cheap-steps-done`. The test lines, the `summary`
  (`suites:`, the failing tests) and `step:`/`step-summary:` names are unchanged, plus `test/tests-build`. ops
  attribution parses the same forms (`attribution.py` `_LINE_FORMS`, `ci.py` FAIL_RE / STEP_ONLY_RE). Neither label
  carries a path, so the heuristic has the same basis.

## Test build beside products (brief item 2)

The products' cargo builds use target directories of their own (`so.rs`, `--target-dir`), so the workspace test build
does not wait for them. **Measured** (keke, 4-thread pin, job `gate-ci-overlap-lockprobe`, script in the scratch dir):
`cargo xtask test-step products` (a real build: so/total 579 s, early-data 546 s) and `test-step tests-build` (niji,
niji-boundary and niji-products cleaned first: 499 s) started together. Both rc 0, and cargo printed **0** `Blocking
waiting for file lock` lines in either. They compete only for CPU.

## Expected saving (estimates, not measured)

From the critical-path model in GATE-HALF-CRITICAL-PATH 3/4b:
- **12 threads:** the new critical path is prechecks 14 + products ~235 (the test build, clippy and validation, 214 s,
  beside it) + pass 1 824. The side chain (443 s) runs niced in pass 1's idle CPUs, and status comes last. That gives
  ~1075 s if the side steps fit into idle CPU, but the CPU floor is 15 719 / 12 = 1310 s. Expect ~1310-1450 s
  against 1732 s: **~5-7 min (16-24 %)**.
- **24 threads (after SLOTS-PIN-SPREAD / P5):** the serial shape is ~1150 s (P5 estimate). The overlap gives about
  14 + ~200 + ~560 ≈ 775-870 s (CPU floor 655 s): **~5 min more, ~50 % of today's 1732 s**.
- **Owed by CI:** the wall of the last 3 green CI gates on next before this lands, and the first 3 after.

## Risks to watch on the first trains

- Memory: pass 1 and the native pass now overlap (agent peaks 8-17 GB each; CI gate limit 64G, plus the release
  sibling, 19 GB peak). Check `mem_peak` on the first trains.
- The native pass runs at the gate's priority beside pass 1 (leg 3), so the two share the CPUs equally; the side
  steps that run no test stay niced. No test asserts wall time; `slow-timeout` (30 min) is the bound.
- AFFECTED-ORDER (keke r2, `gate-affected-order-before`) edits `xtask/src/affected/run.rs` too: expect a merge
  conflict in `run_selection` / `run_steps`.

## Leg 2 (GATE-CI-OVERLAP-2, branch `task/gate-ci-overlap-2`): the review's blocking item

- **Fixed:** with more than one slot every niced step ran `nice -n 19 /proc/self/exe test-step <name>`, which execs
  nice itself (rc 127): every side step of a CI gate would have failed. `full_plan(exe, ...)` now takes the program;
  the gate passes `own_image()` = `/proc/<pid>/exe` of the xtask process (proc(5)). Why not `current_exe()` (the
  review's suggestion): that is a path in `target/debug`, which cargo may replace or briefly remove while it relinks;
  the `/proc/<pid>/exe` link names the running image for any child. The direct-tier products spawn uses the same helper.
- **Proof:** `the_full_plan_runs_every_gate_step_once_after_what_it_needs` now runs a niced (`status`) and a direct
  (`products`) planned step through `run_steps` with `/bin/echo` as the program and checks that each ran with its
  arguments. It also runs `nice -n 19 <own_image()> --list` (the test binary). Plants
  `handoff/GATE-CI-OVERLAP-2-plants.txt`: 3 of 3 caught. Putting `/proc/self/exe` back under nice gives
  `No such file or directory` from nice.
- **Review notes not done** (non-blocking; scope was the one blocking item): plan order puts niced clippy and
  validation ahead of pass 1 in slot order, and the niced cargo steps share the `target/debug` lock with pass 1's
  freshness build; `run_serial` hard-codes `tests`; `full_steps` builds a command vector of which only `CHEAP_DONE` is
  read; ops `ci.py` STEP_ONLY_RE's `xtask (test|affected): ` misses the new `xtask test-step: ` prefix (harmless
  today). The handoff text on the FAIL label (`test-step tests`) and on the `cheap` wait is corrected above.

## Leg 3 (GATE-CI-OVERLAP-3, branch `task/gate-ci-overlap-3`): trains 1295/1296 red, the steps' conditions

- **Cause:** the native pass ran niced, and six tests that set or read their own priority failed in pass 2 only
  (`s24_3_c_1`, `k_setpriority`, `sched_setattr_changes_policy_and_nice`, `sym_nice`, `sym_sched_setattr`,
  `sym_sched_getattr`; mei `ci-gate-413ad1259-1797117831.affected.log`). The train's xtask failure
  (`step_modules_reach_only_their_steps`: main.rs's `test_steps / cheap_step not found`) was the merge with next; the
  merged head already carries the updated test.
- **Conditions, each held (D-X.267):** priority (only `LOW_PRIORITY_STEPS` and the validation self-tests are niced;
  a plan test pins that set), and priority and cgroup again at run time (`cargo xtask test-step` and `cargo xtask
  test` compare `/proc/self` with the parent's nice, policy, real-time priority and cgroup and fail naming the
  difference; tested through `test_step` in a child under real `nice -n 19`; CPU affinity dropped in leg 4, below);
  cwd (root, as before)
  and environment (inherited; xtask sets no variable in process); inputs (the validation self-tests now wait for
  products: the loader proof reads `target/niji/ld-linux-x86-64.so.2`, which the products build rewrites); test
  groups (only pass 1 runs a grouped binary: the test-group test now checks `PASS2_PRODUCTS` and the interposed
  runs). **Not held, watched:** the same test functions run at once in pass 1 and in the native or interposed pass.
  The tests scanned use per-process names (mkstemp, pid, private IPC namespaces), and 1295/1296 had no such failure.
- **Why not drop nice entirely:** clippy (workspace compile) would then compete at equal priority with the products
  and test builds that start the critical path. The coordinator ruled (#12102): no FULL gate in the story; the gate
  wall both ways is owed to CI (the first CI gates after landing, against the last 3 before). The cheap measurement of
  the niced steps alone, direct vs niced, is in the report (`gate-ci-overlap-3-nicecost`).
- **Plants:** `handoff/GATE-CI-OVERLAP-3-plants.txt` (6).

## Leg 4 (GATE-CI-OVERLAP-4, branch `task/gate-ci-overlap-4`): affinity out of the run-time check

- **Ruling (CR-GATE-CI-OVERLAP-3-R2, coordinator at the round-2 cap):** CPU affinity is the lab's to change while a
  job runs (`slots-pin urgent`/`restore` re-pin a running CI job's tree one process at a time), so a step started
  during that walk would have failed with a message blaming the plan. `process_conditions` now returns nice,
  real-time priority, scheduling policy and cgroup only; the error text no longer names `taskset`. CPUs stay held by
  construction (the plan test: every step's program is the gate's image or `nice`). D-X.267 updated.
- **Test:** `a_step_that_runs_tests_refuses_conditions_other_than_its_gates` now also runs the `test-step` child
  under `taskset -c <one of its CPUs>` and expects it to pass the check. It skips that case, saying why, when the test
  may use only one CPU. The niced child is still refused.
- **Merged origin/next** (textually clean) before the change. Next's new `step_modules_reach_only_their_steps` (D-X.262)
  read the gate's steps from `test_steps` only (`t.time("<cmd>"` per line) and failed the first direct gate
  (`gate-ci-overlap-4-gate`): here the steps are `gate_step`'s match arms (`"<cmd>" => t.time(name, ..)`). It now
  reads `test_steps` and `gate_step` and accepts both forms; plant `gco4-leaf-in-other-step` (rust_dylib called
  from the symgap arm) is caught.
- **Not done** (ruling: this item only): the review's non-blocking notes (no test covers the `cargo xtask test`
  call at main.rs `test_steps`; the PID-namespace assumption of `/proc/<pid>`; the LOW_PRIORITY_STEPS doc on the
  loader proof; D-X.260 not pointing at D-X.267; plan order; story ids in comments).
- **Proof:** direct gate `gate-ci-overlap-4-gate2` green (10 suites, 994 tests; tier Direct, the xtask FULL lines
  are the train's); plants `handoff/GATE-CI-OVERLAP-4-plants.txt`, 5 of 5 caught (`gate-ci-overlap-4-plants2`).

## Next step

Land. Then read the first 3 CI gates' step summaries and walls, compare them with the last 3 green before, and diff
their test lists against `ci-gate-458f0910e-1797093389`.
