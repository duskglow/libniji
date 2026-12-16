# RELRO-STRPOOL-ERRNO-3 (docs/plans/RELRO-TABLES.md S1, review fix leg): handoff

Branch `task/relro-strpool-errno-3`, code head 3933cf590 (later commits: handoff only). Role: keke:~/w/n1.
The record of the change itself is handoff/RELRO-STRPOOL-ERRNO.md and -2.md; this leg fixes review
CR-RELRO-STRPOOL-ERRNO-2-R1 (the blocking point, note 1 and note 3, as the coordinator asked).

## Done

* Blocking 1: one relocation decoder. `xtask/src/so/checks.rs` has `Section` (with `holds`), `sections()`
  (the `readelf -SW` parser) and `dynamic_targets()` (RELR and RELA targets). `check_relocated_data` reads
  libc.so.6 once (one readelf, one file read), runs `relocated_data_errors(secs, targets)` and returns
  `relro_map(secs, targets)`. `check_libc_so` returns `(native, RelroMap)`; the release build in `so.rs`
  applies `relro_pages_errors(&map, LIBC_RELRO_PAGES)`, where it applied before (behaviour unchanged).
  `check_relro_pages` is gone.
* Note 1: the string-table bound fails closed: readelf exiting non-zero, or text with no member
  (`string_table_words` returns `None`), is an error; a count under `LIBC_RELRO_STRING_WORDS` fails with
  `lower ... to <n>`. Relocations naming a GLOBAL/WEAK symbol another archive member defines in `.rodata`
  are counted (rustc can share a constant across codegen units through such a symbol); local symbols stay
  per member. `readelf -SW` failing in `check_relocated_data` is an error too.
* Note 3: hot_text_bounds.tsv comments of DYN_RATIO and DYN_TRUE_BOUND give decision ids and current meaning.
* Step 0 (clippy + static on the inherited head): `relro-strpool-errno-3-step0` green.
* Unit tests extended (no new file): `relocated_data_errors_names_relocations_into_data`,
  `relro_pages_count_the_span_to_the_end_of_dynamic` (through the shared helpers),
  `string_tables_count_relocations_into_rodata` (under-bound, no-member and cross-member cases).
  Plants: handoff/RELRO-STRPOOL-ERRNO-3-plants.txt (7).

## Open / owed

* Notes 2 (pin the errno generator headers under spec/, errno-gen-check in static) and 4 (plants for a
  dropped row and the allowlist) are owed to S2, per the coordinator.
* #13004: 3 unattributed DYN_TRUE_BOUND pages; #13019: affected's products classification of the corpus
  targets (harness).

## Next step

Land S1. S2-S5 are their own stories; each lowers `LIBC_RELRO_PAGES` / `LIBC_RELRO_STRING_WORDS` (the
string bound now refuses to stay above the count).
