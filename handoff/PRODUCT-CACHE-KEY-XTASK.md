# PRODUCT-CACHE-KEY-XTASK: handoff (leg 1 of the run, WIP)

Branch `task/product-cache-key-xtask`, head: see `git log -1` (WIP commit after 73f10066a).

## What is in place (builds on keke:~/w/n1, `cargo build -p xtask` rc 0)
- `xtask/src/product_key.rs`: `closure(xtask_dir)` finds the modules `cargo xtask so` can run, starting from the `so`
  arm of `main.rs`'s dispatch and `ROOT_FNS` (`root`). It follows `crate::<m>` (and groups), `super::` chains that leave
  a family, bare `<m>::` and root item names in `main.rs`, literal `include*!` paths, and `impl` joins (a module that
  implements something for a type it imports from a taken module, or names as `c::T`). It drops `#[cfg(test)]`
  items and test-only module files. Anything it cannot follow is an error, so the build fails.
  `key_lines()` sums every taken file and `main.rs` part with `sha256sum`.
- `xtask/build.rs` runs `key_lines` on the sources it compiles. It writes `$OUT_DIR/product_key.rs`
  (`KEY_LINES`, `BUILT_MODULES`, and `// <m> <- <from>` lines saying what named each module).
- `so_cache.rs`: `Ctx.exe` became `Ctx.xtask` (the key lines). `host_lines` takes those lines instead of
  `checker <sha of the binary>`. Tests stand in with the fixture file's text. Messages and docs are updated.
- `xtask/src/changed.rs` (new leaf): `git` and `changed_files` moved from `affected/output.rs`, which re-exports them.
  `layout.rs` now calls `crate::changed::changed_files`, so the product build no longer reaches `affected`
  through `layout`. These files are outside the brief's Touches line; the change is a small move.

## Open: the closure is still 72 of ~110 modules (too wide)
The `<-` lines show two edges that pull in the tooling:
1. `tracedset -> precheck` (tracedset.rs:130 `crate::precheck::read_kv`, a `.synced` key=value reader). precheck
   then brings `main.rs:cheap_step` (and through it compat, csys, encodings, headers?, math, policy, spec, trace,
   unicode...), health, affected, pass2, nextest and products_table. Fix: move `read_kv` into a leaf module (e.g.
   `changed.rs` or a new `synced.rs`) and re-export it from precheck, as done for `changed_files`.
2. `main.rs:root -> benchstage -> bench` (bench brings benchrows, abbench, contain). Find benchstage's
   `bench` use and move the helper it needs out of `bench` the same way.
Then rebuild and read the `// <m> <- <from>` lines again. Other edges to check after that: `affected -> so_cache`
does not matter (it is the reverse direction).

## Remaining steps
1. Cut the two edges above. Rebuild on keke (`ssh keke 'bash -s' < build.sh`: `source ~/.cargo/env`, then
   `cargo build -q -p xtask`, then grep `target/debug/build/xtask-*/out/product_key.rs`).
2. Fill `product_key::MODULES` with the reviewed `BUILT_MODULES`. Write `xtask/src/product_key/tests.rs` (it is empty
   now and is declared `#[cfg(test)] mod tests;`). The tests:
   (a) `closure(xtask).modules == MODULES`;
   (b) `so_cache::built::BUILT_MODULES == MODULES`, and every module has a `KEY_LINES` line;
   (c) copy `xtask/{src,build.rs}` to a temp dir: an edit to `src/policy.rs`, `src/affected/output.rs` or
       `src/so/tests.rs` keeps `key_lines`, and an edit to `src/so_cache.rs` or the so arm changes it;
   (d) an `impl` join case and a `#[cfg(test)] mod` case on a small synthetic tree.
   Name the clause in each test (`no spec clause: tooling`).
3. Plant (docs/plants.md, `cargo xtask plants`): in `closure`, skip one module (for example `continue` when `m ==
   "so_cache"`). Test (a) or (b) must catch it.
4. clippy, static and affected direct tier, then gate and plants on keke. Measure one CI-style instr run after a
   non-product xtask edit, before and after (product rebuild minutes).
5. Decision row in records/decisions/D-X/: the key covers what follows the `so` arm, plus `root` and the named root
   items. `main()`'s prologue (help, the pass2 exec, transcript::early) is outside it because it only dispatches.
   Also record the scanner's limits: `#[path]` modules use their file location for the `super::` depth; the
   generated includes are covered through build.rs.

## Not to redo
The design choice (build.rs bakes the lines, so the key always matches the binary's sources) is settled.
Hashing the tree at run time instead would let a stale binary store under a new key.

## INFORMATIONAL
`layout_verdict.rs:234` keys the layout verdict cache on `current_exe()` as well. It probably has the same
problem; that is not in this story's scope.
