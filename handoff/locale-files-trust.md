# LOCALE-FILES-TRUST handoff (TF-5)

Branch task/locale-files-trust, head d54302ab7 (pushed). Role keke:~/w/n2 synced to it.

Done: Glue::map (boundary/src/locale.rs) runs the shared verdict (kinds locale-archive, locale) on its existing fstat; ignored -> ENOENT (locale not installed, setlocale NULL); owner/mode refusal reports once via core::time::refused_stands (the former refused_zone_stands, now takes the kind). Malformed archive/category (bad magic, header offsets, bad category image) reports "malformed" once through new Source::rejected / Mapper::rejected hooks. Tests: crates/boundary/tests/locale_files_trust.rs (map outcomes), time_load.rs locale_file_refusal_is_reported_once (record counts via Faulty sendto). Both pass on keke; `cargo xtask clippy` clean.

Running (labels): locale-files-trust-gate, locale-files-trust-plants (plants file handoff/LOCALE-FILES-TRUST-plants.txt, dir /dev/shm/claude/LOCALE-FILES-TRUST/plants-1).

Known gaps to state in the hand-back: the "malformed" record itself (bad magic / out-of-range header, one record each) is not counted by a test (needs /dev/log redirected in a mount namespace; Glue::rejected is unproven beyond compiling). The other-owner map case runs only as root (prints a skip). No setlocale-row counts taken yet.

Next steps: `~/bin/jobwait locale-files-trust-gate locale-files-trust-plants` on keke; fix findings; measure setlocale rows (`cargo xtask bench --compare --counters` on setlocale rows, user instr only, compare against origin/next); run `cargo xtask static`; optionally add a mount-namespace test for the malformed records (unshare -r -m is a standing yes); add docs/release-notes.d/LOCALE-FILES-TRUST.md; record D-X.253 only if not yet written; write handoff/reports/LOCALE-FILES-TRUST.json; `ops handback-check`.
