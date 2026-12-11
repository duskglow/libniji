# XTASK-SPLIT: xtask's largest files become modules

Branch `task/xtask-split-6` (continues `task/xtask-split-5`, `-4`, `-3`, `-2` and `task/xtask-split`). Code head:
09798a857 (eighth merge of next, 3a05e4b2b; later commits add plants and this hand-off only).

## What was done

Leg 1: the five largest xtask files split into a parent (entry points, shared constants, the module list) and one
child module per job; each file's unit tests moved to `<module>/tests.rs`. Code moved unchanged: items the parent or
a sibling uses got `pub(super)` (an existing `pub(super)` became `pub(crate)`), every child starts `use super::*;`, the
parent glob-imports each child.

| file (lines before) | parent after | children |
|---|---|---|
| affected.rs (9,319) | 532 | repo, select, classify, readers, reach, output, run, reverse, tests |
| so.rs (5,953) | ~795 | version, tag, archive, checks, ld, utils, nonshared, libm, libc_so (merge 5), tests |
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

## Second merge of next (ruling #10754, 4d0f1b3b9)

next 5d0a916a6 (trains 06:55Z, 07:32Z) edited plants.rs (8 hunks, PLANTS-TIMEOUT-PRESSURE-2) and so.rs (7 hunks,
STATIC-MALLOC-REALLOC-KEY): both conflicted. Kept the split side and applied each hunk to the file now holding its
lines (scratch porter: a hunk's old lines found in exactly one part, ignoring the split's `pub(super)` and the tests'
4-space dedent; all 15 matched once). plants: `mod clock;`, `CaughtTimeout`, summary and `run_copy` verdict in the
parent; `run_logged` on `clock` in `plants/exec.rs` (`kill_group` and `CommandExt` go, as on next); two tests in
`plants/tests.rs`. so: `forward_defsyms` (so/version.rs), `finish_archive`, `insert_static_anchors` (so/archive.rs),
`static_realloc_member` and its constants beside `static_unwinder_member` (so/checks.rs; `pub(super)` where a sibling
uses them), two tests in so/tests.rs. D-X.232's `tests` names `plants/tests.rs` (static records check).

## Test lines: moved, not added (inline module on next 5d0a916a6 vs `<m>/tests.rs` on 4d0f1b3b9, difflib opcodes)

| module | inline module on next | `<m>/tests.rs` | moved unchanged | added or changed | dropped or changed |
|---|---|---|---|---|---|
| affected | 2,921 | 2,996 | 2,909 | 87 | 12 |
| so | 1,218 | 1,218 | 1,162 | 56 | 56 |
| plants | 1,276 | 1,276 | 1,263 | 13 | 13 |
| bench | 863 | 863 | 863 | 0 | 0 |
| headers | 477 | 477 | 476 | 1 | 1 |
| total | 6,755 | 6,830 | 6,673 | 157 | 82 |

Net new: 75 lines, all in affected/tests.rs: the split's three module-rule tests (leg 2) and leg 3's
extensions; each is reached by a caught plant. Equal added/dropped counts are moved lines whose paths changed.

## Code health on the merged head (`cargo xtask health`, xtask row; next 5d0a916a6 / 4d0f1b3b9)

files over the huge-file limit 2 / 0; long functions 33 / 33; branchy 73 / 74; code lines 44,471 / 45,713; lines over
120 characters 2,752 / 2,857. The rises are scope, not growth: the tool skips a file with `@generated` in its first 8
lines, and headers.rs's doc comment (line 6) mentions the marker, so on next headers.rs is not measured but its split
parts (tables, emit, files: 1,382 lines, 20 long lines) are. Raw lines over 120 characters fall in the split files
whose old parent was measured (affected 732 / 695, so 413 / 402, bench 248 / 241); 25 signature lines cross 120 only
because of the split's `pub(super)`.

## Leg 4: pointers (XTASK-SPLIT-3, 59b503115; review CR-XTASK-SPLIT-2-R1 blocking 1)

