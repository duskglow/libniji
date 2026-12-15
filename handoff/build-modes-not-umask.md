# BUILD-MODES-NOT-UMASK (known-red #152)

Branch `task/build-modes-not-umask`. Role mei:~/w/s1 (umask 0002); gate and plants run with an explicit `umask 0002`.

## Decisions in force
- Products: `xtask/src/product_modes.rs::settle` sets every entry under `target/niji` by content: ELF ET_EXEC/ET_DYN
  and `#!` scripts 0755, all other files (archives, `.o`, data) 0644, directories 0755, links untouched.
  `so::build_so_only` now takes the product lock and runs `settle` after `build_so_locked` returns, so it covers
  all three ways products arrive (fresh build, product-cache restore, import). No individual writer chmods.
- Fixtures: `crates/core/tests/support/scratch.rs` has `write_system_file` (0644) and `system_modes` (tree: 0755/0644).
  These tests did write-then-chmod themselves and use it now: time_load, zone_load_alloc, aio_engine, nscache,
  preload, search_cache. `crates/ld/tests/cache_binding.rs` still writes its loader caches and sets 0644 itself, in
  two `put` closures (not migrated: they already set the mode). The fixtures that had no mode at all now use it too: hot_text_products locale archive,
  cache_write niji.cache, and localedef output in the three `compile_locale_atomic` copies.
- Proof: `deb_symbols_products::no_product_is_group_or_other_writable` checks the gate's real `target/niji`.
  The xtask unit test `product_modes::tests` covers the content rule.

## Open / not done
- `target/niji/{native,rust,rust-test,bench}` (written by other commands) are set only at the next `xtask so`.
  They are not loaded by set-ID tests. If that matters, call `product_modes::settle` at the end of those commands.
- No static check stops a new test from writing a trusted fixture with a bare `fs::write`. A possible follow-up:
  a policy check that flags `fs::write` followed by `set_permissions(.., 0o644)` in `crates/*/tests`.
- The three `compile_locale_atomic` copies are duplicates (not merged here).

## Next step
Gate (build-modes-not-umask-gate3, umask 0002), plants (plants3: 3/3 caught) and a umask 0022 run (build-modes-not-umask-u022) are green on the code head. On landing, close #152:
`ops team close 152 "fixed by BUILD-MODES-NOT-UMASK: products and fixtures get explicit modes"` once it lands.
