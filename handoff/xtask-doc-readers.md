# XTASK-DOC-READERS: handoff

Branch `task/xtask-doc-readers` (from origin/next f05720426); code head 7264a2832 (later commits: handoff/ only).
Role mei:~/w/s1. Decision D-X.219 (records/decisions/D-X/D-X.219.toml). Ruling: #10033 (coordinator answer to flag
#10235): yes, #9761 extended to docs read by code and data inputs, on its two conditions.

## What the change does (xtask/src/affected.rs)
- `path_readers` (rule 2, docs): when no test target and no crate source names the file and some xtask source does,
  `file_readers` runs the D-X.209 scan with "names the path" (`names_path`) and selects only those tests (reader
  modules whole, tests reaching a reader through a helper, integration targets naming it or running a reading
  command). No `cargo test -p xtask`.
- Kept: a crate reader (test target or crate source) keeps the old selection (that reader plus the whole suite); a
  scan that finds no test keeps the whole suite; any other whole-suite rule wins; FULL train runs everything.
- `record_readers` is now `reader_scan(texts, read_by, what)`; `RecordReaders` renamed `XtaskReaders`, with `merge`
  (records and docs readers are joined; `Selection::records_scanned` runs the records scan once).
- Step labels: "xtask unit tests that read the changed files" / "xtask integration tests that read the changed
  files" (were "... that read records/").
- Not narrowed: readers reached only through a `TOOL_REACH` row (they go through `readers_of`, whole suite).

## Evidence
- Replays (`cargo xtask affected --list --files <f>`), before: each of docs/RELEASE-NOTES.md,
  spec/tools/header_check.py, spec/tools/table_keys.tsv, plan/headers-inventory.tsv selected
  "xtask unit tests (cargo test -p xtask)". After: RELEASE-NOTES 6 unit filters (oldname::, release_notes::, 4
  precheck fixture tests); header_check.py 3 (headers::slices::s12::, plants::, precheck::); table_keys.tsv 5;
  headers-inventory.tsv 5 + `--test header_p2_fixed_rows`. Also docs/codemap/symbols.tsv (32 filters +
  `--test affected_mode`) and tools/probe/probe (`--test probe_client` only).
- Narrowed step on mei (plants baseline, `affected --run --files docs/RELEASE-NOTES.md`): 74.4 s, including the test
  build; the whole suite is 10-25 min a gate.
- Plants (handoff/XTASK-DOC-READERS-plants.txt): 6/6 CAUGHT, two end to end through the narrowed run (broken
  oldname reader; a new test in table_keys naming the file).

## Jobs (mei ~/logs)
- `xtask-doc-readers-precheck` GREEN, `xtask-doc-readers-gate` rc 0 (682 s), `xtask-doc-readers-plants-2` 6/6.
- Superseded: `xtask-doc-readers-plants` (2 WARN-NO-MSG: msg regex order, and an insertion before inner doc comments).

## Open / next step
- Brief step 3 second half: the xtask step seconds on the next 5 gates this narrows, vs the per-host medians
  (keke 25.3 min). Needs landed gates: grep the gate logs for "xtask unit tests that read the changed files".
- Not to redo: the scan design (D-X.209) and the ruling.