Comments, messages and records that named a split root file for an item now in a part (46 files, comment and message
text only): heap.rs `REALLOC_OWN_VALUE`, csys_deps.rs, startpair.rs, csys entry.S and scan.S, crates/ld search.rs,
the so checks' four error hints and tag.rs's `tag_covers` hint, headers/reserved.tsv and macro-groups.tsv, three spec
tools, check-system.sh, affected classify/reach and sweep.rs comments, xtask/tests/affected_mode.rs, and 27 records
(D-27.76, .78, .91, .100; D-X.14, 54, 73, 117, 119, 127, 128, 142, 143, 149, 175, 176, 177, 180, 182, 186, 190, 206,
209, 215, 216, 225; D-10.134 and D-31.14 `tests` now name `headers/tests.rs` and `so/tests.rs::getconf_names_join_the_two_tables`).
Form: the item and the command ("`build_tag` in xtask so"), so a move inside a module cannot make it false.
"The module doc of `xtask/src/affected.rs`" stays (the doc is in the root) with the items listed as "its items".
Left as written: dated reports (`plan/reviews/`, `results/`, `docs/plans/CI-GATE-TREND-CAUSE.md`,
CODE-HEALTH-BASELINE), historical facts in D-X.194 and D-X.212, and whole-module pointers whose content stayed in the
root (the version script and profiles in so.rs, bench flags and module doc in bench.rs, `NESTED_TAGS` in headers.rs).
The plan/07-decisions views are train-owned: the train regenerates them from the records.
Search used (scratch, not in the tree): every `xtask/src/<m>.rs` or bare `<m>.rs` mention outside handoff/, with the
backticked or ALL_CAPS items near it looked up in the root and its parts.

## Third merge of next (XTASK-SPLIT-4, ruling #10754, 652e31233)

