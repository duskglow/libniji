# HEAP-LARGE-MODE-3: next merged, the moved test's include fixed (gate, plants, counts on the merged head)

Branch `task/heap-large-mode-3` = `task/heap-large-mode-2` (622f26d2a) + a merge of origin/next (3a05e4b2b) + one
fix. Read `handoff/HEAP-LARGE-MODE.md` (the tests and plants) and `handoff/HEAP-LARGE-MODE-2.md` (where the Shared
cost goes) first. Library code: none on this branch. The large path's mode change is the parent's (EBC-MODE-TYPES,
on next). The branch adds two tests, their two oracles and the handoffs.

## What this run did

- Step 0: clippy and `cargo xtask static` on the inherited head 622f26d2a (mei, role s2): both clean. The CI red
  came only after the merge with next.
- Cause of the CI red: PRODUCTS-AREA-BINARIES moved `heap_meta_products.rs` to `crates/products/tests/image/`. That
  area includes support files by their path under `crates/core/tests/support/`. The branch's
  `#[path = "support/skip_note.rs"]` then resolved to a file that does not exist in the image area. Git merged the
  rename cleanly with the branch's two tests. The fix is the include
  `#[path = "../../../core/tests/support/skip_note.rs"]`, as in `hot_text_products.rs` and
  `mallocdbg_products.rs`. The oracles stay in `crates/core/tests/oracle/` (the file's `build` reads from there).
- `handoff/HEAP-LARGE-MODE-3-plants.txt`: HEAP-LARGE-MODE's four plants with their commands moved to the image binary
  (`cargo test -p niji-products --test image heap_meta_products::a_large_...`).
- Before the gate: `cargo test -p niji-products --test image --no-run`, `cargo xtask clippy` and
  `cargo xtask precheck` were all clean.

## Jobs on the final head (mei, Skylake-SP)

- `heap-large-mode-3-gate`: direct tier, rc 0. 50 targets selected, `niji-products::heap_meta_products` among them;
  1051 passed, 0 failed.
- `heap-large-mode-3-plants`: 4 plants, 4 CAUGHT, 0 SURVIVED (results appended to the plants file).
- `heap-large-mode-3-counts`: the two large-path tests with `--nocapture` on the gate's products. Locked-instruction
  event calibration 1.00. 256 KiB pair 0.00 and 1 MiB pair 0.00 locked per pair with one thread. The lock-wait test
  passes.

## Decisions in force

Rulings #11133, #11134 and #11135 are accepted (Shared +8 per large pair, realloc +22 from outlining). The GOT
finding is its own story (LIBC-SO-STATICS-DIRECT). Do not redo `#[inline(always)]` on `remap_large`.

## Exact next step

Land: there is nothing left on this chain.
