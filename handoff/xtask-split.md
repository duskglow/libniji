# XTASK-SPLIT: xtask's largest files become modules

Branch `task/xtask-split`. Code head: d6d92a19a4ca (the commit after it records only this hand-off).

## What was done

The five largest xtask files are split into a parent (entry points, shared constants, the module list) and one
child module per job; each file's unit tests move to `<module>/tests.rs`. Code moves unchanged: items the parent or a
sibling uses get `pub(super)` (an existing `pub(super)` becomes `pub(crate)`), every child starts `use super::*;`, and
the parent glob-imports each child.

| file (lines before) | parent after | children |
|---|---|---|
| affected.rs (9,319) | 532 | repo, select, classify, readers, reach, output, run, reverse, tests |
| so.rs (5,953) | ~795 | version, tag, archive, checks, ld, utils, nonshared, libm, tests |
| plants.rs (3,362) | 813 | judge, parse, exec, copies, tests (reach, reset existed) |
| bench.rs (3,308) | 573 | build, stress, rows, compare, counts, limits, tests |
| headers.rs (2,201) | 357 | tables, emit, files, tests (the older children stay) |

Rules that named one file now name its module (a file in the new directories selects what its root file did):
`affected::classify::in_xtask_file` is used by the own-module (`XtaskOwn`), audit-module (`XTASK_AUDITS`),
static-checker and image-tool rules, the ld.so-link text check reads every `so` file, the sample paths of
`affected/tests.rs` stay out of the reader scan, `remap`'s static check reads every file of the `so` module, and
`benchrows` names `xtask/src/so/` beside `so.rs`. The `csys_deps.rs` text include stays in `so.rs` (the tests call it).

## Code health (measure.py of CODE-HEALTH-BASELINE, xtask src)

Before (next 1ff4cfa16) / after: xtask files over 2,000 code lines 4 / 0 (largest 7,199 / under 1,100); long lines
4,114 / 3,492; long functions 33 / 33; branchy 71 / 72. Code lines 41,825 / 43,000: the prototype skips a file whose
head names `@generated`, and headers.rs's marker list (`@@generated`) made it skip all of headers.rs before; split,
its code is measured (also the +1 branchy). Functions were moved, not changed, so the function signals are unchanged:
breaking up `bench::run` (329 lines), `so::run_so_only` (250), `plants::run_copy` (276) and
`affected::run::run_selection` (199) is the next step, one function per change with its own plants.

## Verified so far

- `cargo clippy -p xtask --all-targets -D warnings` (keke): the bin compiled clean; the one test-target error
  (`depfile_paths`, the include) is fixed in the second commit; no clean run on the final head yet.
- Records: `cargo xtask precheck` (job xtask-split-precheck, head 774651e84) flagged 20 decision records citing tests
  by the old file; each cite line now names `xtask/src/<m>/tests.rs` (fix_records from that log). Not rechecked.
- Selection, `cargo xtask affected --list --files <f>`, before (next) / after (774651e84), 9 samples plus a file in
  each new directory: SAME for strlen.rs, bench.rs, plants.rs, so.rs, csys/src/version.c, docs/plants.md,
  affected.rs, headers.rs, bench/compare.rs (= bench.rs), plants/judge.rs (= plants.rs), affected/repo.rs.
  DIFFERENT (fewer selected, must be fixed before landing):
  1. `records/compat/COMPAT-1.toml`: 21 unit-test filters + 2 integration targets before, 12 + 1 after. The record
     reader scan (`affected/readers.rs::reader_scan`) resolves an unqualified call only inside the same file
     (`g == m` / `*g == k`) and gives a reader file's unit tests the filter of that file's own module path. After
     the split the tests (`<m>/tests.rs`) and the helpers they call (`run`, `reserved_decisions`, ...) sit in
     sibling files that see each other through `use super::*` and the parent's `use self::<c>::*`.
  2. `so/ld.rs` and `headers/emit.rs` lose "its readers": `path_readers` finds files naming the changed path
     literally; affected names `xtask/src/so.rs` and precheck names `xtask/src/headers.rs` for the whole module.

## Exact next step

1. In `affected/readers.rs::reader_scan`, treat the files of one split module (`xtask/src/<m>.rs` and
   `xtask/src/<m>/*.rs`, same `xtask_module`) as one scope for unqualified names, and give a reader child's unit
   tests the filter `<m>::` (its tests live in `<m>::tests::`). More tests, never fewer, as the scan's doc says.
2. In `path_readers`, a text naming `xtask/src/<m>.rs` also reads every `xtask/src/<m>/` file (`in_xtask_file`).
3. Sync, `cargo xtask precheck` (records and clippy green), rerun the selection comparison
   (scratch sel-after.sh; the before log is the first leg's job `xtask-split-sel-before`), then the direct gate
   (`cargo xtask affected --run`; for so/affected it is the xtask bounded set, FULL is the train's: coordinator
   #10540) and plants: one plant per rule changed to module form (in_xtask_file in XTASK_AUDITS, STATIC_CHECKERS,
   IMAGE_TOOLS; remap's so_sources; the reader-scope fix).

## Later

- The long functions above (see the list); comments in moved code were not rewritten (they move with their code).
- The measure tool's `@generated` test should look for the marker line, not any mention (CODE-HEALTH-TOOL).
- Do not redo the split: the spec files and the splitter were one-off scratch tools.
