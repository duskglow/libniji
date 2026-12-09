# GATE-VARIANT-BUILD-OVERLAP: handoff (leg 1 → leg 2)

Branch `task/gate-variant-build-overlap`, head: the WIP commit "build the train's variant builds ahead" plus this note.
Role: mei:~/w/s1 (sync with `tools/sync_role.sh` first). Base: origin/next b96f7af2d.

## Step 1 (measure first): done from logs, estimate, decision GO
CI gate logs on mei (`~/logs/ci-gate-*.affected.log`) carry per-test durations in completion order but **no start
times**, so the idle window was rebuilt by simulation: `handoff/gate-variant-build-overlap/sim.py <affected.log>...`
(nextest.toml priorities, privileged group, threads-required 4; **24 test threads**, not 48: the CI slot is 12 CPUs).
The simulation overshoots the real `Summary` wall by 7–18 % (order approximation), so these are estimates:

| train (heavy = test-sets >100 s) | Summary | simulated | <8 tests running | idle thread-s in it |
|---|---|---|---|---|
| b96f7af2d heavy | 593 | 687 | 130 s | 2669 |
| 419a9314d heavy | 534 | 572 | 155 s | 3186 |
| d44b986fb heavy | 599 | 668 | 125 s | 2566 |
| 2b5f57a69 heavy | 534 | 631 | 129 s | 2652 |
| acbb9cfdc light | 487 | 556 | 139 s | 2833 |
| f67e895ae light | 489 | 528 | 136 s | 2832 |

Heavy step times on the same trains (s): test-sets 126/144/146/133, native-setup 60/72/69/67, native-examples
69/91/82/82, interposed 83/81/143/70; light: test-sets 64/70, setup 0.4/0.6, examples 0.5/0.6. Overlappable build ≈
test-sets (−65 s run) + setup + examples + interposed (−48 s run) ≈ 250 s; tail ≈ 130 s median → estimated saving
≈ 125–190 s per heavy train (≥60 s rule met as an estimate, not a measurement). Interaction: NEXTEST-TAIL-SHARD
(prio 80) shortens that tail and so this gain; the native ld (own target dir) gains regardless.

## The change (WIP commit, NOT yet compiled)
* `nextest::run_hooked` / `run_adding_hooked`: call `on_start` once at nextest's `Starting N tests across` line
  (`run_started`): its build has ended, cargo's target lock is free.
* `xtask/src/overlap.rs`: `Prebuild` thread reniced to 19 (`renice` on its tid, children inherit; no renice → builds
  nothing ahead): the native ld cargo build (`so::native_ld_cargo`, target/product/ld-native, beside the chain) and a
  serial chain in target/: each `coverage::RUNS` command + `--no-run`, interposed `cargo test --no-run <sel>
  --features INTERPOSED_FEATURES`, native-examples clippy and `test --no-run` per feature. Log
  `target/niji-prebuild.log`; Drop kills process groups and reaps; `finish()` prints one line before `symgap`.
* `coverage::run_each` (testable `run_all`); `main.rs` wires `Prebuild` into `test_steps`; `workspace_tests` takes
  `on_start`.
* Three unit tests in overlap.rs (same args + `--no-run`; failing set fails its step; start-line detection).

## Exact next step
1. `cargo check -p xtask` / `cargo xtask clippy` on mei; fix compile errors (likely: `Run` field visibility, the
   closure borrow of `ahead` across `workspace_tests` → drop `start` before `ahead.finish()`, `Profile` Copy).
2. Plants file (`handoff/GATE-VARIANT-BUILD-OVERLAP-plants.txt`), via `cargo xtask plants`: (a) coverage.rs
   `if !ok {` → `if false {` caught by `a_test_set_that_fails_fails_its_step`; (b) overlap.rs drop `c.arg("--no-run");`
   → wrong-args caught by `each_test_set_is_built_ahead_with_its_own_arguments` (and a features plant: `r.args()` with
   `--features` removed); (c) nextest.rs `run_started` → `true` caught by the start-line test.
3. `cargo xtask static` (audit_modules_are_leaves / tool-module rules may object to overlap.rs naming coverage; if
   so, move `plan` into main.rs), D-row in plan/07-decisions, direct gate (`affected --run`; if FULL, precheck +
   xtask tests). No FULL gate (owner 11-19): the after numbers come from CI trains once landed (3 heavy, 3 light,
   per-step; light must not be slower; compare `N tests run` lines).
