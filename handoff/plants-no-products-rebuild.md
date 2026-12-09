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

## PLANTS-NO-PRODUCTS-REBUILD-2 (continuation, branch `task/plants-no-products-rebuild-2`, role mei s3)

- CI red of 555376632 (train 1164, release-profile start-up check, WINDOW-BIN-BYTES: locale 3/2 and tool 3/2
  windows): not this branch. The train also carried HEAP-RELEASE-EMPTY-2 (crates/rt and boundary heap, runtime.rs),
  the only branch in it that changes library code; this branch changes xtask and docs only, so its products are
  next's. The coordinator holds HEAP-RELEASE-EMPTY-2 for it. No code change here.
- Clippy and static clean on the inherited head (the only warning is the MSRV note that is already on next).
- Reran on mei (6-CPU slots), code unchanged from 7040c4112:
  - direct gate: 800 tests passed (`plants-no-products-rebuild-2-gate`);
  - proof: 3 of 3 CAUGHT (`plants-no-products-rebuild-2-proof-2`, `--timeout 1500`): nopr-record 330 s and
    nopr-xtask-tool 311 s per plant (no product rebuild with the mutant), rt-products 237 s (rebuilt with the
    mutant, 176 s, as before);
  - replays: STDIO-PERF-FOLLOWUPS-3 1 of 1 CAUGHT (by timeout, as before), TRANSCRIPTS-SKIP-NO-ICONV 7 of 7 CAUGHT.
  - `plants-no-products-rebuild-2-proof` (`--timeout 600`) is superseded: its unmutated baseline
    `affected --files records/... --run` ran past 600 s on a 6-CPU slot. That command's selection still builds the
    products itself and runs `cargo test -p xtask` and `cargo xtask static`; that is the command's own cost, not the
    plants tool's rebuild.

## Next step

None if CI is green. A possible follow-up (not this story): a plant on a records/ or xtask-tool file can name a
narrower command (`cargo test -p xtask <filter>` or `cargo xtask static`) than `affected --files ... --run`.
