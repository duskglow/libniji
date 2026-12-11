# LAYOUT-DYN-TRACE: libc.so.6's hot group from a dynamic trace at build (leg 6, LAYOUT-DYN-TRACE-4: merge only)

Leg 6 (LAYOUT-DYN-TRACE-4), branch `task/layout-dyn-trace-4` (same commits as `task/layout-dyn-trace-3` 2e696101e,
then merge 97fe585b9 of next 949081c67), role mei:~/w/s3, scripts and logs `~/work/LAYOUT-DYN-TRACE-4/` on mei. The
CI merge conflict was one line: next (TRACE-FORK-EVERY-CLASS) dropped `run_one`'s `first` parameter and selects the
home inferior before each `starti`; this branch added `lib_base()` right above `run_one`. Kept both; the library-mode
rebase still runs after `starti`. next's `safe_statics::check_products` runs after `relayout_libc_so`, so it checks
the relinked library. Proof on the merged tree (mei): precheck GREEN; gate `layout-dyn-trace-4-gate` green (its `so`
ran the library trace on the merged tracer: libc-dyn-text true 48 names, tool 189); plants
handoff/LAYOUT-DYN-TRACE-4-plants.txt (`layout-dyn-trace-4-plants`; tracer plant products: the gate's
target/product/fast/ldso-trace, copied to `/mnt/zram/claude/LAYOUT-DYN-TRACE-4/plantprod`). Counts were not
re-measured (coordinator: merge only; the leg-5 counts below are against next 5d0a916a6). Both rulings are resolved:
#10736 (merge next) and #10796 (land; the `--version`-probe follow-up is owed).

Leg 5: branch `task/layout-dyn-trace-3` (continues `task/layout-dyn-trace-2`). Its base HOT-TRACER-INT3-2 landed, so
origin/next is merged in (coordinator ruling #10736): pre-merge head ed6f6088f, merge af8eb7098 (next ec7e27b3f),
the fixes, then a second merge of next 5d0a916a6 (2b02f97b8: GETOPT-STATE-SO-PAGE's
so-only `.data1` entries, D-X.226, now in `prepare_libc_so_input`, so the relink has them too). Role shiki:~/w/sh5. Scripts: `~/work/LAYOUT-DYN-TRACE-3/` on shiki (headbuild.sh,
basecounts.sh, tools/measure.sh, tools/pages.sh + pages.py: present 64 KiB windows per mapping at exit_group).

## Design (in force; D-X.229)

libc.a keeps libc's static list. `ldso_trace.sh` also traces libc.so.6's functions (`HOT_TEXT_LIB`) in `./true`
and `./tool <dir>`; `hottext::so_lists` makes libc.so.6's list; `so.rs::relayout_libc_so` relinks libc.so.6 from
it. Both links call one input step, `prepare_libc_so_input` (weak exports, then D-X.224's `.data1` move), and one
check sequence, `check_libc_so` (every post-link check and the `.symtab` names). A step added to one link holds the
other (review CR-LAYOUT-DYN-TRACE-2-R1, blocking 1). `check_so_plan` then holds the published library to its plan.

## Leg 5 (this run)

- Review blocking 1 fixed as above. The relink now also runs the export, version and binding checks (the
  `libc-dyn-layout` step: 15.5 s on shiki).
- Review notes: the tracer test's comment fixed (note 1). The library-mode plant now runs `ldso_trace.sh` and is
  caught by its `__niji_libc_early_init` guard, not by the source-text test (note 2). The release note now has the
  merged tree's counts (note 3).
- Plants (handoff/LAYOUT-DYN-TRACE-3-plants.txt): 2 of 2 caught. `relink-without-data-move` puts back the old
  relink input step; `check_relocated_data` refuses `..libc.so.6.tmp.tmp` (the relink's output).
- Counts, head 2b02f97b8 vs next 5d0a916a6, full profile, shiki, median of 11 (every run equal), loader proved per row:
  faults down in 17 of 23 rows (empty dynamic main 50 -> 48, ls /usr 114 -> 109, gzip 72 -> 69, sort 221 -> 217,
  bash -c 174 -> 172, printf 92 -> 90), equal in 4, **+1 in diff --version (101 -> 102) and make --version
  (133 -> 134)**, net -27. Instructions -5 to +1. The first merge (next ec7e27b3f) gave the same pattern. The pre-merge pair (keke, last leg) had no row worse.
- Cause of the two +1 rows (pages.sh): the group region's text windows are the same count on both sides (8). The
  cold text no trace runs spans one more 64 KiB window (diff 9 -> 10, make 13 -> 14), because the group grew by about
  a window and moved the cold code. Data and read-only windows are identical. RULING NEEDED in the hand-back.

## Open

- Ruled (#10796): land with diff/make +1 fault each; the `--version`-shaped probe is an owed follow-up.
- `cargo xtask test` (§9's first start-up check) was not run: it is the FULL gate, which belongs to the train
  (owner 11-19). The second, full-profile `so` plus `hot_text_products`, passed (headbuild).

## Not to redo

Gate, plants, counts on this tree. Snapshots on shiki: `/dev/shm/claude/LAYOUT-DYN-TRACE-3/{pb,ph}`.

## Next step

Land `task/layout-dyn-trace-4` through the train. Then the owed follow-up (#10796): trace a `--version`-shaped probe (getopt_long, version output) so
the code those rows share joins the group.
