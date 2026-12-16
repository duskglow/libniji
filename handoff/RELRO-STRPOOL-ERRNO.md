# RELRO-STRPOOL-ERRNO (docs/plans/RELRO-TABLES.md S1): handoff

Branch `task/relro-strpool-errno`, head: see the latest commit on the branch. Role: keke:~/w/n1 (Zen 1).

## Done

* `niji_kernel::strpool` (D-X.1001): `str_pool!(Name = SRC)` over a `const [&str; N]` (read only at build time; `""`
  is an absent row) gives `Pool::TEXT` (one `&str`, each string NUL-terminated, `.rodata`) and `Pool::ROWS`
  (`(u16 offset, u16 len)`); `get`/`get_c` read a row; `strpool::mismatch` is the run-time readback check.
* T2: `cargo xtask errno-gen [--check] [--uapi <dir>]` (new; the tree had no generator) writes errno_list.rs from the
  UAPI headers (keke has them in /usr/include). Constants unchanged byte for byte; the names are now `NAME_SRC` plus
  the `Names` pool; `Errno::name` is a direct index; new `Errno::name_c`.
  Bootstrap note: xtask links niji-kernel, so a generator change that breaks errno.rs needs the old errno.rs to build
  xtask once (done in this run; not needed again).
* T1: diag.rs keeps only `DESCRIPTION_SRC` (the `Descriptions` pool); names come from the kernel's pool, `"0"` for 0
  (D-2.16). Callers unchanged.
* Guard (D-X.1002, amends D-X.224) in xtask/src/so/checks.rs, called from so.rs in the release branch beside the GOT
  check: (a) `check_relro_pages`: RELRO span from the first relocated page to the end of `.dynamic` <=
  `LIBC_RELRO_PAGES` (6); (b) `check_string_tables`: `.data.rel.ro` input sections with >= 8 relocations into
  `.rodata*` (via section or symbol), outside `STRING_TABLE_ABI`, hold <= `LIBC_RELRO_STRING_WORDS` (629) words.
  Deviation from the brief, recorded in D-X.1002: the pending S2-S5 tables are rustc-anonymous with build-hashed
  section names, so they are held by a word-count ratchet, not a list by name; the named ABI objects are allowlisted
  by name.
* Tests: strpool/errno/diag readback for all rows; xtask `relro_pages_count_the_span_to_the_end_of_dynamic` (crafted
  RELR) and `string_tables_count_relocations_into_rodata` (the allowlist, symbol-resolved targets); errno_gen parse.
  Plants: ~/work/RELRO-STRPOOL-ERRNO/plants.txt on keke (6 plants).

## Measured (full profile, keke, Zen 1)

| | before (next 6818c6cea) | after |
|---|---|---|
| RELRO span (`.data.rel.ro` start to `.dynamic` end) | 0x543000-0x54a0d8, 28,888 B | 0x542000-0x5473d0, 21,456 B |
| RELRO pages (faults per dynamic start) | 8 | 6 |
| string-table sections / words (>= 8 relocs into .rodata) | 33 / 1,026 | 31 / 629 |

Before/after products: keke ~/work/RELRO-STRPOOL-ERRNO/{before,after}/.

## Open / next step (exact)

1. Read keke jobs `relro-strpool-errno-gate`, `-plants`, `-startup`. In `-startup`'s log check that `so:` printed the
   two D-X.1002 lines (`RELRO spans 6 pages`, `string tables ... 629`); the dev run's grep showed neither, so confirm
   the release branch of so.rs reaches them (if the product cache served the build, rerun with the cache off).
2. `DYN_TRUE_BOUND` (crates/core/tests/data/hot_text_bounds.tsv, `=52/50`): lower by the pages saved per the
   measured count of hot_text_products in both profiles; tighten `DYN_RATIO/{true,locale,tool}` to the measurement.
3. ls, sed, gawk `--version` (en and C), 5 runs median, `perf stat -e page-faults`, and libc's writable-mapping fault
   map, on Zen 1 and Skylake-SP (expected 11 -> 9 libc pages).
4. strerror read path: instructions per call before/after/glibc (no bench row exists; a counted loop of
   `strerror(2)` static-linked to before/after libc.a, or a cbench row). Plan expects +1 to +2.
5. Not redo: the survey (counts above); the generator bootstrap.
