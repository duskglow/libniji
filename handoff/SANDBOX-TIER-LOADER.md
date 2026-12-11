# SANDBOX-TIER-LOADER: a loader-only change selects the sandbox tier

State: branch `task/sandbox-tier-loader`, base origin/next 78e90c659; HEAD named in the report json.
Plants: handoff/SANDBOX-TIER-LOADER-plants.txt.

## What changed

- `xtask/src/affected/repo.rs`: the libc.a reading (`image_of`) is now `product_image(manifest)`, applied to both
  products: `Repo::image` (crates/libc-so/Cargo.toml, plus the existing `ldso` modules) and the new
  `Repo::loader` (crates/ld-so/Cargo.toml). `Image::own` is the product crate's directory, taken from the
  manifest path; it replaces the `crates/libc-so/` literal. One `Repo::links(img, f)` check serves both
  `reaches_image` (adds csys and the image tools, as before) and the new `reaches_loader`. No path list: what
  ld.so links is read from its manifest and the features it enables (boundary `ld`: `ld` and `arch` are in;
  `runtime`, `ldconfig`, `localedef` are out).
- `select.rs`: `image_wide_tests` is split out of `layout_tests`. A file that reaches libc.a selects exactly what
  it did before. A file that reaches only ld.so gets the image-wide tests (sandbox) and no layout tests, since
  those measure libc.a only.
- Rule 9 doc (`affected.rs`), the `IMAGE_WIDE_TESTS` comment and the rule-9 tests are updated.

## Evidence

- Tests: `image_changes_select_the_start_up_layout_tests` asserts that the loader files (`ld.rs`,
  `ld/link.rs`, `arch/mod.rs`) and the ld-so product crate (`src/lib.rs`, `Cargo.toml`) select sandbox and no
  layout test, and that `boundary/src/ldconfig.rs` (in neither product) selects nothing.
  `image_model_and_layout_test_list_follow_the_tree` checks the ld.so image (dirs, `own`, the off modules).
- Before/after `affected --list` (old vs new xtask, same tree) on merges 7b6d2881b, 65b6346fa, bda5255ee,
  399e44c50 and b362d6f41: byte-identical output. For `crates/boundary/src/ld/link.rs` the only difference is
  `+ niji-products::sandbox_products` (27 -> 28 targets).
- Plants: ld.so read through libc.a's image; the product crate directory dropped.

## Open / not redone

- csys is still counted for libc.a only. ld-so has no build script, and boundary's build script is reached
  through `Cargo.toml`/`build.rs` of a linked crate anyway.
- The ldconfig and localedef products (static, `ld`-derived) are not modelled; the sandbox tier does not
  run them.

Next step: none. Land it after gate and plants are green.
