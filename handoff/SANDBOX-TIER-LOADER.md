# SANDBOX-TIER-LOADER: a loader-only change selects the sandbox tier

State: branch `task/sandbox-tier-loader-2` (continues `task/sandbox-tier-loader`), base origin/next 78e90c659;
HEAD named in handoff/reports/SANDBOX-TIER-LOADER-2.json. Plants: handoff/SANDBOX-TIER-LOADER-2-plants.txt
(the first leg's: handoff/SANDBOX-TIER-LOADER-plants.txt, both rules still in the second file).

## What changed

- `xtask/src/affected/repo.rs`: one reading per product, `product_image(manifest)`: `Repo::image`
  (crates/libc-so/Cargo.toml) and `Repo::loader` (crates/ld-so/Cargo.toml), each with `own` (the product crate's
  directory), `dirs` (linked crates, transitively) and `off` (modules gated on a feature the product does not
  enable). `Repo::links(img, f)` serves `reaches_image` (adds csys and the image tools) and `reaches_loader`.
  `Repo::loader_only(f)` = reaches ld.so and not libc.a: the one rule for "built only into ld.so".
  `Image::ldso`, its direct-edge loop and `image_of` are gone (review CR-SANDBOX-TIER-LOADER-R1, blocking 1).
- `select.rs`: `Selection::product_tests(f)`, called for every changed file and for a csys user followed "as a
  changed file" (`reach.rs` `csys_user` fallback): libc.a -> layout and image-wide tests, as before; ld.so only ->
  the image-wide tests (sandbox) and every niji-ld products test (they run the built ld.so). The old niji-ld check in
  `reach.rs::classify_path` is gone.
- Rule 9 doc (`affected.rs`), `IMAGE_WIDE_TESTS` and `Image::off` comments follow the per-product model.

## Evidence

- Tests: `a_loader_change_does_not_select_the_math_suites` checks `loader_only` on boundary's `ld`, `ld/link`,
  `arch/mod` and `crates/ld-so/src/lib.rs` (true) and on `selftest`, `ldconfig`, `localedef`, `bootstrap`,
  `runtime`, the crate roots (false); and that `ld/exec_stack.rs`, `ld/entry.rs`, `arch/mod.rs`,
  `crates/ld-so/src/lib.rs`, `crates/ld-so/Cargo.toml` select the sandbox tier and every niji-ld products test in
  the direct and wide tiers. `image_changes_select_the_start_up_layout_tests` and
  `image_model_and_layout_test_list_follow_the_tree` are unchanged from the first leg.
- Before/after `affected --list` (base xtask vs this branch, same tree): see the report json (`informational`).

## Open / not redone

- Review note 3 (not this story): classify.rs:403 and select.rs (`TrainClass::Image`) treat crates/libc-so/ and
  crates/libm-so/ as product crates by path literal, not crates/ld-so/. A follow-up could take those paths from the
  product manifests (`Image::own`).
- csys is counted for libc.a only; the ldconfig and localedef products are not modelled.

Next step: none. Land it after gate and plants are green.
