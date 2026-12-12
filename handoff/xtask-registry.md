# xtask registries: merge conflicts (XTASK-CHECK-REGISTRY)

Branch `task/xtask-check-registry` (run 1, leg 1 of the registry), continued on `task/xtask-check-registry-2`
(run 2: review CR-XTASK-CHECK-REGISTRY-R1's blocking finding fixed), then `task/xtask-check-registry-3` (run 3: merge of
next after CODE-HEALTH-RATCHET-4), then `task/xtask-check-registry-4` (run 4: merge of next after STATIC-ARCHIVE-SPLIT-4).

## Step 0: the 12-11 xtask conflicts (ops.db `ci_verdicts`, reproduced with `git merge-tree` against next at the time)

| verdict | story | file: what conflicted | still possible on next 4a90a3e8e? |
|---|---|---|---|
| 1400 | SAFE-STATIC-CHECK | main.rs `static_list` (one line then) | fixed by XTASK-STATIC-LIST-LINES-2, except two adds in the same sorted gap |
| 1408 | CODE-HEALTH-RATCHET | main.rs `static_list`; affected `XTASK_TOOLS` row appended at the end ("waste" vs "health"); precheck.rs job list `s.extend([...])` (one line) | static_list: as above. XTASK_TOOLS (now affected/classify.rs, also XTASK_AUDITS, XTASK_TOOL_USES): yes, unsorted appends. precheck job list: yes, one line, order is meaningful |
| 1413 | EBC-MODE-TYPES-4 | main.rs `mod` block (both appended at the end); `static_list` | mod block: fixed by this branch (sorted, one per line, test) except neighbours |
| 1414 | XTASK-SPLIT-3 | affected.rs, plants.rs, so.rs: whole-file moves | no: one-time split |
| 1422 | TEST-TIME-BOUNDS-2 | main.rs `static_list`; plants/clock.rs real code | static_list as above; clock.rs is not a registry |
| 1425 | EBC-DERIVE-ONCE-4 | main.rs `mod` block; dispatch match arms appended at the same place; `static_list` and its array length | mod: this branch. match arms: yes (unsorted, new arms go at the end). Length: gone (Vec) |
| 1437 | XTASK-STATIC-LIST-LINES | main.rs `static_list` reshaped | no (the fix itself) |
| 1438 | XTASK-SPLIT-5 | affected.rs whole-file move | no |
| 1439 | TEST-TIME-BOUNDS-3 | main.rs `mod` block (appends); `static_list` | mod: this branch |

