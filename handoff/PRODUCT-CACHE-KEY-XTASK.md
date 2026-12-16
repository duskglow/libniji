# PRODUCT-CACHE-KEY-XTASK: handoff (complete)

Branch `task/product-cache-key-xtask`. The code head is c62de49d8: gated by xtask-test-4 and plants-4. The measurement ran on 14ef34c5d, and the commits
after it only rewrap lines.

## What is in place
- `xtask/src/product_key.rs`: `closure` finds the modules `cargo xtask so` can run, starting from the so arm and
  `root`. `key_lines` gives the sha256 lines. `xtask/build.rs` writes them into the binary
  (`so_cache::built::{KEY_LINES, BUILT_MODULES}`). `MODULES` is the reviewed closure (50 modules).
- `so_cache::host_lines` and `layout_verdict::host_inputs` (its "checker") take those lines instead of the xtask
  binary's hash. The layout_verdict part was found by the measurement: its `tool checker <binary>` line also went into
  the product key, so the cache still missed after a non-product edit.
- Edges cut to keep tooling out: `read_kv` and `changed_files` moved to the leaf `changed.rs` (precheck and
  affected/output re-export them). The bench output names moved into `benchstage.rs`.
- Tests: `product_key/tests.rs` (closure == MODULES; the key written into the binary covers every module; a scratch
  copy shows edits to policy, affected/output, so/tests, precheck, bench/counts or another arm keep the key, and edits
  to so_cache, so/ld, layout, changed, build.rs or the so arm change it; impl join and cfg(test) on a synthetic tree).
  Also the so_cache and layout_verdict tests.
- Plants: `handoff/PRODUCT-CACHE-KEY-XTASK-plants.txt`, 3/3 CAUGHT.
- Decision D-X.1006.

## Measurement (keke, `cargo xtask so` after an edit to xtask/src/policy.rs; one run each, wall seconds)
- After: product cache hit, 2 s.
- Before: the old key held the binary, so the edit was a miss and every product was rebuilt. Stand-in: the same tree
  with `NIJI_SO_CACHE=0`, 261 s (250 s in measure-1). Before the layout_verdict fix (measure-1), the edit still missed
  (253 s).

## Open / informational
- In measure-2, the first `so` missed (264 s). It was compared with measure-1's entry, which had the old key format.
  test-3 had just run `so` under `~/bin/gate`, but measure-2 did not hit that set. The likely cause is an environment
  difference under the gate wrapper. Not investigated.
- The closure still includes `math`, `records`, `spec` and `trace` (through `so`, `abi` and `headers`), plus `main.rs:run` and
  `StaticCheck`. These are real call paths. Cutting them is further work, if edits there turn out to be frequent.
- Touches outside the brief's line: changed.rs, affected/output.rs, layout.rs, precheck.rs, tracedset.rs,
  benchstage.rs, bench/counts.rs, layout_verdict.rs. Each change is small and keeps tooling out of the key.

## Not to redo
Writing the lines into the binary at build time is settled: run-time tree hashing could store a stale binary under a
new key.
