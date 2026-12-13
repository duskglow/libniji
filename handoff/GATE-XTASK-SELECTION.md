# GATE-XTASK-SELECTION (legs 1 and 2)

Branch `task/gate-xtask-selection-2` (leg 1: `task/gate-xtask-selection`). Decision D-X.262. Plants:
`handoff/GATE-XTASK-SELECTION-2-plants.txt` (replaces leg 1's file: its module plants proved nothing about narrowing,
review CR-GATE-XTASK-SELECTION-R1).

## What changed

1. One table from an xtask module to its gate steps: `XTASK_TRAIN` (`xtask/src/affected/select.rs`), rows of
   `XtaskRow { module, cmds, checks, startup, leaf }`. A leaf row (rust_dylib, trace, csys, encodings, encodings_cjk,
   langinfo) classifies as `Class::XtaskStep` and selects its steps, the xtask unit tests, clippy and `static` in the
   direct and wide tiers (`--tier full` unchanged). A non-leaf row escalates and is the per-fix tier's bounded set.
   Both arms call one helper, `Selection::xtask_steps`. The old `fuzz` row was dead (fuzz is an `XTASK_TOOLS`
   module, classified first) and is gone.
2. time_bounds, memos, abi_types, callsites, visibility are `XTASK_TOOLS` rows (their checks are `STATIC_CHECKS`
   entries; `static` runs each once).
3. Tests: `step_modules_reach_only_their_steps` (leaf rows stay leaves), `an_xtask_step_module_selects_its_steps_not_full`
   (also: a non-leaf row's bounded set has its checks and commands), new `xtask_train_rows_are_live` (every row a real
   module, named once, reachable: leaf -> XtaskStep, other -> escalates).
4. `classify`'s tool and leaf-step tests are one helper, `xtask_leaf_class` (health: classify's decisions stay at 60).
5. Leg 1, unchanged: `affected --list` cost (#11830): `names_ident` sets and the whole-text prefilter in `names_path`,
   598 G -> 207 G user instructions on a 500-file list (debug xtask, keke), same output.

## Replay (47 xtask story trains, `affected --replay --tier direct`; inputs in keke ~/work/GATE-XTASK-SELECTION)

Leg 2 (keke job gate-xtask-selection-2-replay, outputs in ~/work/GATE-XTASK-SELECTION-2): before (leg 1's head)
and after (this head) are line-for-line identical: 0 misses, 2 FAILED lines (train 1283, selected), 37 of 47 trains
FULL with all their files, 37 with their xtask files alone. The fold changes no selection on these trains, as
expected (the step modules they touch also touch FULL modules). The escalations come from `so` (32
trains), `headers` (16), `main` (15), `hottext` (8), `precheck` (6), `coldbss` (5), `nextest`/`layout`/`binbudget` (4).

## Not narrowed, and why (do not redo without a new argument)

The product build reaches `headers` (`so` calls `headers::stage`), hence `abi` and `spec`; `compat`, `native`,
`math`, `charmaps`, `native_examples` are called by `so`; `unicode` by `locales`. They stay FULL until their
product-build part and their generator part are separate modules (ruling #11931: follow-up story owed on landing).

## Next step

Land this. Then the owed follow-up (#11931): split so.rs/headers.rs's gate-only checks into leaf modules, measured
on this replay first. The CI train still runs `affected --tier full` for every non-docs train (ops `ci_gate_cmd`).
