# GATE-VARIANT-BUILD-OVERLAP: handoff (leg 2)

Branch `task/gate-variant-build-overlap`, role mei:~/w/s1, base origin/next b96f7af2d. Decision: D-X.208.

## Done (do not redo)
* Step 1, measure first, from CI logs (leg 1): idle window (<8 tests running) 125-155 s on heavy trains, rebuilt
  by simulation (`handoff/gate-variant-build-overlap/sim.py`, overshoots the real run by 7-18 %): an estimate.
  Overlappable heavy-train build ≈ 250 s; estimated saving 125-190 s per heavy train (rule ≥60 s met as an estimate).
* The change: `xtask/src/overlap.rs` (`Prebuild`: nice 19 thread from nextest's `Starting N tests across` line;
  serial chain in target/ of each test set's args + `--no-run`, interposed `--no-run` with INTERPOSED_FEATURES,
  native-examples `crate_steps` (shared with the step); the native ld cargo build beside it in its own target dir;
  every build `-j` half the CPUs; drop kills only unreaped children's process groups), wired in `main.rs`
  `test_steps`; `nextest::run_hooked`; `coverage::run_each`; `so::native_ld_cargo`.
* Unit tests `overlap::tests` (3); plants file `handoff/GATE-VARIANT-BUILD-OVERLAP-plants.txt` (4 plants).
* `affected` says FULL (xtask): the train's; ran precheck + `cargo test -p xtask` instead (no FULL gate, owner 11-19).

## Open
* The gain is unmeasured: after landing, compare 3 heavy and 3 light CI trains per step (test-sets, tests-native-setup,
  tests-interposed-*, native-examples, total) against the medians in D-X.208; light must not be slower; per-set
  `N tests run` lines must match. If a heavy train is not faster, or a light one slower, revert (§11).
* Interaction: NEXTEST-TAIL-SHARD shortens the tail this fills.

## Next step (leg 3)
1. handback-check was red: `plan/07-decisions/x-implementation-decisions.md` is train-owned (restored in leg 2's
   last commit). Create the record instead: on mei (no local cargo) `cd ~/w/s1 && cargo xtask records new decision
   D-X.208` (D-X.208 is reserved), fill it with the row text kept in
   `/home/claude/w/.scratch/GATE-VARIANT-BUILD-OVERLAP/drow.txt`, copy the new file back into the worktree (scp),
   commit, push, sync.
2. Jobs on mei, started on 76af9ecee code (later commits touch handoff/ and the record only):
   `gate-variant-build-overlap-plants` (4 plants), `gate-variant-build-overlap-xtask` (`cargo test -p xtask`); both
   were QUEUED for a slot at leg 2's end. `~/bin/jobwait` them; fix anything red.
3. `cargo xtask precheck --jobs <labels> --head <sha>` on mei, set `head` in the report json, then
   `ops handback-check GATE-VARIANT-BUILD-OVERLAP --head <sha> --jobs "<labels>"` until 0; hand back
   (`FULL: the train's (xtask)`). After landing: the CI comparison above.
