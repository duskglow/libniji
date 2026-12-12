# TRUST-VERDICT (TF-1 of TRUSTED-FILES-DESIGN)

Branch task/trust-verdict. Plants file: `handoff/TRUST-VERDICT-plants.txt` (21 plants, one per clause/bound, plus the trust-open check and its data row).

## Done
- `crates/ld/src/trust.rs`: pure `verdict(kind, &Facts, Who)`: type, owner (root / real user unless secure / lazy loader owner), `mode & 0o022`, per-kind size bounds. 7 unit tests.
- `exec_list::trusted` folded in (`exec_stack.rs` uses `trust::dir_trusted`, `file_trusted`). Behaviour change: execstack fragments over 1 MiB are ignored.
- `crates/boundary/src/ld/trusted.rs`: `open_trusted(kind, path, who) -> Absent | Ignored(reason, id) | Mapped(view, id)`; dead code until TF-3/5/6 switch readers. Empty file is Absent.
- `xtask static` check `trust-open` (`xtask/src/trust_open.rs`, `.tsv` rows: entry.rs 2, image.rs 1, trace.rs 1 (user-named `--list` program, permanent), locale.rs Mapper impl 1). static ok, clippy ok.
- D-X.254 record in plan/07-decisions/x-implementation-decisions.md (R1).

## Decisions in force
Owner R1-R6 (12-12). Loader-owner source (`Who::loader_owner`) is the caller's closure; TF-3 supplies it. Differences row is TF-4's.

## Not redone / next
Jobs: trust-verdict-gate, trust-verdict-plants (on mei, role s2). Read results; fix any survivor; then handback-check. Cost: none (no reader switched); no counts.

## Leg 2 status (head e1e0edbb0)
Gate 1 red on one xtask test (trust_open must be in XTASK_AUDITS): fixed. Plants 1: 5 size-bound plants survived (test read bounds from the code): fixed with size_bounds_table. Jobs now running on mei: trust-verdict-gate2, trust-verdict-plants2 (22 plants). Next: jobwait both; fix any red; write handoff/reports/TRUST-VERDICT.json (jobs: trust-verdict-gate2, trust-verdict-plants2; impact: coverage/none, cost none); ops handback-check; hand back with JOBS line.

## Leg 3
gate2 and plants2 green (rc 0). Report written. Hand back.

Final: head 13a00b74d; jobs trust-verdict-gate4, trust-verdict-plants5 green; decision is record D-X.254.
