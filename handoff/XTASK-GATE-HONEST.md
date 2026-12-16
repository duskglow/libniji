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
   * Cap stops: the step fails, the cgroup path's `oom_kill` count rose while it ran, or a signal ended the step
     process. That is reported as `FAIL <step>: TOOLING, not the change: ... the 16.00 GiB memory cap ... measured
     peak ...`, with no failing-test list.
3. Stopped build (`memory.rs`):
   * `run_steps` writes `target/affected-build-in-progress` (`<unix start>\t<why>`) and removes it only when no step
     was stopped.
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
6. A workspace manifest change (`Cargo.toml` at the top or `crates/<c>/Cargo.toml`) selects `rust-dylib` (with
   `example_steps`) in the per-fix bounded set. The top manifest, or the manifest of a crate `libc.a` links
   (`reaches_image`), also selects `layout-check` and the start-up layout tests. The ld.so-only manifest keeps its
   rule of no layout test.

## Decisions in force / open questions

- Peaks are recorded per gate step, not per test binary. A step builds and runs one crate's binaries, and the step is
  the unit the scheduler admits. Per-binary peaks would need sampling inside nextest. Revisit only if one step mixes
  binaries of very different sizes.
- Item 2 under the gate wrapper: if systemd stops the whole scope on OOM (it SIGTERMs xtask too), xtask cannot print
  the tooling line. The gate wrapper's `oom_kill=` line is the report, and the marker left behind makes the next run
  clean (item 3). Measured planning should keep the cap from being reached at all.
- Item 3 test: a unit-level rerun (the marker plus a recorded fake cargo), not a real killed `cargo build`. A real
  kill does not reliably reproduce the stale rlib.
- Item 6: "the hot crates" was read as their `[profile.*.package.<crate>]` entries in the root manifest, so any
  workspace manifest change selects the steps. The release-profile (NIJI_FULL_PROFILE) variant of `layout-check` is
  not a selectable step in `affected`, so `layout-check` runs on the gate's profile and the train's FULL gate covers
  the release profile. RULING NEEDED if a separate release-profile layout step is wanted.
- The admission arithmetic inside `run_steps` (reserve and release) has no plant of its own. `admits` is planted.

## Next step

Nothing remains if the gate and plants are green. Otherwise read `~/logs/xtask-gate-honest-{gate,plants}.log` on
the role (labels gate3, plants4 prove the final head; gate, gate2, plants, plants2, plants3 are superseded).
