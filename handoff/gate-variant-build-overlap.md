# GATE-VARIANT-BUILD-OVERLAP: handoff (continued by GATE-VARIANT-BUILD-OVERLAP-2)

Branch `task/gate-variant-build-overlap-2` (on `task/gate-variant-build-overlap`, not merged with next), role
mei:~/w/s2. Decision: D-X.208 (`records/decisions/D-X/D-X.208.toml`; the register
`plan/07-decisions/x-implementation-decisions.md` belongs to the train and is not touched).

## Done (do not redo)
* Leg 1-3 (GATE-VARIANT-BUILD-OVERLAP): measured the idle window by simulation (`gate-variant-build-overlap/sim.py`);
  `xtask/src/overlap.rs` builds the later steps' variants ahead (nice 19, `-j` half the CPUs) beside the main nextest
  run; steps unchanged; 4 of 4 plants CAUGHT (`GATE-VARIANT-BUILD-OVERLAP-plants.txt`).
* Its CI red (train 6556fc0fb, instr `cbench_startup/startup_instr_c` 2259 > 2237) is not from this branch: the
  branch changes only `xtask/`, `records/` and `handoff/`; the one `so.rs` change splits the native pass's interpreter
  build (`build_native_ld`, called only by `pass2.rs`), which `bench` does not run. The train also carried
  startup code (`csys/src/adapter/runtime.c`, `crates/boundary/src/{heap,runtime}.rs`, `crates/ld/src/entry.rs`) from
  STATIC-MALLOC-INTERNAL-2, continued as STATIC-MALLOC-INTERNAL-3. The CI gate itself was green (rc 0).
* First heavy train with the prebuild measured from mei's CI logs (12-07..12-09; script was a one-off read of
  `~/logs/ci-gate-*.affected.log`): the four target steps 166 s against a heavy median of 366 s (n=24, range 234-439);
  test-sets 48 s (heavy 134, light 65); native setup 0.4 s (66); interposed 44 s (82); native-examples 74 s (81); main
  nextest 676 s (heavy 724, not slowed); native copies 14 s (7: the prebuild's tail overlapped it); wall 1484 s (heavy
  1724). Numbers are in D-X.208.
* native-examples barely shrank: only its clippy and unit-test builds ran ahead. Probe on the role (6-core slot, core and
  boundary touched; job `gate-variant-build-overlap-2-ne-probe`, rc 101 at its third stage, see below): today's
  prebuild then the step = 101.7 s, the step all fresh = 1.1 s, the examples' own dependencies < 5 s. So the step's
  release build of `secure_zero_codegen` (fat LTO) is its remaining cost. Commit 94da33ccc builds it ahead with the
  step's own command (`native_examples::SECURE_ZERO_BUILD`, shared); the arguments test covers it; plants
  `GATE-VARIANT-BUILD-OVERLAP-2-plants.txt`.
* Dead end: `cargo rustc --example native_static ... -- --emit=metadata` still links (and fails without libniji's link
  arguments). Do not prebuild the examples themselves that way; their dependencies cost under 5 s anyway.

## Open
* The release build's own time and the step's time with it ahead were not measured: the second probe sat behind the
  snapshot batch in mei's slot queue for over an hour and was dropped. The next heavy train shows it directly
  (native-examples should fall from about 75 s to a few seconds).
* The 3 heavy and 3 light CI comparison (per step: test-sets, tests-native-setup, tests-native-copies,
  tests-interposed-*, native-examples, tests-nextest, wall; each set's `N tests run` lines unchanged). Light trains
  must not be slower; revert (§11) if a heavy train is not faster.
* Interaction: NEXTEST-TAIL-SHARD shortens the tail this fills.

## Next step
After landing: the CI comparison above, from `~/logs/ci-gate-*.affected.log` on the CI host (a train ran the prebuild
when the log has a `prebuild:` line).
