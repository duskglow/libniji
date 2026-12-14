# LOCALE-FILES-TRUST handoff (TF-5)

Branch task/locale-files-trust. Code in Glue::map (boundary/src/locale.rs): shared verdict (kinds locale-archive, locale) on the existing fstat; ignored -> ENOENT (locale not installed, setlocale NULL); owner/mode refusal and malformed archive/category reported once. Tests: crates/boundary/tests/locale_files_trust.rs, time_load.rs locale_file_refusal_is_reported_once. Release note docs/release-notes.d/LOCALE-FILES-TRUST.md.

Proof: gate locale-files-trust-gate-2 green (first gate failed only on a missing trace line, fixed); plants locale-files-trust-plants green; clippy clean; static trace fixed (the remaining D-X.253 note is report-only).

Gaps: malformed-record report not counted by a test; other-owner case runs only as root; no setlocale before/after counts (cache-answered rows never reach Glue::map; a first-load count needs a merge-base baseline build, not done); D-X.253 record not written.
