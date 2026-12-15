# LOCALE-FILES-TRUST-4 handoff (TF-5, leg 5)

Branch task/locale-files-trust-4 (stacks on task/locale-files-trust-3), head recorded in handoff/reports/LOCALE-FILES-TRUST-4.json.

Done (the two blockers of review CR-LOCALE-FILES-TRUST-3-R2, nothing else):
- One shared report. `niji::trust_report::report_refused` is the one report of a refused file; `refused_stands`
  (zone reader, now also the locale reader's judge in `locale.rs::map_trusted`) and `Glue::rejected` (reason
  "malformed") call it. The locale reader no longer has its own verdict / second verdict / reportable / report copy.
- The `LD_DEBUG=trust` line works: `report_refused` reads `LD_DEBUG` from `/proc/self/environ` only when a refusal is
  reported and the process is not secure, with the scanner the loader uses (`EnvValue`, `debug_asks_for`), which moved
  from niji-ld to `niji_trust::env` (niji-ld re-exports it). The zone reader gets the line too.
- Test: `refused_locale_files_are_reported_once_each` in crates/boundary/tests/s07_locale_symbols.rs: a child with a
  0664 and a malformed locale file; exactly one `niji:` line per file (file and "writable by group or others" /
  "malformed") under `LD_DEBUG=trust`, none without.
- Plants (handoff/LOCALE-FILES-TRUST-4-plants.txt): 5 CAUGHT, 1 EQUIVALENT (trust-debug-secure: `report_in` guards
  `secure` itself). `locale-reject-key` is now CAUGHT (not a survivor). The older `locale-report-off` plant's text no
  longer exists (the report moved into `report_refused`); `locale-refusal-report-off` replaces it.
- Release note docs/release-notes.d/LOCALE-FILES-TRUST-4.md.

Gate: the first two gates (16G) were killed with rc 143 at the memory cap (peak about 16.5 GB; the first also ran
beside the plants): no test failed. gate3 with `~/bin/gate 28G` is green. Use 28G for this story's gate on keke.

Not done (the review's non-blocking notes, outside "no other change"): the `Mapper::map` `locale: bool` and path-suffix
`trust_kind`; fixture-mode helpers duplicated in ten places; the `AT_FDCWD` duplicate; a history comment in
ld/trusted.rs:12. No D-X.253 record. No setlocale before/after counts.

Do not redo: the above. Next step: none for the blockers; the notes above are for a cleanup story.
