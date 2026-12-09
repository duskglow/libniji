# HEAP-DESIGN-ANALYSIS handoff

* Branch `task/heap-design-analysis`, base b2af8d87f (origin/next). Deliverable: `docs/plans/HEAP-DESIGN-ANALYSIS.md`
  (no code change).
* Answer: speed is sound (0.64x to 0.94x stock instructions on ls, du, tar, sed, sort; keke). Four footprint gaps share
  one root, the 256 KiB single-class thread-owned slab, and need cross-cutting designs on the existing structure, not
  a rebuild: G (a growth span for blocks that grow past 2 KiB), M (bitmaps sized by need, out of band), R (automatic
  release of empty slabs), C (classes 1 to 4 KiB: measure first).
* Queued-story impact: HEAP-GROWTH-IN-PLACE's premise is partly wrong on keke. du's extra pages are `memmove` into
  slab windows; large blocks already `remap`. Re-scope it to G (decision D1). LS-HEAP-FOOTPRINT: 13 of its +41
  anonymous pages are metadata, so M should meet its row <= 1.10; the rest is per-class pages, inherent.
* Decisions open (owner): D1 to D5 in §6 of the plan.
* Do not redo: the probe (`keke:~/tmp/heapda/hp.c`, `run.sh`) and the fault classifier (`fa.py`, `fa_run.sh`) are in
  keke:~/tmp/heapda with their outputs (`out1.txt`, `fa/*.txt`). `validation/wl_alloctrace.sh <sha> du` picked the
  dynamic kit and recorded 1 call (TOOLING, not debugged): do not rely on it for static-kit traces until fixed.
* Exact next step: the owner rules D1 to D5; then HEAP-GROWTH-IN-PLACE (re-scoped to G, with the probe's grow rows as
  acceptance) and LS-HEAP-FOOTPRINT (M) can be briefed.

## Final state (leg 2, 2026-12-09 ~01:45Z)

* `heap-design-analysis-gate` (leg 1) ran on the stale role sync a64ca0299 and was red on lab-names only (fixed in
  4c95f5d60). Leg 2 re-synced the role (tree c218a9323, head b698fa74d) and ran `heap-design-analysis-gate2` on keke:
  rc 0, `affected: ok`. Run complete; nothing left to do for this story but the owner's rulings D1 to D5.

## Refresh state (2026-12-09 ~01:30Z, superseded by the final state above)

* Plan and handoff are complete and pushed. Head 4c95f5d60 + this handoff commit (prose only).
* Gate `heap-design-analysis-gate` on keke (role n4): started by `jobrun heap-design-analysis-gate gate -- ~/bin/gate 16G cargo xtask affected --run`, still QUEUED for a slot at 01:18Z. The role was synced at a64ca0299; the later commits change only docs/ and handoff/ (prose).
* Next leg, exactly: (1) wait until `grep ^heap-design-analysis-gate ~/logs/jobs.tsv` on keke has a row (rc 0, log has `affected: ok`); (2) `bash ~/src/liella-ops/tools/sync_role.sh --story HEAP-DESIGN-ANALYSIS --base origin/next <worktree> keke n4` (it was BUSY while the gate was queued); (3) set `head` in handoff/reports/HEAP-DESIGN-ANALYSIS.json to the final head, commit, push, sync; (4) `ops handback-check HEAP-DESIGN-ANALYSIS --head <final> --jobs keke:heap-design-analysis-gate` (the earlier red was lab-names, fixed in 4c95f5d60); (5) hand back with `JOBS: heap-design-analysis-gate`.
