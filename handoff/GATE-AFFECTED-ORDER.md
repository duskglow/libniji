# GATE-AFFECTED-ORDER: longest chain first, native set-up as a step, no serial tail

Branch `task/gate-affected-order` (from next 458f0910e). Decision D-X.257 (`records/decisions/D-X/D-X.257.toml`).

## What changed (xtask/src/affected/run.rs, output.rs)

1. **Order** (`run_steps`): with more than one slot, the ready steps start longest chain first (`chain_lengths`,
   `start_order`): a step's last recorded time plus the longest chain of the steps that need it. Times:
   `target/affected-step-times.tsv` (`<seconds>\t<label, digit runs folded to #>`), rewritten at the end of every
   run. A step never timed gets the mean of the run's timed steps. With no times every chain ties and the order is
   the old step order. One slot: unchanged. `may_start` (needs, test groups) is untouched.
2. **The 74 s gap on mei, explained**: the native pass set-up (`pass2::prepare`: a cargo build of the prefixed
   loader in `target/product/ld-native`, then `lib/` and the runner) ran inside the first native step's prep,
   i.e. after that crate's first pass and before its step log was created. So the timeline showed no step while it
   worked. The gate log shows it was partly waiting too: `Blocking waiting for file lock on package cache` (x5) and
   `on build directory` from the `cargo test --no-run` of `patch_listed` while other steps' cargo held the locks.
   Fix: the set-up is its own in-process step (`RunStep::inline`) after the products build, which every native step
   needs. It starts beside the first passes, and its time is recorded like any step's. The lock waits of
   `patch_listed` stay (another step's build holds the lock). Not removed: see open questions.
3. **Tail** (`cmd_need`): conformance is a step after the products build. `fuzz-check` and the `--check` generators
   (`tables`, `math-gen`, `kernel-index`, `remez`), which the FULL gate runs before products, need nothing.
   `static` needs the products built, because `align` and `partial-write` read them when they exist (a half-written
   set would be a false red). Every other command (`so`, `website`, example steps, `symgap`, `layout-check`) stays
   in the serial tail, as do test sets and validation scripts. Beside other steps an xtask command runs
   `/proc/self/exe` (no cargo build lock), as the products step does.

Step set: unchanged by construction. The same steps are built from the same selection, and each step keeps its
command and needs. Only the native set-up moves out of a step's prep into its own step, and the tail commands become
steps. Before/after selections of the measured pair below are identical (`selected:` lines).

## Evidence

- Unit tests: `ready_steps_start_longest_recorded_chain_first` (run_steps with 2 slots: the longest recorded chain
  starts first; times recorded) and `the_order_comes_from_the_recorded_chains_and_the_commands_from_their_needs`.
  Existing run_steps and conformance tests are green, with `run_conformance` rebuilt on the production
  `conformance_step` + `conformance_report`.
- Plants (`handoff/GATE-AFFECTED-ORDER-plants.txt`): 5 CAUGHT, 1 EQUIVALENT.
- Wall on keke r2 (4 cores, 2 slots), the selection of this change (xtask files: products, xtask tests, static):
  before (merge base, `--files` of this change) and after (this head, `affected --run`), both green, same
  `selected:` line. Run wall 1802 s → 1179 s, but that is **confounded**: the unchanged steps also ran faster
  (products 642 → 311 s, xtask tests beside the products 1682 → 1177 s; warmer caches). Attributable to this change:
  the time after the longest step ended, 1802 − 1682 = 120 s (static, 117 s, serial) → 1179 − 1177 ≈ 2 s (static,
  91 s, ran beside that step). The after run read times seeded from the before run's step logs (`seed.py` in scratch).
- Model (not measured) of the premise's two timelines under old and new rules (scratch `model.py`). Old rule
  reproduces shiki 1621 s exactly and mei 706 vs 727 s. New: shiki 1431 s (-190 s, -11.7 %), mei 689 s (-17 s).

## Not done / open

- Only one measured before/after pair, not three. That pair's selection has 0 crate test targets, so it measures
  the tail move (static, 117 s in the before run) but not the chain ordering. Next: time a crate-test gate (e.g. the
  file list of strptime-parse-gate4 or trust-report-gate2) on one host, run twice after, so the second run has times.
- `patch_listed`'s `cargo test --no-run` waits for locks held by other steps' cargo. It only lists binaries that
  pass 0 already built. Reading them from pass 0's own cargo message output would remove the wait. Not done (M-size;
  touches pass2.rs).
- `symgap` and `layout-check` likely read products only. They could move to `CmdNeed::Products` once verified.

Do not redo: the scheduler model and the gap diagnosis above.
