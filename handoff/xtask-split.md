# XTASK-SPLIT: xtask's largest files become modules

Branch `task/xtask-split-2` (continues `task/xtask-split`). Code head: c91c8a1d8 (the merge of next; later commits record
only this hand-off).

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

## Leg 3 (XTASK-SPLIT-2, 96cbc9200)

Leg 2's gate was red in two direct xtask tests and two of its ten plants survived; both causes were the split.
- Out-of-line test modules: the split moved test modules to `<m>/tests.rs` (`#[cfg(test)] mod tests;` in the
  parent). `xtask_test_only` (D-X.41) only knew an inline module ending the file, so an edit to `so/tests.rs` or
  `headers/tests.rs` escalated to FULL. `classify::test_module_file`: a file its parent declares only as a column-0
  `#[cfg(test)]` + `mod <m>;` pair is test code (any other declaration of the name keeps FULL). D-X.41's body says so.
- `audit_modules_are_leaves` exempted `affected.rs` only; it now exempts every `affected/` part and matches audit
  modules with `in_xtask_file`.
- `xtask_test_code_selects_the_xtask_tests_and_static_not_full` took its inline case from `so.rs` (no longer inline):
  now `csys.rs`, plus the out-of-line case (`so/tests.rs` test code in both tiers; `so.rs`, `so/ld.rs` FULL) and
  `test_module_file` negatives.
- Surviving plants: `checkers-module` ran a test that never reaches the rule (`csys_assembly_selects_the_users_of_its_symbols`
  does: ld_names.S's symbol is named in `so/ld.rs`); `image-tools-module` had no test, because a FULL root hides
  `reaches_image`: the split-module test now asks `reaches_image` for each part and its root.

Selection after (`affected --list --files`): `so/tests.rs`, `headers/tests.rs` xtask test code (were FULL on the
leg-2 head by the rule above); `bench/tests.rs` an xtask tool module (unchanged); `so/ld.rs` FULL (unchanged).

## Merge of next (ruling #10754, c91c8a1d8)

next 07bdbe9f9 (06:31Z train) added a `waste` row to `XTASK_TOOLS` in `affected.rs`: moved to `affected/classify.rs`.
Its so.rs additions (`products_current`, `Have`, `products_cached`; the `root` argument of `move_relocated_data`)
merged into the so.rs parent beside `run_so` and `run_so_only`. Clippy and static clean after the merge.

## Test lines: moved, not added (`git diff --stat -M origin/next...HEAD`, inline module vs `<m>/tests.rs`)

| module | inline module on next | `<m>/tests.rs` | moved unchanged | added or changed | dropped or changed |
|---|---|---|---|---|---|
| affected | 2,921 | 2,996 | 2,917 | 79 | 4 |
| so | 1,201 | 1,201 | 1,145 | 56 | 56 |
| plants | 1,272 | 1,272 | 1,259 | 13 | 13 |
| bench | 863 | 863 | 863 | 0 | 0 |
| headers | 477 | 477 | 476 | 1 | 1 |
| total | 6,734 | 6,809 | 6,660 | 149 | 74 |

Net new: 75 lines, all in affected/tests.rs: the split's three module-rule tests (leg 2) and this leg's
extensions; each is reached by a caught plant. Equal added/dropped counts are moved lines whose paths changed.

## Jobs (keke, role r2)

- On c91c8a1d8 (the merge): `xtask-split-2-gate4` (direct gate, base origin/next) and `xtask-split-2-plants2`
  (`handoff/XTASK-SPLIT-2-plants.txt`, 13 plants): gate green, every step ok; plants 13 of 13 CAUGHT.
- SUPERSEDED: `xtask-split-2-gate3` and `xtask-split-2-plants` (green, 13 of 13 CAUGHT, on 96cbc9200, before the
  merge); `xtask-split-2-gate` and `-gate2` (synced against the stacked base, so they saw only this leg's three
  files; stopped); leg 2's `xtask-split-gate2` and `xtask-split-plants2` (the reds above).

## Exact next step

Gate4 and plants2 are green on c91c8a1d8, but next moved again after that merge (trains 06:55Z and 07:32Z, next
5d0a916a6) and the branch conflicts in `plants.rs`. Ruling #10754 (merge next, merge commit) covers doing it again:
1. `git fetch`, `git merge --no-ff --no-commit origin/next`. In `plants.rs` keep the split parent (`git checkout
   --ours`) and port next's 8 hunks since 07bdbe9f9 (`git diff 07bdbe9f9 origin/next -- xtask/src/plants.rs`): old
   lines 43 (header), 120 `Plant`, 132 `Verdict`, 1007 `warm_build_tag`, 1637 `merge`, 2037 `run_copy`, tests 2678
   and 3036, each into the module that now holds that item (`grep -n "fn warm_build_tag\|fn merge\|fn run_copy\|
   struct Plant\|impl Verdict" xtask/src/plants.rs xtask/src/plants/*.rs`; test hunks go to `plants/tests.rs`).
   Next also adds `plants/clock.rs`: check `plants.rs` declares `mod clock;`. so.rs (+144) auto-merges: check each
   hunk sits in the so.rs parent or the right `so/` part.
2. clippy and `cargo xtask static` on keke (foreground), commit, push, sync `--base origin/next` (check rc 0).
3. Direct gate (`xtask-split-2-gate5`) and `cargo xtask plants ~/work/XTASK-SPLIT-2/plants.txt` (new RAM dir under
   /dev/shm/claude/XTASK-SPLIT-2/) on the merged head; then precheck, handback-check, and hand back COMPLETE. The
   moved-test table above is for the coordinator's alert #4288: recount it after the merge (scratch script: inline
   module on next vs `<m>/tests.rs`, difflib opcodes).
Each train that edits one of the five split files conflicts again: hand back promptly once green.

## Later

- Break up `bench::run` (329 lines), `so::run_so_only` (250), `plants::run_copy` (276),
  `affected::run::run_selection` (199): one function per change with its own plants.
- Comments in moved code were not rewritten (they move with their code).
- measure.py's `@generated` test should look for the marker line, not any mention (CODE-HEALTH-TOOL).
- Do not redo the split: the spec files and the splitter were one-off scratch tools.
