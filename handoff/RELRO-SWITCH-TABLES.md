# RELRO-SWITCH-TABLES (RELRO plan S3)

Branch: task/relro-switch-tables (run 1); task/relro-switch-tables-2 (run 2, merged with next). Head: see the hand-back.

## Probe (step 1): no build flag
- A 20-line crate (`match` returning `&str`, `&[u8]`, a C pointer), built as libc is (pic staticlib, fat LTO, cgu 1,
  opt 3): LLVM's relative lookup table converter already runs. String matches became jump tables or
  `.Lswitch.table.*.rel` (32-bit PC-relative entries in `.rodata`). No codegen option changes the converter's limits.
- Shipped (release, fat LTO) libc link input at next 3188a16b9: most switch tables are already `.rel` (gai_strerror
  106 entries, clnt_sperr* 4 x 18, nss 2 x 14, ...). 8 stayed absolute (77 words): `niji_semctl4` x2, `shmctl` x2,
  `msgctl` x2, `__libc_sa_len`, psiginfo. All 8 are one idiom: `iter().find()` over a const keyed row table, which
  becomes a table of row addresses with NULL for a miss. The converter refuses NULL entries.
- The fast profile (thin LTO, not shipped) has many more absolute tables. Promoted (`.llvm.`) symbols are not local, so
  the converter skips them. Not measured further: the guards are release-only.

## Done
- `niji_kernel::strpool::c_ptr` (const): the const row-to-address decode. data.rs's `c_table` (used by `sys_siglist`,
  `_sys_siglist`, `sys_sigabbrev`, `h_errlist`) goes through it, so data.rs has no decode copy left. `Pool::addr` does
  not: it stays on `Self::TEXT`, since a generic instance may hold its own copy of the text and `addr` must give
  `get_c`'s address.
  The data.rs comment now says equal text, not always the same address, and that the tests compare texts.
- `niji_kernel::strpool::value_of(rows, key)`: a keyed lookup that copies the value out, so the compiler builds
  value tables. `__libc_sa_len`, ipc `shape` (semctl/msgctl/shmctl) and psiginfo's `code_text` use it.
- Pools: `HErrors` (hstrerror, and the exported `h_errlist` built from it), fmtmsg `Standard`, mnttab `Types`,
  catopen `Defaults`. Stay pointer arrays (ABI): `h_errlist`, `sys_siglist`, `_sys_siglist`, `sys_sigabbrev`,
  `sys_errlist` (exported objects programs index).
- Guard (D-X.1002 (c)): `LIBC_RELRO_SWITCH_TABLES`. The count of `.data.rel.ro..Lswitch.table.*` in the release link
  input must equal it. It is a ratchet, set to 5. `LIBC_RELRO_PAGES` 5 -> 4. `LIBC_RELRO_STRING_WORDS` 262 -> 206.

## Numbers (release build, keke, guard's map)
- RELRO span 0x3cf8 -> 0x3730 bytes (15,608 -> 14,128, -1,480). Pages 4 -> 4. Relocated words 890 -> 795 (-95).
- Third page: the span must be <= 12,288 bytes. That is 1,840 more bytes than now, and this story's tables cannot give
  them. It is S5 (start-up tables, with start-up counts); coordinator ruling #13139.
- `DYN_TRUE_BOUND` and the DYN_RATIO rows are unchanged: no RELRO page is saved, so no start fault is saved.

## Not done / next step
- 5 switch tables that were relative or absent in the baseline turned absolute in this build (inlining moved). Each
  has a NULL entry, the same cause: `trust_report::report_refused` (3 entries), and 4 instances inside
  `catalog::variants::each` (13 entries, NULL at 6 = `LC_ALL`: a match on the category number with no `LC_ALL`
  arm, reached through intl `resolve`/`translate_unresolved` and locale `in_dir`). Next: give those matches a value
  for every arm (or a pool index), then lower `LIBC_RELRO_SWITCH_TABLES` to 0.
- A static check against a second row decode outside strpool was not added (not cheap in this run's budget).

## Run 2 (RELRO-SWITCH-TABLES-2): merge with next
- Merged origin/next (RELRO-GUARD-PACKAGE-BUILD-2 had landed `RatchetMode` / `NIJI_LAYOUT_RATCHETS` in the same files).
  Kept both. The switch-table count is exact for the pinned toolchain like the string-table count, so
  `switch_table_errors(text, bound, mode)` returns `Ok(Some(warning))` under `report` and the error under `enforce`;
  `check_string_tables` returns the words and one warning per ratchet off its bound; `check_string_ratchet` prints each.
  D-X.1002: (c) kept; the report-mode paragraph covers (a), (b) and (c).
- Doc comments fixed: tools/deb/build.sh (not debian/rules) defaults the variable to `report`; `Enforce` = unset,
  empty or `enforce`.
- Test: `string_tables_count_relocations_into_rodata` checks the switch-table count under both modes (over and under).
  Plant: handoff/RELRO-SWITCH-TABLES-2-plants.txt. The combined warnings list in `check_string_tables` (readelf on the
  real archive) has no unit test; the release `cargo xtask so` (counts job) runs it under `enforce`.
- Do not redo: the merge and the resolution. Next step is unchanged (the section above): give the matches in
  `trust_report::report_refused` and `catalog::variants::each` a value for every arm, then lower
  `LIBC_RELRO_SWITCH_TABLES` to 0.
