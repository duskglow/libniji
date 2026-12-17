# PRODUCT-KEY-QUALIFIED-INCLUDE: the product key follows path-qualified includes

Branch `task/product-key-qualified-include`, code commit `344120da6` (later commits add handoff files only).

## What changed
- `xtask/src/product_key.rs` `include_at`: reads the path in front of `include!`/`include_str!`/`include_bytes!`.
  Plain, `std::`, `core::`, `::std::` and `::core::` are the same include (literal path or the `OUT_DIR` form).
  Any other path to a macro with one of those names (`crate::`, `m::`, `a::std::`, a bare leading `::`) is
  `Include::Other`, so the build fails with "an include of no literal path" instead of skipping the file (fail
  closed).
- `names()` now calls `include_at` before it skips path-qualified identifiers. Before this, it never even looked
  at a qualified include.
- `xtask/build.rs`: no change needed. `key_lines` already adds every key file outside a watched `src/` to
  `watch`, and build.rs prints a `rerun-if-changed` line for each.
- Includes in xtask and its linked crates (kernel, ld, rt, spectest, trust) that the old matcher missed: none
  (searched with grep for `::include*!`).

## Proof
- Test `product_key::tests::qualified_include_forms` (it extends the existing tests module) covers 5 prefixes x 3
  macros, the literal form and the OUT_DIR form, the rejected paths, things that are not macro calls (`use
  std::include_str;`), and closure/deps end to end (a taken module, a `main.rs` part, a dependency crate).
- Plant `old-matcher` (the old "no path separator before the name" rule) was CAUGHT. Results are in
  `handoff/PRODUCT-KEY-QUALIFIED-INCLUDE-plants.txt`.
- Direct gate rc 0. affected reports xtask/src/product_key.rs as FULL (the train's), so I also ran the whole
  xtask crate's tests and precheck as separate jobs.

## Open questions
None.

## Next step
None. Ready to land.
