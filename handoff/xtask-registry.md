# xtask registries: merge conflicts (XTASK-CHECK-REGISTRY)

Branch `task/xtask-check-registry` (leg 1 of the registry; REFRESH from run 1).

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

## Done here

The `mod` block in xtask/src/main.rs is sorted by name, one per line, held by `tests::mod_block_is_sorted_one_per_line`
(plants: handoff/XTASK-CHECK-REGISTRY-plants.txt). Only declaration order changed. `static_list` is untouched, so
`cargo xtask static` runs the same checks in the same order.

## Ruling in force (COORDINATOR NOTE 12-11T20:05Z, answer to flag #11211)

Leg 1 only: the `mod` block is collected at build time from the module files, and the static checks register
themselves from their own modules (10 of the 12 registry conflicts). The `static` form check stays, with a plant: an
unregistered check module is caught. No leg promised for commands, usage line, doc table, affected, precheck (the
coordinator decides after leg 1 lands, on conflict counts). Do not edit liella-ops (the coordinator retires
tools/mergefix_xtask_main.py's matching parts). Size M.

So the sorted-block commit (ab8bc5236) is an interim step: leg 1 replaces the block. Its gate and plants jobs were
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

## Exact next step (leg 1)

1. build.rs: beside header_slices, write `$OUT_DIR/xtask_modules.rs`: one `pub(crate) mod <m>;` per
   `xtask/src/<m>.rs` (not main.rs) and per `xtask/src/<m>/mod.rs`, sorted, inside the `#[path]` block above, plus
   the `use modules::{...}`; then `STATIC_CHECKS: &[&[(&str, StaticCheck)]]` listing `<m>::STATIC_CHECKS` for each
   module whose file has a line starting `pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[`;
   panic if a file names `STATIC_CHECKS` in any other form. `rerun-if-changed` on `src` (a directory: adds and
   removes).
2. main.rs: the module block becomes `include!(concat!(env!("OUT_DIR"), "/xtask_modules.rs"));`; `static_list()`
   flattens the collected lists and sorts by name (same 52 checks, same order: print `cargo xtask static` names
   before (from 4a90a3e8e) and after and diff them). Drop `mod_block_is_sorted_one_per_line`.
3. Move each `static_list` entry into its owning module's `STATIC_CHECKS` (policy.rs gets 7; closures that use
   main.rs helpers call `crate::arch_tools()` etc.; `affected::machine_exports_check` goes to affected.rs).
4. Form test (replaces `static_list_is_sorted_one_per_line`): names unique and sorted after collection; and an
   independent scan of `xtask/src/**/*.rs` for `STATIC_CHECKS` declarations equals the set build.rs collected
   (generated `MODULES_WITH_CHECKS`). Plants: build.rs skips the last such module (caught by the scan test); a module
   declares `pub const STATIC_CHECKS` (build.rs refuses); an entry duplicated across two modules (caught by unique).
5. xtask build time before/after: `cargo build -p xtask` from clean, twice each, on mei (counted in the report).
6. Gate (`cargo xtask affected --run`), clippy, static, plants; labels `xtask-check-registry-gate`,
   `xtask-check-registry-plants` (lower case: jobrun refuses the story id in capitals).
