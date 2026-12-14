# LOCALE-FILES-TRUST handoff (TF-5), leg 2

Branch task/locale-files-trust-2 (stacks on task/locale-files-trust).

Done (review CR-LOCALE-FILES-TRUST-R1, five blockers):
- One shared open: crates/boundary/src/trusted.rs (`open_judged`: non-blocking open, fstat, judge, map; `report_ignored`). `ld::trusted::open_trusted` wraps it with the loader's view mapper. It could not stay in `ld/` as written: `ld` is the ld.so product's feature and libc.so does not compile it.
- `niji::trust_report` owns the second verdict (real user, overflow ID): `second_verdict`, `refused_stands`, `unmapped_owner` (moved out of `niji::time`; the zone reader calls them there).
- Glue::map(path, locale): `true` (archive, category files, LOCPATH: `Source::file`) goes through `open_judged`; `false` (`Source::alias_file`, charmaps via `file_or_error`) is the old plain map, not judged (design F7/F9). One allow-list row stays for that plain `impl Mapper for` (permanent).
- Mapping failure of a trusted file is ENOMEM (`Opened::Unmapped`), as before; open, fstat failure or empty: ENOENT.
- `Mapper::rejected(path, id)`: the malformed report is keyed on the identity recorded for the mapped file.
- Tests: `locale_files_take_the_verdict` in locale_ctype_l.rs (FIFO, 0666 plain map not judged; the other-owner half runs only as root, the real-user fallback only as non-root); `a_file_that_is_no_locale_file_is_absent_and_reported` in locale_data.rs; plants handoff/LOCALE-FILES-TRUST-plants.txt.

Not done / open: no iconv_open-level test of a 0666 charmap (the charmap directory is a fixed system path; the Glue-level plain map is tested instead). No setlocale before/after counts. D-X.253 record not written. `handoff` of the D-X.253 note in `trace` stays report-only.
