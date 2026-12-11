# STATIC-MALLOC-REALLOC-KEY-3 (handoff): the decision renumbered D-X.220 -> D-X.225

Branch `task/static-malloc-realloc-key-3` = `task/static-malloc-realloc-key-2` 1b279e094 + one code commit
f7a95bcfc (the renumber) + this note and the report. Role mei:~/w/s2 (Skylake-SP), synced with `--base origin/next`
(merge base e0ec02283). Design, behaviour and measurements: handoff/STATIC-MALLOC-REALLOC-KEY.md and
handoff/STATIC-MALLOC-REALLOC-KEY-2.md, unchanged.

## Why this run
CI held -2: its branch added `records/decisions/D-X/D-X.220.toml`, an id reserved for STATIC-MALLOC-LINK-ROUTE
(the branch this chain builds on created D-X.220; STATIC-MALLOC-REALLOC-KEY rewrote it into this story's decision).
Coordinator note 12-10T22:52Z: change only the decision id, gate, hand back; no measurement redone.

## Step 0
clippy and `cargo xtask static` on the inherited head 1b279e094 (mei): both rc 0.

## What changed (f7a95bcfc)
* `ops reserve --story STATIC-MALLOC-REALLOC-KEY-3 D-X` -> D-X.225.
* `records/decisions/D-X/D-X.220.toml` moved to `D-X.225.toml` with `id = "D-X.225"`; every citation the branch
  added (outside handoff/) now names D-X.225: conformance/c/x_internal_alloc_static_malloc_only.c,
  crates/boundary/src/caller_alloc.rs, csys/src/machine/entry.S, docs/release-notes.d/STATIC-MALLOC-REALLOC-KEY.md,
  records/decisions/D-X/D-X.156.toml, xtask/src/coldbss.rs, xtask/src/so.rs. 20 lines, each differing only in the id;
  no line length changed. `git grep D-X.220 -- ':!handoff'` finds nothing.
* Against next the branch now adds one record, D-X.225 (`git diff --name-status --find-renames --diff-filter=AR
  origin/next...HEAD -- records/`); no rename is visible against next (D-X.220 never was on next).
* tools/resolve_dx.py did not apply: it resolves conflict markers in a decision TABLE; there is no conflict and the
  decisions are record files. The rename was done by hand in the scope assign_placeholder.sh --rename uses (files the
  branch changed against next, outside handoff/); that script itself is the coordinator's (its own clone, pushes).
* handoff/ notes of earlier runs still say D-X.220: they are history (not edited).

## Jobs (mei, head f7a95bcfc code)
* precheck on mei (foreground, inherited code + renumber, before the gate): GREEN (35 checks).
* `cargo xtask affected --list --base origin/next`: tier Direct, 248 of 326 targets, 156 of 167 conformance programs;
  FULL lines (the train's): crates/boundary/build.rs, csys/src/machine/entry.S, csys/src/machine/realloc.S,
  xtask/src/coldbss.rs, xtask/src/so.rs (the chain's changes against next).
* static-malloc-realloc-key-3-gate (`cargo xtask affected --run`) and static-malloc-realloc-key-3-plants (the -2
  plants file, handoff/STATIC-MALLOC-REALLOC-KEY-2-plants.txt, 3 plants; dir /mnt/zram/claude/STATIC-MALLOC-REALLOC-KEY-3/plants-1):
  submitted 23:06Z; still queued in mei's slot queue at hand-back, behind a snapshot's batch (snap-20261210-2-*,
  about one start per 10 min). Handed back PENDING JOBS naming both.

## Open
* STATIC-MALLOC-LINK-ROUTE's D-X.220 is no longer in this branch's tree: its static-arm decision ("decided at the
  library's first need") is replaced by D-X.225 here. If that branch is closed as absorbed by this chain, its
  reservation of D-X.220 can be released (coordinator's call).

## Not to redo
Everything in the -2 note (trace tooling, exact setloc +0, start-up pair, per-call counts).

## Exact next step
None for code. If the gate or a plant fails, the cause is in the inherited code (this run changed ids in comments and strings only): read ~/logs/static-malloc-realloc-key-3-{gate,plants}.log on mei.
