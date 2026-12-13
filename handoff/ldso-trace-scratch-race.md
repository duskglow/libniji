# LDSO-TRACE-SCRATCH-RACE: concurrent `cargo xtask ldso-trace` runs on one tree

Branch `task/ldso-trace-scratch-race` (base next 66a95a0ca). Fixes #141 (base gate of next red, trains 1312/1313).

## What changed

* `run_ldso_trace` (xtask/src/so/ld.rs) holds an exclusive flock on `target/product/ld-prefix/.lock`
  (`LDSO_TRACE_LOCK`, through the existing `so::lock_exclusive`) from before its cargo build to its last read.
  A second run prints `ldso-trace: another run in this tree holds <lock>; waiting for it to finish` and waits.
* Why a lock and not a per-run `work-<pid>`: the command also reads a fixed cargo output (the `ld-prefix` raw
  archive `LdLink::prepare` copies). A run with another `--prefix` rebuilds that archive, so a per-run scratch
  alone would still share it. The lock covers both, and `work/` stays at its known path for a failure's log.
  Cost: the second run waits one trace (median ~10 s, handoff/hot-text-products-cost.md).
* Test: the existing `hot_text_products::init_prefixed_interpreter_trace_reads_no_host_file_and_matches_the_products_trace`
  (niji-products::image) was extended rather than adding a third run. It holds the lock itself, starts two
  runs, and requires each to print its waiting line before its stderr ends. A run that takes no lock ends
  without that line, whatever the timing, so the check is deterministic. The test then releases the lock and
  requires both runs to exit 0 with "the same as the products' own trace" twice each. The name is kept: the
  nextest priority filter and the known-flakes entry use it.
* Plant `ltsr-no-lock` (handoff/LDSO-TRACE-SCRATCH-RACE-plants.txt) removes the lock, so both runs share the
  fixed directory again (the brief's plant). Expected message: `ended without waiting for`.

## Systemic sweep (brief step 2)

Only one crate test spawns xtask: this one. Every other `cargo xtask` in a test is message text. Inside one
`cargo xtask gate` the steps run one after another (`run_serial`, main.rs). The other xtask entry points
that wipe a fixed path under target/:
* `so` and everything it calls (`ldso_layout` ldso-trace/ and ldso-group-work/, `relayout_libc_so`,
  so/archive.rs, so/nonshared.rs, so/checks.rs, hottext/startup_ro/copies/coldbss work dirs): under
  `target/product/.lock` (`run_so_as`, XTASK-SO-ATOMIC).
* `build_native_ld` (`ld-native/work`): called only from `pass2::prepare`, under `target/.niji2.lock`.
* `native_examples::run_example` (`<dir>/run`), `rust_dylib` build/coexist dirs, `layout::link_startup_probe`:
  gate steps `native-examples`, `rust-dylib` and the layout tooling. No test spawns them, and one gate runs
  each once. Two runs at once would need two gates on one root (not a pipeline shape today). Not changed; a
  follow-up could put the same lock on them if that shape appears.
* `jcc`/`classed` static checks, `transcript`, `health::base_tree`, `bench` stress/benchstage: per-pid or
  temp-dir paths, or a single run per command.

## Open / next

* After landing: remove the `ci_known_flakes` entry for this test (coordinator; liella-ops is read-only here).
* INFORMATIONAL: within one `cargo xtask gate` tests and tests-native do not overlap (`run_serial`). The
  concurrency #141 saw comes from two runs on one root, as the next-keeper reproduced on keke. Its exact
  source in CI was not traced here.
