# PLANTS-NO-PRODUCTS-REBUILD: handoff

Branch `task/plants-no-products-rebuild` (from origin/next a1083f48d). Role shiki sh3.

## What changed

- `xtask/src/affected.rs`: `reaches_no_product(path)`: the classes of affected's own file map that reach no
  product of `cargo xtask so`: `records/`, an `XTASK_TOOLS` module, an `XTASK_AUDITS` module, `xtask/tests/` (their
  unit tests keep the modules off the product path). `affected.rs` itself stays a product input (layout.rs calls
  it). `run_selects_layout(root, args, extra)`: whether a forward `affected --run` selects a layout test or
  `layout-check` (the command's own selection; `extra` joins the tree's changed files). The selection code of
  `execute` moved into `base_selection` (same behaviour).
- `xtask/src/plants.rs`: `may_change_products` also says no for those paths, so `Need::mutant` is false: no product
  rebuild with the mutant. `plant_traced`: an affected run without `--only` is traced only when the plant's file may
  change the products or the command's selection measures the layout (unsure: traced). The decision is made once in
  `run` and passed to `run_copy`. Each such plant prints `plants: <id>: products: not rebuilt with the mutant: ...`;
  every verdict line ends `plant in <n>s`.
- `docs/plants.md`: the rule ("A mutant that reaches no product"), with the case that keeps the full build.

## Decisions in force

- The map is affected's (brief: "the same file-to-product map the affected selection uses"); `Class::Docs` is not
  counted as product-free (its `tools/` and `spec/tools/` paths may be read by generators); a smaller, safe set.
- A command that builds the products itself (`affected --run` whose selection needs them) still does; this change
  removes the plants tool's own rebuild and the traced layout, not the command's own build.

## Open

- The proof and replay runs ran on shiki at load ~45 (other stories' jobs): wall times are inflated; see the
  hand-back for the numbers and which runs were cut by `--timeout`.
- Counting (scratch script, rough parse): of 592 plants in 70 plants files on origin/next in the last 3 days, 66 are
  on a file that reaches no product (mostly `xtask/src/bench.rs`, `plants*.rs`, `records/render.rs`); about 13 of
  them had a command the old rule rebuilt for.

## Next step

None if the hand-back is green; else rerun the named plants jobs on a quieter host.
