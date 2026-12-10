# REPEAT-BUILD-ONCE: `cargo xtask affected --run --repeat N` builds once

Branch `task/repeat-build-once`; head is in handoff/reports/REPEAT-BUILD-ONCE.json.

## Premise (held)
`cargo xtask so` writes every product afresh (xtask/src/so.rs: "No step skips a product it finds already there"), and
every `affected --run` whose selection needs products queues the step `products (cargo xtask so)`, plus the
prechecks, stubs, policy checks and clippy. A loop of `affected --run` paid all of it every iteration.

## Change (xtask/src/affected.rs)
- `--repeat N` (1..=100000, `--run` only; refused with `--list`, `--replay`, `--reverse`). Works with `--only`.
- `run_repeated`: run 1 is the whole `--run`; runs 2..N call `run_selection` with the run number, which skips the
  prechecks, stubs, policy checks, clippy (`checks_in_run`) and the products step (`builds_in_run`). It prints
  `repeat: run i of N: ok|FAILED (...)`, then `repeat: P of N runs passed; failed runs: ...`; any failed run fails
  the command. Later runs keep going after a failure.
- Logs: run 1 `target/affected.log` (unchanged for its readers), run k `target/affected.run<k>.log`.
- A FULL selection (escalated, or `--tier full`) is refused: its `cargo xtask test` step builds the products itself.
- Docs: module doc, USAGE, CONTRIBUTING.md and CLAUDE.md workflow blocks, release note fragment.

## Proof
- Unit test `affected::tests::repeat_runs_the_selection_n_times_and_names_a_failed_run`.
- Plants: handoff/REPEAT-BUILD-ONCE-plants.txt (5: rebuild every run, recheck every run, runs once, failure
  lost, FULL repeated).
- Demo: `cargo xtask affected --only conformance:s01_exit_status --run --repeat 3` on the role: one
  `products (cargo xtask so)` step, three runs.

## Open / not done
- The liella-ops developer flow (rules/developer-flow.md, read-only to the agent) does not mention `--repeat` yet;
  recommended line in the report's rulings.
- Runs 2..N still prepare the native pass each run (`pass2::prepare`, which links a native ld.so); not measured.
  Next step if a repeat of native-pass targets is still slow: keep that runner across runs.