Same shape, not hit on 12-11 (merge_next's union resolver handled them while the shape matched): main.rs `usage:` line
(one line) and the `//!` command table at the top of main.rs (rows appended at the end).

Side effect seen: since LINES-2 changed `static_list` to a `vec!` with one entry per line, merge_next (liella-ops CI) says
"UNEXPECTED SHAPE ... checks array" on every main.rs conflict, so none of them is resolved automatically any more.

## Done (leg 1, head c4db12b96 and its handoff commit)

- xtask/build.rs writes `$OUT_DIR/xtask_modules.rs`: every module (`src/<m>.rs` other than main.rs, `src/<m>/mod.rs`)
  as `pub(crate) mod <m>;` inside `#[path = "<abs>/src"] mod modules { ... }`, re-exported at the root with
  `use modules::{...}`, plus `STATIC_CHECKS` (each module's own list) and, for tests, `MODULES_WITH_CHECKS`. It
  refuses (panics on) a `const`/`static STATIC_CHECKS` in any form other than
  `pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[` at the start of a line of a top-level module
  file. `rerun-if-changed` covers `src`.
- main.rs: the module block is the `include!`. `static_list()` flattens and sorts by name. The 52 entries now live
  in 44 modules (policy.rs holds 7, mode_reads.rs 2, records 2). Closures call `crate::arch_tools()`.
- Bars: `cargo xtask static` runs the same 52 checks in the same order. The names were printed from a run with
  `static_checks` instrumented (scratch only) and diffed against 4a90a3e8e's list: identical, all green. xtask build
  (`cargo clean -p xtask; cargo build -p xtask`, mei): before 47.0 s / 44.2 s wall (315.5 / 297.7 s user), after
  43.7 s / 40.9 s (297.7 / 298.2 s user).
- Side effects fixed: unit-test paths are now `modules::<m>::...`. affected's product-test rule
  (`product_unit_tests_at`) adds the `modules` segment (an exact filter on the real path was missed; a new
  assertion and the plant `no-modules-seg` cover it). contain's kill tests re-exec themselves by an exact path,
  now built from `module_path!()` (they failed with the hard-coded old path). tool_modules_stay_off_the_product_path
  reads the checks from the modules' `STATIC_CHECKS`. `use super::*` in `modules` was not needed (no module names a
  root item through `super::`).
- Test: `static_checks_are_collected_and_unique` (unique names; independent source scan == build.rs's set) replaces
  `static_list_is_sorted_one_per_line` and `mod_block_is_sorted_one_per_line`. Plants:
  handoff/XTASK-CHECK-REGISTRY-plants.txt (skip-last, other-form, duplicate, no-modules-seg).
- Jobs (mei, role s4, head c4db12b96): `xtask-check-registry-gate-2`, `xtask-check-registry-plants-2` (4 of 4 plants
  CAUGHT). The labels without `-2` were leg 1's stopped runs (jobrun refuses a used label).
  affected sees main.rs and build.rs as `FULL: the train's` (Xtask bounded set), so the gate runs the bounded set.

## Done (run 2, XTASK-CHECK-REGISTRY-2, head d6043f6fd and its handoff commit)

- Review blocking 1: the five priority-90 filters in `.config/nextest.toml` that named xtask tests by an exact path
  (`test(=affected::tests::csys_...)` x2, `bench::tests::counters_...`, `headers::slices::s12::tests::...` x2) matched
  0 tests after the `modules::` move (`cargo nextest list` on the inherited head). They are now
  `test(/(^|::)<path>$/)`; `cargo nextest list --workspace -E <filter>` on mei: each matches exactly 1 test
  (`xtask::bin/xtask modules::<path>`). No other `=` filter in nextest.toml names an xtask test (the `^pattern::`
  ones are crates/core, `fast32::` is crates/math).
- Guard (the review's shared cause, consumers outside xtask): main.rs test
  `nextest_filters_name_xtask_tests_by_their_own_path` lists the binary's own tests (`--list --format terse`) and,
  for every nextest.toml `test(...)` term whose first segment is an xtask module, refuses `=`/`^` forms and requires
  the `(^|::)<path>$` form to match exactly one test. Limit: a filter whose module was renamed away is skipped (its
  first segment is no longer an xtask module). Plants: handoff/XTASK-CHECK-REGISTRY-2-plants.txt (exact-path,
  stale-name).
- Not done (review notes, not blocking; scope was the blocking item only): build.rs scan brittleness (comment lines,
  rustfmt folding a one-entry list), double read of module files, the test comparing MODULES_WITH_CHECKS rather
  than STATIC_CHECKS, the split `["const ", "STATIC_CHECKS:"]` literal, the affected/run.rs comment wording.
- Jobs (mei, role s2): `xtask-check-registry-2-gate` (`affected --run`; nextest.toml is `FULL: the train's`, Unknown
  bounded set), `xtask-check-registry-2-plants`.

## Done (run 3, XTASK-CHECK-REGISTRY-3, branch `task/xtask-check-registry-3`, head e25d19cf5 and its handoff commit)

- CI conflict (train merge_next: UNEXPECTED SHAPE on xtask/src/main.rs): origin/next (ea5e96fe9) merged. next had added
  `mod time_bounds;` and the static checks `health-sites` (CODE-HEALTH-RATCHET-4) and `time-bounds` to main.rs's hand
  lists. Resolved: only the two conflict blocks took this branch's side (the `include!` and the collected
  `static_list()`); next's other main.rs hunks (the `time-bounds` command arm, `health_gate`, the `health` doc row)
  are kept as merged. The checks register in their own modules: `health.rs` (`health-sites`, through
  `crate::health_tools()`) and `time_bounds.rs` (`time-bounds`). build.rs picks up `time_bounds` by itself.
- Check list, `cargo xtask static` (keke, role n1): before = next's `static_list` literal, 54 names; after = the merged
  head's run with a scratch-only `eprintln!` of the names (role copy restored by `cp`, then re-synced): the same 54
  names in the same order, `health-sites` and `time-bounds` included; static rc 0.
- precheck's health ratchet noted `xtask/src/affected/run.rs` long lines 44 -> 45 (leg 1's doc comment): wrapped.
  Its other note (`crates/rt/src/heap.rs::Heap::alloc_small_failed` untagged) is on next already, not this branch.
- Plants: handoff/XTASK-CHECK-REGISTRY-3-plants.txt, leg 1's four rerun plus `health-form` and `time-bounds-dup`
  (6 of 6 CAUGHT). Not caught by anything (on next either): an entry deleted from a module's list (or, before, from
  `static_list`). A central expected list would bring the shared line back; left for owe #534.
- next moved during the run (8229f8135): a second merge, the same resolution; next had added `mod gotdata;` to the
  module block (no static check; build.rs collects the file). No check list change in that delta.
