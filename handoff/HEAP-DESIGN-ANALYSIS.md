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
