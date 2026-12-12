# GATE-XTASK-SELECTION

Branch `task/gate-xtask-selection`. Decision D-X.262. Plants: `handoff/GATE-XTASK-SELECTION-plants.txt`.

## What changed

1. `affected`'s new table `XTASK_STEPS` (`xtask/src/affected/classify.rs`) maps an xtask module to the gate steps
   it implements: csys, encodings, encodings_cjk and langinfo (their generator `--check` steps), trace (`stubs`,
   `trace`), rust_dylib (`cargo xtask rust-dylib`), time_bounds, memos, abi_types, callsites, visibility (their check
   commands). A change to one selects its steps, the xtask unit tests, clippy and `static`, not FULL (direct and wide;
   `--tier full` unchanged). The unit test `step_modules_reach_only_their_steps` keeps each row a leaf (named only by
   main.rs in its own arms and steps, affected, tool or audit modules, rows listing its steps, or `XTASK_STEP_USES`).
   The step registry reused: `main.rs`'s `cheap_step` arms and `test_steps` steps, and `COMMANDS` from build.rs.
2. `affected --list` cost (#11830): the csys symbol scans re-split every test and module text once per symbol
   (`is_word`), and `names_path` built a searcher per line of every text per changed file. Targets and modules keep a
   lazily built identifier set (`names_ident`); `names_path` searches the whole text once first.

## Numbers (keke, debug xtask, `affected --list --tier direct --files <500 real train files>`)

Before 598 G user instructions, 118 s; after 207 G, 48 s; output byte-identical.

## Replay

The 47 story trains since 1195 whose files include `xtask/` (40 from their pushed tips; 7 red trains from their
branches, base...origin/<branch>, as their tips were never pushed), `affected --replay --tier direct` on this head:
0 misses (2 FAILED lines, both in train 1283's hot_text_products, which the direct tier narrows and still selects);
37 of 47 trains FULL with all their files. With each train's xtask files alone: 37 of 47 still escalate; the 10 that do
not touch only modules narrowed before this branch (affected, tools, audits, xtask tests). The new table covers
modules in 6 trains (1207, 1244, 1255, 1256, 1264, 1265), and each of them also touches a module that stays FULL.
So on this replay the table moves no train from FULL to narrowed. The escalations come from `so` (32 trains),
`headers` (16), `main` (15), `hottext` (8), `precheck` (6), `coldbss` (5), `nextest`/`layout`/`binbudget` (4).
Limit: `--files` gives no base diff, so a change inside a module's test module (D-X.41: not FULL in a real gate)
counts as FULL here; the real escalation count is at most this.

## Not narrowed, and why (do not redo without a new argument)

The product build reaches `headers` (`so` calls `headers::stage`), hence `abi` and `spec`; `compat`, `native`,
`math`, `charmaps`, `native_examples` are called by `so`; `unicode` by `locales` (called by `so`). They stay FULL
until their product-build part and their generator part are separate modules. `affected` itself keeps its own class
(XtaskOwn, its unit tests). The runners (`nextest`, `pass2`, `overlap`, `steptime`) and `main.rs` stay FULL.

## Next step

The CI train still runs `affected --tier full` for every non-docs train (ops `ci_gate_cmd`); the gain reaches trains
only when ops gates a train by the direct-tier selection. That is an ops decision, not this branch.
