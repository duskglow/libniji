# AFFECTED-PACKAGING-LD: handoff

Branch `task/affected-packaging-ld`, based on origin/next 74f575d95. Role mei:~/w/s1.

## What changed (xtask/src/affected.rs only, plus D-X.196 and the plants file)

* `crate_linker_input`: `.map`/`.ld`/`.lds`/`.version` count as a products link input only under `crates/`
  (classify and `TrainClass::of`). Before, any path with those extensions escalated (Image bounded set: products
  build, start-up layout tests, k5).
* `TOOL_REACH` +2 rows: `tools/deb/coexist/*` -> readers of `tools/deb/check.sh`; `tools/deb/system/*.ld` ->
  readers of `tools/deb/check-system.sh`. Both are named only by `crates/core/tests/deb_manifest.rs`. The existing
  `tools/deb/system/` row still adds `deb_symbols_products` (install_rows runs in its symbols-only run).
* `build_config`: `build.rs` is a build script only at a package root (no `src`/`tests`/`examples`/`benches`
  component); `crates/locale/src/build.rs` (a module) now takes niji-locale's ordinary mapping.

## Sweep (brief step 2): rules that match by name or extension across the tree

| Rule | Selects today (before) | Should | Done |
|---|---|---|---|
| `.map/.ld/.lds/.version` anywhere | tools/deb/*/*.ld and conformance/c/helpers/dlf_v{1,2}.map: FULL/Image (layout tests, k5; no deb_manifest, no conformance) | packaging checks / every conformance program | fixed |
| `file == "build.rs"` anywhere | crates/locale/src/build.rs: FULL/Config | niji-locale's own mapping | fixed |
| `*_gen.rs`, `tables.rs`, `builtin_items.rs` anywhere | only the generated files (mathtools tables.rs take math_class first) | same | kept (a new same-named file escalates: safe side) |
| `Cargo.toml`/`Cargo.lock`/`rust-toolchain*`/`clippy.toml` anywhere | package/workspace roots only (fuzz/ first) | same | kept |
| `LICENSE*`, `.gitignore` anywhere | docs | docs | kept |

## Jobs (mei)

affected-packaging-ld-unit1 (124 affected tests ok, uncommitted tree); on 2c0d148ba: -precheck1 GREEN (35 checks),
-gate1 ok (direct tier: xtask unit tests); -plants1 refused (lit: with " | "), -plants2 9/9 CAUGHT on 59b631049. Done: COMPLETE.

## Next step

If a job is red: read `~/logs/<label>.log` on mei, fix, commit, sync, rerun with the next number.
