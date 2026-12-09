# GATE-VARIANT-BUILD-OVERLAP: handoff (leg 3, hand-back)

Branch `task/gate-variant-build-overlap`, role mei:~/w/s1, base origin/next b96f7af2d. Decision: D-X.208
(`records/decisions/D-X/D-X.208.toml`; the register `plan/07-decisions/x-implementation-decisions.md` is the train's
and is not touched).

## Done (do not redo)
* Step 1, measure first, from CI logs (leg 1): idle window (<8 tests running) 125-155 s on heavy trains, rebuilt
  by simulation (`handoff/gate-variant-build-overlap/sim.py`, overshoots the real run by 7-18 %): an estimate.
  Overlappable heavy-train build ≈ 250 s; estimated saving 125-190 s per heavy train (rule ≥60 s met as an estimate).
* The change: `xtask/src/overlap.rs` (`Prebuild`: nice 19 thread from nextest's `Starting N tests across` line;
  serial chain in target/ of each test set's args + `--no-run`, interposed `--no-run` with INTERPOSED_FEATURES,
  native-examples `crate_steps` (shared with the step); the native ld cargo build beside it in its own target dir;
  every build `-j` half the CPUs; drop kills only unreaped children's process groups), wired in `main.rs`
  `test_steps`; `nextest::run_hooked`; `coverage::run_each`; `so::native_ld_cargo`.
* Unit tests `overlap::tests` (3). Plants (`handoff/GATE-VARIANT-BUILD-OVERLAP-plants.txt`): 4 of 4 CAUGHT
  (job `gate-variant-build-overlap-plants`, mei).
* `cargo test -p xtask`: job `gate-variant-build-overlap-xtask` had 757 + 3 + 3 passing and one failure,
  `deb_loader_prefix_built_loader_passes`, which needs `target/niji/ld-linux-x86-64.so.2` (nothing had run
  `cargo xtask so` in the role). Rerun with `cargo xtask so && cargo test -p xtask`: `gate-variant-build-overlap-xtask-3`: green. Precheck GREEN on 765234ed7.
* `affected` says FULL (xtask): that is the train's job; ran precheck + `cargo test -p xtask` instead (no FULL gate, owner 11-19).

## Open
* The gain is unmeasured: after landing, compare 3 heavy and 3 light CI trains per step (test-sets, tests-native-setup,
  tests-interposed-*, native-examples, total) against the medians in D-X.208. Light trains must not be slower, and each
  set's `N tests run` lines must match. Revert (§11) if a heavy train is not faster or a light one is slower.
* Interaction: NEXTEST-TAIL-SHARD shortens the tail this fills.

## Next step
After landing: the CI comparison above (3 heavy, 3 light trains).
