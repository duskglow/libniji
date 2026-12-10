# XTASK-TESTS-NEED-PRODUCTS: premise gone

Branch `task/xtask-tests-need-products`, cut from origin/next ff1a0bf92. Head: see the report JSON. The only files
added are this note, the plants file and the report. There is no code change.

## Premise (backlog #122(b), 11-21)

An xtask-only change ran `cargo test -p xtask` with no products, so in a fresh role the transcripts tests failed
because `target/niji-test/iconv` was missing. **This no longer holds on current next.** Two landed stories fixed it:

- AFFECTED-LAYOUT-ROWS / -2 (D-X.175, D-X.176). `xtask_test_split` sorts the xtask test targets and unit tests by
  what they read (`names_products`), not by a hand list. `builds_products` builds the products when the whole xtask
  suite runs and some target reads products, and the targets that read them run only after the build. This is
  step 1 of the brief.
- TRANSCRIPTS-SKIP-NO-ICONV (D-X.197). Outside a gate, a missing product prints `SKIPPED: <why>`. Inside a gate
  that built the products (`NIJI_PRODUCTS_BUILT`), a missing product fails the test.
- XTASK-RECORD-READERS (D-X.209). A records-only change selects only the record readers. None of them reads
  products, so no products are built (keke list output, `records/decisions/D-X/D-X.57.toml`).

## Evidence (keke)

- `xtask-tests-need-products-fresh`, rc 0. The role's tree was copied with no `target/`. Then
  `cargo xtask affected --files xtask/src/transcript/compare.rs --run` was run (an xtask-only change). Steps:
  products (cargo xtask so) ok 1091 s; xtask tests that run no products ok; xtask tests on the fresh products ok;
  xtask unit tests on the fresh products ok; static ok. SKIPPED lines: 0. In the same job, `--list` for a
  records-only change listed only reader filters and `affected_mode`, with no products step.
- `xtask-tests-need-products-plants`, rc 0. Four plants revert the fix, and all four were CAUGHT:
  `handoff/XTASK-TESTS-NEED-PRODUCTS-plants.txt`.
- `xtask-tests-need-products-gate`, rc 0. This is the direct gate on this branch, which changes handoff files only,
  so it selected 0 targets.

## Open / next

There is nothing to do. Do not redo the split; it is already content-based.
Not part of this story: on a cold role, "xtask tests that run no products" took 1892 s, in parallel with the
products build on 4 CPUs.
