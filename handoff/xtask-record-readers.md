# XTASK-RECORD-READERS: handoff (leg 1, WIP)

Branch `task/xtask-record-readers` (from origin/next e0eb6cee9). Role keke:~/w/n1 (sync with
`bash ~/src/liella-ops/tools/sync_role.sh --story XTASK-RECORD-READERS --base origin/next <worktree> keke n1`).
Decision D-X.209 (reserved through `ops reserve`; record written: records/decisions/D-X/D-X.209.toml).

## Done (code in xtask/src/affected.rs)
- `record_readers(texts)` scan + `RecordReaders {units, itests}`; `Selection::xtask_readers`, `Selection::xtask_narrowed()`
  (narrowed only while nothing sets `xtask_tests`). `Class::Records` no longer sets `xtask_tests`; it keeps
  `static`, plus test targets / crate libs that name the file.
- `--list` prints each narrowed filter / integration target with its reason; `--run` runs
  `cargo test -p xtask --bins -- <filters>` (label "xtask unit tests that read records/") and
  `cargo test -p xtask --test ..` for the integration targets; each after the products only if it may read them
  (`narrowed_products`); `builds_products` and reverse attribution (`selects`, `forward_runs`) know the narrowed set.
- Scan rules (doc comment on `RecordReaders`): items are fn/const/static at indent <= 4; string contents blanked
  (`blank_strings`) for items/identifiers; a read = records path not a comparison operand, or `"records"` bound /
  joined / in a `[..]` list (`names_records`); propagation: unqualified same-file name (`names_unqualified`) or
  `module::name` in the item / a `use` import in the file; `super::` from a child module; main.rs = `crate::`.
  Module-level selection for sources whose code reads directly; per-test filters elsewhere; integration targets that
  name records or a command whose main.rs arm reads.
- Tests added: `the_record_reader_scan_follows_helpers_and_skips_non_reads`, `blank_strings_keeps_offsets_and_code`,
  `a_record_beside_xtask_code_keeps_the_whole_xtask_suite`; `records_select_the_xtask_tests_and_static_not_full`
  updated (narrowed, reader modules present).
- Plants file: handoff/XTASK-RECORD-READERS-plants.txt (7 plants: one per reader module records/compat_ids/trace/
  layout, a helper-reached existing test (headers), a NEW reader test in kernel_index, a broken COMPAT record).

## Observed (before the last two fixes; not yet re-listed)
On D-X.57.toml the scan gave 19 unit filters (abi_prototypes::, abi_versions::, compat_ids::, layout::, oldname::,
precheck::, records::, records::check::, records::render::, trace::, plus single tests in bench, benchrows,
benchstage, headers) and 2 integration targets (affected_mode, transcripts). transcripts came from a false match
(`transcript::main` vs main.rs's own `main`), fixed by `names_unqualified`; re-list to confirm it is gone (it would
force a products build). `register` has no test that reads (its 1 test is not selected): the scan, not the note,
decides (condition 1).

## NOT yet done / exact next step
1. On keke (it was congested: slots queue ~15 min): `bash -s < t1.sh`-style run of
   `cargo test -p xtask --bins -- affected::tests::records_select affected::tests::a_record_beside
   affected::tests::the_record_reader_scan affected::tests::blank_strings affected::tests::forward`, then
   `cargo xtask clippy`, then `cargo xtask affected --list --files records/decisions/D-X/D-X.57.toml`. The code has
   never compiled after the last edits (blank_strings, names_unqualified, ScanItem.bare): fix compile/clippy first.
   Note `std::iter::repeat_n` needs Rust >= 1.82 (else use `repeat(..).take(..)`).
2. `cargo xtask static`; then jobs: gate `cargo xtask affected --run` (label e.g. xtask-record-readers-gate),
   plants `cargo xtask plants handoff/XTASK-RECORD-READERS-plants.txt --dir <new>` (label
   xtask-record-readers-plants), through `jobrun <label> <kind> -- ...` on keke.
3. --list replays (label xtask-record-readers-replays) of three record-only gates, before = the logged selection
   (~/logs/<label>.log on keke: "test: xtask unit tests (cargo test -p xtask)"), after = this branch:
   - heap-classes-1k-4k-gate: handoff/heap-classes-1k-4k.md handoff/reports/HEAP-CLASSES-1K-4K.json records/saturation/SR-89.toml
   - heap-growth-in-place-2-gate: crates/rt/src/heap.rs crates/rt/tests/heap_and_sync.rs handoff/heap-growth-in-place.md
     handoff/plants/HEAP-GROWTH-IN-PLACE.plants handoff/reports/HEAP-GROWTH-IN-PLACE.json records/decisions/D-3/D-3.31.toml
   - stdio-perf-followups-2-gate: crates/boundary/tests/s12_stdio_symbols.rs crates/core/src/printf.rs
     crates/legacy/src/stdio_compat.rs docs/release-notes.d/STDIO-PERF-FOLLOWUPS.md handoff/STDIO-PERF-FOLLOWUPS-2.plants
     records/decisions/D-12/D-12.35.toml
   (found by a scan of ~/logs/*gate*.log on keke for "a record or view input" without xtask/ files).
4. Measure the narrowed unit step's seconds vs the whole suite on the same host for the report (ruling #9761 asks
   for minutes saved on the next 10 record-only gates after landing: owe it).
5. Report json + hand-back (JOBS: gate, plants, replays).

## Left running (refused kill)
The leg-1 check script (scratch t1.sh: the 5 affected tests, `cargo xtask clippy`, one `--list`; writes /tmp/xrr-t1.txt,
/tmp/xrr-clippy.txt, /tmp/xrr-list1.txt, /tmp/xrr-t1.done on keke) was queued in keke slots at the end of leg 1. Stopping it
was refused: `ssh keke 'pkill -f "affected::tests::records_select" ...'`. If /tmp/xrr-t1.done exists, read those files
first (they test commit 49496a3bd); otherwise it may still hold a slot in the queue.