next 949081c67 (SAFE-STATIC-CHECK) edited so.rs (2 hunks); only so.rs conflicted. The `crate::safe_statics::
check_products(root, &release)?` call went beside `check_products_tag` in `run_so_only` (so.rs parent); `tag_object`
became `pub(crate)` in `so/ld.rs` (next made it `pub(crate)` for `safe_statics`; the parent's `pub(crate) use
self::ld::*` re-exports it only at the item's own visibility). next's added text and records name no split root
file for an item in a part (D-X.234's `tests` name `headers/slices/s19.rs`, which the split did not move).
Precheck GREEN on mei s4 before the gate.

## Fourth merge of next (XTASK-SPLIT-4, ruling #10754, 3cc9c8482 + 08205663f)

next bb9c46ea1 (PRODUCTS-AREA-BINARIES-2..4, PRECHECK-TRAIN-OWNED-NOTE) edited affected.rs (26 hunks) and plants.rs
(4 hunks), and repointed two records' products tests. Ported with a scratch porter (a hunk's old lines in exactly
one file of the module, ignoring `pub(super)`/`pub(crate)` and the tests.rs dedent): all 30 matched once (affected:
root 1, repo 1, classify 1, reach 3, run 6, reverse 1, tests 13; plants: judge 1, tests 3). New `with_modules`
(affected/run.rs) made `pub(super)` for its test. D-27.76 and D-X.153 keep `so/tests.rs` and take next's
`crates/products/tests/image/` paths; next's new D-X.218 `tests` now name `affected/tests.rs` and `plants/tests.rs`;
docs/plans/STATIC-LINK-PULL-DESIGN.md says "steps of `cargo xtask so`" for next's "steps of `so.rs`". Clippy clean,
precheck GREEN. Left as written: next's handoff/ plants files naming `xtask/src/affected.rs`/`plants.rs` (other
stories' dated records).

## Fifth merge of next (XTASK-SPLIT-4, ruling #10754, 53e3a1776 + 4d4262037)

next ad645802e (LAYOUT-DYN-TRACE, plants clock work) edited so.rs (12 hunks) and plants.rs (19 hunks). The porter
placed 29 (plants: root 11, judge 1, exec 2, tests 4; so: root 6, archive 2, ld 3); two by hand (`use clock::End;`
beside plants' module list; next's `so_plan_errors_hold_the_group_to_its_plan` at the top of so/tests.rs). Porter
lesson: a changed signature line takes next's text, so it drops the split's `pub(super)` (`run_logged`); next's new
relink items (`LibcSoChecks`, `LibcRelink` and their fields, `check_libc_so`, `exported_names`,
`prepare_libc_so_input`, `relayout_libc_so`) and `lay_out_archive` (so/archive.rs) are `pub(super)` for the parent.
D-X.229 and D-X.238 `tests` name so/tests.rs and plants/tests.rs. Left as written: plan/reviews/REVIEW-LAYOUT-DYN-
TRACE.md (a dated review naming so.rs). Clippy and static clean.

## Sixth merge and review R3 (XTASK-SPLIT-5, c148c1cf9, b3e749312, 771ee7c30)

- Merge (ruling #10754): next 280349348 added one `XTASK_AUDITS` row (`mode_reads.rs`) in affected.rs: now in
  affected/classify.rs. No other split file moved; next's added text names no split root file.
- R3 blocking 1: D-27.76's body says "`LIBC_PREEMPTIBLE` in xtask so" again (the fourth merge had taken next's
  whole line); next's `crates/products/tests/image/` path kept.
- R3 blocking 2: the libc.so.6 block merge 5 put in so/ld.rs by context matching (`LibcSoChecks` ... `so_plan_errors`,
  188 lines) is now its own part, `so/libc_so.rs` (doc: libc.so.6's post-link checks, its relink, the plan check);
  code unchanged, `pub(crate) use self::libc_so::*` as ld had. ld.rs 1,287 -> 1,098 lines; its doc is true again.
- Re-check of split-3's edits (scratch `survive.py`: every line 59b503115 and cbf639a09 added outside handoff/ must
  appear in the file at HEAD): 53 of 53 present; control on the pre-fix merge c148c1cf9 finds exactly D-27.76.
  No other record or comment names so/ld.rs for a moved item (other stories' dated handoffs left as written).
- Merge-procedure lesson (review note): after porting, re-run the survive check over every earlier split commit, and
  check where a hunk adding new items lands against the receiving part's doc.
- Not changed (brief: nothing else): next's `LAYOUT-DYN-TRACE:` comment prefixes in the moved code and so.rs.
- `cargo xtask health` on a90a19fef, xtask row: 46,759 code lines, 33 long functions, 74 branchy, 2,944 lines over
  120 characters, 0 huge files.

## Seventh merge of next (XTASK-SPLIT-5, coordinator #11048, 6787af071)

next c2f4fa143 (STATIC-ARCHIVE-NODEBUG) added 4 so.rs hunks. Placed by each item's part doc, not context alone:
`check_archive_nodebug`, `archive_debug_errors` in so/checks.rs beside `check_debug_reader_rodata`;
`strip_archive_debug` (a libc.a build step) in so/archive.rs; the two `run_so_only` calls in the parent; the test in
so/tests.rs. Survive check over 59b503115, cbf639a09, 08205663f, 4d4262037, b3e749312, 771ee7c30: 257 added lines,
242 at HEAD in their file, the other 15 are the block moved from so/ld.rs and are all in so/libc_so.rs. Precheck GREEN.

## Eighth merge of next (XTASK-SPLIT-6, coordinator note, 09798a857)

next 3a05e4b2b (EBC-ONE-ENGINE-LINT) added one `XTASK_AUDITS` row (`engine_lint.rs`, with its comment) in
affected.rs: now in affected/classify.rs beside `policy.rs`, its neighbour on next. No other split file moved on
next (`git diff c2f4fa143 origin/next` over the five roots: that one hunk; next's `plants/reach.rs` change merged
cleanly, as reach.rs predates the split). next's added text outside handoff/ names no split root file.
Survive check over 59b503115, cbf639a09, 08205663f, 4d4262037, b3e749312, 771ee7c30: 257 added lines, 242 at HEAD
in their file, the other 15 are the block moved out of so/ld.rs and are all in so/libc_so.rs (as after merge 7).
Over the seventh merge 6787af071: no xtask/ line missing (the misses are next's own later edits elsewhere).
The branch differs from next only in the five split modules, the split's pointer edits (leg 4 list) and handoff/.
clippy and static clean on the inherited head and after the merge; precheck GREEN on shiki sh4.
No test pins `engine_lint.rs`'s class (next's row has none either), so no plant targets the ported row.

## Jobs (shiki, role sh4, on the head after 09798a857)

- `xtask-split-6-gate` (direct gate, base origin/next) and `xtask-split-6-plants` (`handoff/XTASK-SPLIT-6-plants.txt`,
  the split-5 set of 15), on 857642d2a (code identical to the hand-back head): gate rc 0, 26 steps ok (FULL is the
  train's, as before; one near-edge WARN, not failing: init_short_programs page faults 345 of 345); plants 15 of 15
  CAUGHT (`handoff/XTASK-SPLIT-6-plants.txt`).
- SUPERSEDED: XTASK-SPLIT-5's `xtask-split-5-gate2` and `xtask-split-5-plants2` (green on bae54115b, before this merge).

## Jobs of XTASK-SPLIT-5 (mei, role s4, on the head after 6787af071; SUPERSEDED by the eighth merge)

- `xtask-split-5-gate2` (direct gate, base origin/next) and `xtask-split-5-plants2` (`handoff/XTASK-SPLIT-5-plants.txt`:
  the split's 13, `libc-so-part-plan` on so/libc_so.rs and `archive-nodebug-part` on so/checks.rs), on bae54115b:
  gate rc 0, 26 steps ok (FULL is the train's; 5 near-edge WARNs, none failing); plants 15 of 15 CAUGHT.
- SUPERSEDED: `xtask-split-5-plants` (14 of 14 CAUGHT on a90a19fef) and `xtask-split-5-gate` (stopped on a90a19fef:
  next moved on so.rs, coordinator #11048).
- SUPERSEDED: `xtask-split-4-gate3` (green on 4d4262037, rc 0) and `xtask-split-4-plants3` (13 of 13 CAUGHT): the head
  before this run's merge and fixes.
- SUPERSEDED: `xtask-split-4-gate2`/`xtask-split-4-plants2` (green on 08205663f, the fourth merge: gate rc 0, 26 steps
  ok; plants 13 of 13 CAUGHT; next moved on so.rs and plants.rs after it).

## Earlier jobs of this run (08205663f)

- `xtask-split-4-gate2` (direct gate, base origin/next) and `xtask-split-4-plants2` (`handoff/XTASK-SPLIT-2-plants.txt`,
  the split's 13 plants): plants 13 of 13 CAUGHT (`handoff/XTASK-SPLIT-4-plants.txt`); gate rc 0, 26 steps ok (FULL is the train's; bounded set as before plus niji-products; one near-edge WARN: init_dynamic_start_system_calls 5 of 5).
- One intermittent xtask unit failure while checking the merge (1 of 7 runs, load 55-67):
  `plants::tests::every_build_of_a_run_gets_one_build_tag`, "warm run 1": copy 1 found warm copy-1's lock "busy",
  went cold with another build tag, so copy 2 could not restore its baseline. Likely cause (not proven): `Warm`
  releases its `flock` by closing the fd, and a child spawned by another test thread can still hold a copy of that fd
  between fork and exec. Fix to try: unlock explicitly in a `Drop` for `Warm`. Not this merge's code; not changed here.
- SUPERSEDED: `xtask-split-4-gate`/`xtask-split-4-plants` (green on 652e31233, the third merge: gate rc 0, plants 13
  of 13 CAUGHT; next moved on affected.rs and plants.rs after it); `XTASK-SPLIT-4-gate`/`XTASK-SPLIT-4-plants`
  (jobrun refused the upper-case labels, nothing ran);
  `xtask-split-3-gate`/`xtask-split-3-plants` (shiki sh5, green on 59b503115, before this merge); older heads (keke r2): `xtask-split-2-gate5` and `xtask-split-2-plants3` (green on 4d0f1b3b9),
  `-gate4`/`-plants2` (c91c8a1d8), `-gate3`/`-plants` (96cbc9200), `-gate`/`-gate2` (stacked base, stopped), leg 2's
  `xtask-split-gate2`/`xtask-split-plants2` (reds, fixed in leg 3).

## Exact next step

Done: review R3's two blocking findings fixed (split-5); merged with next 3a05e4b2b (split-6); gate and plants on the
hand-back head. Next: land it (the coordinator holds every story touching the five files until it does). If next has moved on one of the five split files
(affected, so, plants, bench, headers) by the time this lands, merge next again under ruling #10754:
`git merge --no-ff --no-commit origin/next`, `git checkout --ours` each conflicted split file, then
`git diff <last merged next> origin/next -- <file>` and apply each hunk to the part now holding its lines (match a
hunk's old lines in exactly one part, ignoring `pub(super)`/`pub(crate)` and, for test hunks, a 4-space dedent; make a
new item `pub(super)` when a sibling uses it, `pub(crate)` when another xtask module does). A comment or record that next adds naming `xtask/src/<m>.rs` for an
item in a part gets the "`<item>` in xtask <m>" form. A hunk adding new items goes to the part its doc covers, not
where its context lines are. Before committing, re-check that the split's earlier edits survive (the survive check
above, over 59b503115, cbf639a09 and the records the merges repointed). Then clippy, static, commit, push, gate and
plants again.

## Later

- Break up `bench::run` (329 lines), `so::run_so_only` (250), `plants::run_copy` (276),
  `affected::run::run_selection` (199): one function per change with its own plants.
- Comments in moved code were not rewritten to the comment rule (story ids, history); only false pointers were fixed.
- Review CR-XTASK-SPLIT-2-R1 notes (not blocking, not done): parts are glob-import files, not boundaries;
  `classify::test_module_file` is a fourth `#[cfg(test)] mod` parser (repo.rs `test_only_modules`, health.rs
  `declared_test_modules`, classify `test_module_interior`): one shared parser; no unit negative or plant
  exercises the `#[cfg(test)]` line check; names `so/utils.rs` (utility builds) and `affected/output.rs` (starts
  with git queries); `readers::glob_scopes` 200-character line; story-id prefix on `xtask_test_only`'s doc.
- `cargo xtask health` (and measure.py) skip a file mentioning `@generated` in its first 8 lines: headers.rs is skipped; the test should look for the marker line itself (CODE-HEALTH-TOOL).
- Do not redo the split: the spec files and the splitter were one-off scratch tools.
