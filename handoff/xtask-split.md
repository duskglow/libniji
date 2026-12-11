# XTASK-SPLIT: xtask's largest files become modules

Branch `task/xtask-split`. Code head: a59f71d5d (the commit after it records only this hand-off).

## What was done

Leg 1: the five largest xtask files split into a parent (entry points, shared constants, the module list) and one
child module per job; each file's unit tests moved to `<module>/tests.rs`. Code moved unchanged: items the parent or
a sibling uses got `pub(super)` (an existing `pub(super)` became `pub(crate)`), every child starts `use super::*;`, the
parent glob-imports each child.

| file (lines before) | parent after | children |
|---|---|---|
| affected.rs (9,319) | 532 | repo, select, classify, readers, reach, output, run, reverse, tests |
| so.rs (5,953) | ~795 | version, tag, archive, checks, ld, utils, nonshared, libm, tests |
| plants.rs (3,362) | 813 | judge, parse, exec, copies, tests (reach, reset existed) |
| bench.rs (3,308) | 573 | build, stress, rows, compare, counts, limits, tests |
| headers.rs (2,201) | 357 | tables, emit, files, tests (the older children stay) |

Leg 2 (0eed943e4, a59f71d5d):
- `affected/readers.rs`: the reader scan follows top-level glob imports (`glob_scopes`: a file names bare what its
  globs reach, to any depth; other modules reach a part's item through an ancestor that glob-imports it; a reading
  part, or a split `tests.rs`, gets the parent's filter `<m>::`). `names_file`: code naming `xtask/src/<m>.rs` reads
  every `xtask/src/<m>/` file (readers_of, path_readers, file_readers).
- `benchrows.rs`: FULL triggers name `xtask/src/bench/` (leg 1 had only added `so/`): a bench part escalates as bench.rs.
- 19 `tests = [...]` entries in 10 decision records (D-X.85, 96, 97, 210, 212, 214, 215, 216, 219, 224) named the old
  root file; each now names the file holding the test (`cargo xtask static` records check).
- Tests: `the_record_reader_scan_sees_a_split_module_as_one_scope`, `a_split_module_part_is_named_by_its_root_file`,
  `a_split_module_part_selects_as_its_root_file` (both tiers, 5 parts), `remap::the_static_check_reads_every_product_build_source`,
  benchrows' FULL test extended with a bench/ and a so/ file. All pass on keke; clippy -p xtask --all-targets clean.

## Selection comparison (before next 1ff4cfa16, after 0eed943e4; `affected --list --files <f>`)

SAME for all 10 samples (strlen.rs, bench.rs, plants.rs, so.rs, csys version.c, docs/plants.md,
records/compat/COMPAT-1.toml, affected.rs, headers.rs) and each new-directory file equals its root (bench/compare.rs,
plants/judge.rs, so/ld.rs, affected/repo.rs, headers/emit.rs). COMPAT-1.toml: 21 unit-test filters + 2 integration
targets before and after, filters identical; only the bracketed reasons name the new files.

## Code health (measure.py of CODE-HEALTH-BASELINE, xtask src)

Before (next 1ff4cfa16) / after: files over 2,000 code lines 4 / 0 (largest 7,199 / under 1,100); long lines
4,114 / 3,492; long functions 33 / 33; branchy 71 / 72. The prototype skipped headers.rs before (its marker list
holds `@@generated`), so code lines 41,825 / 43,000 and the +1 branchy are headers being measured, not growth.

## Jobs (keke, role r2), started on a59f71d5d at 04:56Z

- `xtask-split-gate2`: `cargo xtask affected --run` (direct; FULL is the train's, coordinator #10540).
- `xtask-split-plants2`: `~/work/XTASK-SPLIT/plants.txt`, 10 plants, one per rule changed to module form
  (scan scope, parent filter, ancestor home, root alias, XTASK_AUDITS, STATIC_CHECKERS, IMAGE_TOOLS, ld.so link
  text, remap sources, benchrows bench/). More than 8 because each is a separate rule the split touched.
- `xtask-split-precheck3` (SUPERSEDED as a job: rc 3, no red, waiting only on the two jobs above): head ok, clippy ok,
  static ok (precheck2 was red only on the 19 cites, fixed).

## Exact next step

Read the three logs. A plant that SURVIVES: its test does not reach the rule; extend that test. A gate red in a
direct test: fix. Then hand back COMPLETE.

## Later

- Break up `bench::run` (329 lines), `so::run_so_only` (250), `plants::run_copy` (276),
  `affected::run::run_selection` (199): one function per change with its own plants.
- Comments in moved code were not rewritten (they move with their code).
- measure.py's `@generated` test should look for the marker line, not any mention (CODE-HEALTH-TOOL).
- Do not redo the split: the spec files and the splitter were one-off scratch tools.
