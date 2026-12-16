# PRODUCT-CACHE-KEY-XTASK: handoff (review round 1 addressed, in PRODUCT-CACHE-KEY-XTASK-2)

Branch `task/product-cache-key-xtask-2`, stacked on `task/product-cache-key-xtask`. The code head is 6ad0b81dc: gated by
shiki:product-cache-key-xtask-2-gate and plants (shiki:product-cache-key-xtask-2-plants, 3/3 CAUGHT); both rerun on the
final head as -gate-2 and -plants-2.

## What is in place
- `xtask/src/product_key.rs`: `closure` finds the modules `cargo xtask so` can run, starting from the so arm and
  `root`. `deps` finds the crates xtask links (its path dependencies and theirs, read from the manifests: today ld,
  kernel, rt, trust, spectest). `key_lines` returns `Key { closure, lines, watch }`. `xtask/build.rs` writes the lines
  into the binary (`so_cache::built::{KEY_LINES, BUILT_MODULES}`) and declares every `watch` path to cargo. `MODULES`
  is the reviewed closure (50 modules).
- Fixed from review CR-...-R1. Blocking: key files outside `src/` (jcc_pad.rs, and csys_deps.rs, which the scan
  found) are now declared to cargo. The test `baked_key_files_are_declared_to_cargo` reads cargo's record of the
  script's output (`$OUT_DIR/../output`). On shiki, an edit to jcc_pad.rs alone changed the baked line on an
  incremental build, and restoring the file restored it. Note 2: the linked crates are keyed whole (Cargo.toml and
  every file below src/), with their `[workspace.dependencies]` entries and xtask/Cargo.toml.
- Also closed, the same class of hole: an `include*!` of no literal path (other than build.rs's OUT_DIR files) in a
  taken module, a main.rs part or a linked crate now fails the build. A literal include in a main.rs part is now
  keyed. The build also fails on a non-path dependency, a target-specific dependency table, or a linked crate with a
  build script or a library outside src/.
- Note 1 (build-script time on an xtask/src edit; shiki, running build-script-build directly, median of 3): before,
  158 ms and 736M instructions; after, 215 ms and 833M. Far under "a few seconds", so no lex-once change and no
  build-override opt-level.
- Note 3 tidied: precheck imports read_kv privately, benchrows calls `crate::changed::changed_files`, output.rs's
  `changed_files` re-export is `pub(super)`, the so_cache fixture field is `key_lines`, and the double blank line is
  gone. Left as is: output.rs still re-exports `git` to the `affected` siblings (`pub(super)`, used through the glob).
- Decision D-X.1006 is updated (linked crates, cargo declaration, the failure list).

## Measurement carried from the first run (keke, one run each; not re-measured)
A non-product edit (xtask/src/policy.rs): `so` hit the cache in 2 s; a forced rebuild took 261 s. The gate above
rebuilt every product (509 s on shiki), as expected: this change alters the key.

## Open / informational
- A linked crate's unit tests under src/ are keyed too, so an edit there misses the trace and layout verdict keys
  (the set key already took crates/**/*.rs). It is rare; splitting it off is further work.
- The closure still includes `math`, `records`, `spec` and `trace` (real call paths). Cutting them is further work.

## Not to redo
Baking the lines at build time is settled: hashing the tree at run time could store a stale binary under a new key.
Declaring the watch list is the rule that keeps the baked lines current: any new kind of key input goes into `watch`.
