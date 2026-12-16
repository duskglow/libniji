# XTASK-GATE-HONEST: handoff

Branch `task/xtask-gate-honest`. All six items implemented (items 1-3, then 4-6, then gate fixes). The jobs
are in `handoff/reports/XTASK-GATE-HONEST.json`. Plants: `handoff/XTASK-GATE-HONEST-plants.txt` (8 plants for 6 items:
items 2 and 4 each change two behaviours).

## What each item does

1. Products through `#[path]` (`affected/repo.rs`): `path_included_text` follows literal `#[path = ".."]` and
   `include!("..")` paths transitively. Each path is resolved against the including file's directory, as rustc does.
   `names_products` now reads the files it reaches as well as the target's own text. This covers both the
   niji-products area modules and ordinary targets. `regex_corpus_products` and `printf_corpus_products` are now
   classified as products tests.
2. Memory plan (`affected/memory.rs`, `run.rs`, `output.rs`):
   * Measuring: each command step's process tree is sampled every 200 ms (Pss_Anon, else RssAnon, summed over
     `/proc/<pid>/task/*/children`). Peaks are recorded per step key in `target/affected-step-peaks.tsv`.
   * Planning: a step is planned at its measured peak plus 1/4, or at 3 GiB (the old `STEP_BYTES`) when it was never
     measured. It starts only if it fits `memory_room()` beside the steps already running. A step with nothing else
     running always starts.
   * Cap stops: the step fails, and either the `oom_kill` count of xtask's own cgroup rose while it ran or a signal
     ended the step process. Only the own cgroup's `memory.events` is read. Under `~/bin/gate` that is the
     `MemoryMax` scope. On cgroup v2 the count is hierarchical, so it covers this run's steps and nothing else. An
     ancestor's count includes sibling gates and is never read; an unreadable count is 0. The FAIL line says
     `TOOLING, not the change: ... the 16.00 GiB memory cap ... measured peak ...`, and the step's failing tests are
     still listed under it, since a kill need not be the step's only failure.
3. Stopped build (`memory.rs`):
   * `run_steps` writes `target/affected-build-in-progress` (`<unix start>\t<why>`). A stopped step appends
     `stopped\t<label>` to that run's marker; nothing is kept in process-global state. The run removes the marker
     only when it holds no stopped line.
   * A run that finds the marker runs `cargo clean -p` on each workspace crate whose `deps/lib<name>-*.rlib` was
     written since the marker's start.
4. Plants rows (`plants/parse.rs`): two kinds of row are now refused at read, naming the line and the field:
   * a misspelt expectation in the last field (`msq:`, `Msg:`, `msg x`), which was previously silently taken as a
     shell pipe stage;
   * a `msg:` regex that `grep -E` refuses (status 2).
5. `rust-abi-crates` static check (`rust_dylib.rs`, `STATIC_CHECKS`): it checks the current version's crates table
   against the member manifests, in both directions. The comparison covers:
   * library names;
   * normal path dependencies, including `workspace = true`;
   * optional dependencies, counted only when the dylib's features enable them;
   * build order.
6. A workspace manifest change selects `rust-dylib` (with `example_steps`) in the per-fix bounded set. That covers
   the top `Cargo.toml`, `crates/Cargo.toml` and `crates/<c>/Cargo.toml`. `layout-check` and the start-up layout
   tests are also selected by:
   * `crates/Cargo.toml` (`PRODUCT_MANIFEST`): the product workspace root, whose `[profile.fast]` and
     `[profile.release]` build libc.a, libc.so.6 and ld.so;
   * the top manifest: its `[workspace.dependencies]` and lints reach the core crates, which that workspace
     owns. Its `[profile.*]` tables do not reach the image;
   * the manifest of a crate `libc.a` links (`reaches_image`).
   The ld.so-only manifest keeps its rule of no layout test.

## Decisions in force / open questions

- Peaks are recorded per gate step, not per test binary. A step builds and runs one crate's binaries, and the step is
  the unit the scheduler admits. Per-binary peaks would need sampling inside nextest. Revisit only if one step mixes
  binaries of very different sizes.
- Item 2 under the gate wrapper: if systemd stops the whole scope on OOM (it SIGTERMs xtask too), xtask cannot print
  the tooling line. The gate wrapper's `oom_kill=` line is the report, and the marker left behind makes the next run
  clean (item 3). Measured planning should keep the cap from being reached at all.
- Item 3 test: a unit-level rerun (the marker plus a recorded fake cargo), not a real killed `cargo build`. A real
  kill does not reliably reproduce the stale rlib.
- Item 6 (ruling #13097): a manifest change selects the gate-profile `layout-check` plus the layout tests, and the
  train's FULL gate covers the release profile. Add a release-profile step only if a manifest change ever moves the
  shipped layout and not the gate profile's.
- The admission arithmetic inside `run_steps` (reserve and release) has no plant of its own. `admits` is planted.

## Review round 1 (XTASK-GATE-HONEST-2)

Both blocking findings of CR-XTASK-GATE-HONEST-R1 are fixed: the own-cgroup kill count (item 2), the per-run stop
record (item 3), and `crates/Cargo.toml` selecting the layout (item 6). Plants: `handoff/XTASK-GATE-HONEST-2-plants.txt`.

Review notes not addressed (not blocking, left for a follow-up):
* the cost of the 200 ms `smaps_rollup` sampling is unmeasured;
* peaks and the marker live under a hard-coded `<root>/target`, so `CARGO_TARGET_DIR` is ignored. A fresh `target/`
  plans every step at the 3 GiB fallback;
* the marker's pid is not checked for liveness;
* `rust_dylib::read_manifest` misses `[dependencies.<name>]`, `[target.*]` and multi-line arrays, so it fails
  open. It duplicates `repo.rs` `parse_manifest`, and `run.rs` `workspace_names` duplicates the members parse.

Also left: a stop in one step can still be attributed to another step of the same run that failed at the same time,
since the cgroup is shared by the run's steps. That step's failing tests are listed regardless.

## Review round 2 (XTASK-GATE-HONEST-3)

The R2 blocking point is fixed. `distrust_stopped_build` now ends the marker's first line with a newline, so
`mark_stopped`'s records start on their own lines and `end_build` sees every stop. The stop tests create the marker with
`distrust_stopped_build` (no hand-seeded marker) and drive `mark_stopped` once and twice, then `end_build`. They assert
that each stop is seen, that the marker stays, and that the next run cleans what the stopped run built. Plants:
`handoff/XTASK-GATE-HONEST-3-plants.txt` (the unterminated line, and xgh2-stop-not-recorded re-pointed at that sequence).
The R2 follow-up note (concurrent steps share one cgroup, so a kill can be attributed to a sibling step; the run_watched
doc wording) is still open. It is listed above.

## Next step

Nothing remains if the gate and plants are green (`~/logs/xtask-gate-honest-3-gate.log`, `~/logs/xtask-gate-honest-3-plants.log`).
Then the follow-up notes above, starting with the shared manifest reader.
