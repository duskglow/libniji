# PERF-SPAN-CURSOR-2 handoff

Branch `task/perf-span-cursor-2`. The leg's head is in handoff/reports/PERF-SPAN-CURSOR-2.json. Host keke (Zen 1), role n4.
This leg only merges origin/next (78e90c659, merge commit f01c75f72) into PERF-SPAN-CURSOR's work and resolves the
conflict. Its work and the open next steps are in handoff/perf-span-cursor.md; they still hold.

## Conflict resolution
- bench/waste/limits.tsv: each row keeps the tighter limit its own measurement supports: strverscmp_diff0 2 (this
  branch), wcschr / wcscmp_diff0 / wcscoll_C_diff0 / wcsspn 0 (next, d1896438a). No limit loosened.
- crates/core/src/text/source.rs: next's `compare_step` (helper of `compare`) and this branch's version-compare
  engine (`byte`, `compare_versions`, `integral_runs`, `fraction_runs`) were added at the same place. Both are kept:
  `compare_step` beside `compare`, the version-compare block after `compare_windows`. Against next the file differs
  only by that block.

## Proof on the merged head
- Inherited head 58ea58212: clippy and static clean before the merge.
- Merged head: clippy, static clean; direct gate perf-span-cursor-2-gate rc 0; plants perf-span-cursor-2-plants
  5/5 caught (handoff/PERF-SPAN-CURSOR-2-plants.txt); counts perf-span-cursor-2-counts (see the report's impact).

## Next step
Land. Then handoff/perf-span-cursor.md "Not done / next" (strcasestr through the cursor, the SR record for the fixed
T = 0 gaps) for the next story.
