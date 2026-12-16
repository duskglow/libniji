# RELRO-STRPOOL-ERRNO-2 (docs/plans/RELRO-TABLES.md S1, gate leg): handoff

Branch `task/relro-strpool-errno-2`, code head 2f0d1d081 (later commits: handoff only). Role: keke:~/w/n1.
The record of the change itself is handoff/RELRO-STRPOOL-ERRNO.md; nothing in the code changed in this leg.

## Done

* Direct-tier gate `relro-strpool-errno-2-gate` under `~/bin/gate 24G` (peak 20G): 35 of 36 suites ok,
  14739 passed, 167 conformance passed; 2 failed: niji-products::text `printf_corpus_products` and
  `regex_corpus_products`, both "the products are missing: run `cargo xtask so`" in the plain
  `test -p niji-products` step; the `(products targets)` step passed.
* Cause (harness, not this change): `affected`'s first-pass split classes the area binary `text` as needing
  no products, because the products scan reads the target's own files and the corpus tests reach
  `target/niji/libc.a` through `#[path]` `core/tests/support/corpus.rs`. Earlier runs had stale products
  in the role. trust-mseal-3-gate shows the same two failures. Flagged #13019.
* Both targets alone, products present: `relro-strpool-errno-2-printf_corpus_products`,
  `-regex_corpus_products`: 1 passed each.
* Plants: relro-strpool-errno-plants3 (7 of 7 caught) on 2f0d1d081, the same code.

## Open

* The xtask fix (follow `#[path]` includes in the products scan, or mark the corpus targets as products
  targets) is its own story.
* #13004: 3 unattributed DYN_TRUE_BOUND pages, noted, not chased here.

## Next step

None for S1. S2-S5 are their own stories; each lowers `LIBC_RELRO_PAGES` / `LIBC_RELRO_STRING_WORDS`.