- Jobs (keke, role n1), head e25d19cf5: `xtask-check-registry-3-gate-2` (`affected --run`; the selection is
  `FULL: the train's`, the bounded set), `xtask-check-registry-3-plants-2`. Superseded (head baca2c1f5, before
  the second merge, both green): `xtask-check-registry-3-gate`, `xtask-check-registry-3-plants`.

## Done (run 4, XTASK-CHECK-REGISTRY-4, branch `task/xtask-check-registry-4`, merge 7af027f21 and its follow-up commits)

- Step 0 on the inherited head 11dd8b2a5 (shiki, role sh4): `cargo xtask clippy` rc 0, `cargo xtask static` rc 0.
- CI conflict (train merge_next: UNEXPECTED SHAPE on xtask/src/main.rs): origin/next (6c3edf189) merged. next's only
  main.rs change was `mod arsplit;` in the hand module block (STATIC-ARCHIVE-SPLIT-4); it registered no static check.
  Resolved to this branch's side; the merged main.rs is byte-identical to the branch's. build.rs collects
  `arsplit.rs` (its `arsplit/tests.rs` child included) by itself. All other next changes auto-merged.
- Module list: the files build.rs collects on the merged tree == next's 102 `mod` lines (scratch diff, identical).
- Check list (`cargo xtask static`): before = next's `static_list` literal, 54 names, already in name order; after =
  the names in every module's `STATIC_CHECKS` on the merged tree (source scan), sorted as `static_list()` runs them:
  the same 54 names in the same order. The split adds none. precheck on the merged head: GREEN (static 42 + the rest).
- Plants: handoff/XTASK-CHECK-REGISTRY-4-plants.txt, run 3's six rerun on the merged head.
- Jobs (shiki, role sh4): `xtask-check-registry-4-gate` (`affected --run`), `xtask-check-registry-4-plants`.
  The upper-case labels `XTASK-CHECK-REGISTRY-4-gate`/`-plants` were refused by jobrun before starting (label case).

## Exact next step

Land leg 1 (this branch). Then owe #534 (ruling #11283): first the build.rs scan matching comment lines and rustfmt
folding a one-entry list (each can red a later branch), then the double read and the test comparing
MODULES_WITH_CHECKS rather than STATIC_CHECKS. Commands, the usage line, the doc table, affected's
XTASK_TOOLS/AUDITS and the precheck job list stay shared until the coordinator decides on conflict counts. The
train's tools/mergefix_xtask_main.py cannot merge the new main.rs shape (owe #534). Do not redo the module list or
the check move.

## Ruling in force (COORDINATOR NOTE 12-11T20:05Z, answer to flag #11211)

Leg 1 only: the `mod` block is collected at build time from the module files, and the static checks register
themselves from their own modules (10 of the 12 registry conflicts). The `static` form check stays, with a plant: an
unregistered check module is caught. No leg promised for commands, usage line, doc table, affected, precheck (the
coordinator decides after leg 1 lands, on conflict counts). Do not edit liella-ops (the coordinator retires
tools/mergefix_xtask_main.py's matching parts). Size M.

The sorted-block commit (ab8bc5236) was an interim step; leg 1 replaced the block.
started and then stopped on purpose (head superseded); none is pending.

## Measured: how to generate the module list (scratch crate on mei, rustc of the toolchain)

- `mod x;` inside an `include!`d `$OUT_DIR` file is looked up in OUT_DIR: E0583.
- `#[path = "<abs>/src/x.rs"] mod x;` compiles x but loses its `x/` children (`mod inner;` in x.rs: E0583).
- Works (children, `super::` from a module to main.rs items, `crate::x::...`):
  `#[path = "<abs>/src"] mod modules { use super::*; pub(crate) mod x; ... } use modules::{x, ...};`
  Root-level items stay reachable as `super::` through the glob. Directory modules with `mod.rs` (`records`,
  `transcript`) are `pub(crate) mod records;` in the same block.

## Self-analysis readers checked

affected's `mod` parsing (repo.rs ~630, ~750; readers.rs ~296) reads cfg-gated and inline test modules, not main.rs's
plain module list, so a generated list does not change its selection (still confirm with
`cargo xtask affected --list` on a one-line change in a tool module, e.g. records, before and after). readers.rs
~475 reads main.rs's `"cmd" =>` arms: unchanged by leg 1. affected/tests.rs ~1955, ~2027
(`audit_modules_are_leaves`, `tool_modules_stay_off_the_product_path`) look for tool module names in main.rs: a
static check moved into its own module must still pass them (run `cargo test -p xtask --bin xtask affected::`).
plants/reach.rs refuses `mod x;` inside an inline module: it reads test crates, confirm it never reads xtask's
main.rs (a plant on an xtask file through `cargo xtask plants` is the proof).

