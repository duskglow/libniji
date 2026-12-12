# GATE-PASS2-PRODUCTS-ONLY: products-table tests run in pass 1 only (D-X.259)

Branch `task/gate-pass2-products-only` (leg 1); `task/gate-pass2-products-only-2` (leg 2, stacked on it). Head: see
`handoff/reports/GATE-PASS2-PRODUCTS-ONLY-2.json`. Role keke n2.

## What changed (leg 1)

- `xtask/src/products_table.rs`: `MARK = "_products_table"` and static check `products-table`. (1) A test named
  `*_products_table` may call only the table helpers of `crates/boundary/tests/products/mod.rs` (`TABLE_HELPERS`), as
  `products::h(` or imported under its own name, plus `assert*!`/`format!` and string methods. (2) A test of an
  `sNN_*_symbols.rs` file whose calls are all of that kind must carry the mark. (3) Each table helper, through every
  function of the module it calls, may start only `readelf`/`nm` and reach no `crate::`/`super::`.
- `nextest::products_table_term()` = `test(/_products_table$/)`, in `pass1_filter` and `pass2_filter`.
- `s10_math_symbols.rs`: 156 tests renamed `<name>_products_table` (list in leg 1's commit 10c934c87 and the
  report). Pass 2 of s10 went from 183 tests to 27 (46.9 test-s on leg 1's gate).
- Records: D-X.161 amended (MALLOC_PERTURB_, D-X.137); D-X.259 new.

## What changed (leg 2: review CR-GATE-PASS2-PRODUCTS-ONLY-R1, blocking 1)

- The second lexer and fn splitter in products_table.rs are deleted. plants/reach.rs's splitter (`split`, `attr_of`,
  `Func`, `Items`) moved to `xtask/src/rustitems.rs` on `rustlex`. Its logic is unchanged; it now returns byte and
  body-token ranges and the item text. reach.rs applies `names_products` itself, and `split_every_test` keeps reach's
  old error for a test the split cannot read (now counted as `Items::unread_tests`, not an Err inside `split`).
- products_table reads tokens from that split. A file the lexer or split refuses is a check failure, not a skip. A
  file whose text holds the mark may hold no unread test (a macro-made one). `s16_nameservices_symbols.rs` has
  macro-made tests (`query_tests!`) and no mark, so only its plain tests are held to rule (2). Only files holding the
  mark and symbols files are split, and marks are counted in the same pass (`marked()` and its second tree walk are
  gone). A renamed import (`a as b`) is no longer a helper (a review note).
- Tests: `raw_identifiers_and_nested_comments_hide_no_later_test` (raw identifier then `Command::new`, a nested
  comment with a brace, then two more tests, all still checked; unlexable input; macro-made tests beside the mark),
  plus a renamed-import case in the existing marked-test test. D-X.259 says what the scan rests on.
- Plants: `handoff/GATE-PASS2-PRODUCTS-ONLY-2-plants.txt`, 8 (including a marked test that spawns after `r#x`).

## Open / next

- Review notes not done (out of this leg's scope): the scan reads `crates/*/tests` only, but the pass-2 term drops
  `*_products_table` in any binary (a unit test in `src/` with that name is unchecked). With the mark prefilter,
  widening `test_sources` to `crates/*/src` and `xtask/src` is cheap. Also, `helper_problems` does not follow
  `T::f(` paths or method calls into impls.
- The interposed suite still runs marked tests in its targets (none today). GATE-HALF-REPEATED-TESTS F3 is untouched.
- Do not redo the scan by hand: `cargo test -p xtask --bin xtask products_table` lists any test to mark.
