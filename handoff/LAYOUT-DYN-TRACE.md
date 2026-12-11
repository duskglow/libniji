# LAYOUT-DYN-TRACE: libc.so.6's hot group from a dynamic trace at build (leg 2 of 3: WIP)

Branch `task/layout-dyn-trace`, stacked on `task/hot-tracer-int3-2` (9cb5103a6). Role keke:~/w/n1 (sync with
`~/src/liella-ops/tools/sync_role.sh --story LAYOUT-DYN-TRACE --base origin/next <worktree> keke n1`). Scripts in
`/home/claude/w/.scratch/LAYOUT-DYN-TRACE/` and copied to keke `~/work/LAYOUT-DYN-TRACE/`. `jobrun --script` reads the
script's text from stdin: `ssh keke '~/bin/jobrun --script ~/work/LAYOUT-DYN-TRACE/x.sh <label> <kind>' < x.sh`
(without `< x.sh` it blocks). Labels used so far: layout-dyn-trace-{base-so,check,try,try2..try6,after-so}.

## Design (leg 1, unchanged; see the WIP commit 967bc9894)

libc.a keeps libc's static list. `ldso_trace.sh` also traces libc.so.6's functions (`HOT_TEXT_LIB`) in `./true` and
`./tool <dir>` (`dyn_tool.c`), writes `libc.dyn.{true,tool}.names`; `hottext::so_lists` makes libc.so.6's list
(libc's, then tier `dynamic`) and signatures (`dyn-<mode>` added); `so.rs::relayout_libc_so` lays a copy of
`hot-text.pre-group.a` out from them, relinks libc.so.6 with the first link's arguments, reruns the placement checks
and publishes. Deviation stated in leg 1: the traced libc.so.6 is the one linked from the static list (functions run do
not depend on placement), no third ungrouped link.

## Leg 2 (this leg)

- Leg 1's "blocker" was the trial script, not the loader: libc.so.6 is a pinned soname (`crates/ld/src/search.rs`
  R14-3 (a): only `LD_LIBRARY_PATH` or `<prefix>/<libdir>`), and `cargo xtask so` passes ldso_trace.sh the by-path
  copy (`native_examples::libc_by_path`, DT_SONAME -> DT_CHECKSUM). The trial passed the raw product. Leg 1's
  INFORMATIONAL (the existing interpreter traces trace a failed start) does NOT hold: withdrawn.
- `dyn_tool.c` stated entries by dirfd (`fstatat`); the tracer's host-read guard reads relative paths as `/name` and
  failed. It now `lstat`s `<dir>/<name>` (as ls does). Header of ldso_trace.sh updated.
- New check `so::check_so_plan` / `so_plan_errors` after publishing: the published libc.so.6's hot group holds its
  plan (`libc-so/layout-bins.tsv`): members in plan order (non-decreasing: aliases), no other function inside the
  group. Prototype (`plancheck.py`) on the base: 491 members, 0 foreign, 1 alias. Unit test
  `so::tests::so_plan_errors_hold_the_group_to_its_plan`.
- Plants file written: `handoff/LAYOUT-DYN-TRACE-plants.txt` (5 plants; not yet run).

## Exact next step

State at the refresh: the first branch build (`layout-dyn-trace-after-so`) ran the unit tests green (so_lists,
so_plan_errors: 2 passed) and then failed: xtask's `ldso_trace` did not copy `libc_nonshared.a` (the tool probe
needs it). Fixed in the last commit; **`layout-dyn-trace-after-so2` (keke, kind build) was RUNNING at the refresh**:
`afterso.sh` = `NIJI_FULL_PROFILE=1 NIJI_SO_CACHE=0 cargo xtask so` in ~/w/n1, then a snapshot to
`/dev/shm/claude/LAYOUT-DYN-TRACE/{after,after.lists}`, the prototype plan check with (b) (traced names not in the
plan), and the `step:` lines. Base trace-at-build 87.5 s; the failed run's trace-at-build was 75.4 s (load differs).

1. `ssh keke '~/bin/jobwait layout-dyn-trace-after-so2'` (or poll jobs.tsv), read the tail of its log. Expected lines:
   `libc-dyn-text: true|tool: N names`, `so: libc.so.6 laid out with its dynamic traces`, `hot group holds its own
   plan`, `step: so/{trace-at-build,trace-at-build-ldso,libc-dyn-layout,total}`. If the ldso trace fails, read
   `target/product/release/ldso-trace.log` (the tool trace failed earlier only on the dirfd stat, fixed). Check that
   `libc.dyn.true.names` contains `__niji_libc_early_init` and that tool's classes differ (the script checks both).
   If plancheck's (b) shows traced names missing from the plan, find why (section shared with others?) before
   deciding whether the check should cover them.
2. Counts (the 18-program table, median of 11, ASLR off, loader proved):
   `ssh keke '~/bin/jobrun layout-dyn-trace-counts counts -- bash ~/work/LAYOUT-DYN-TRACE/tools/measure_keke.sh ~/w/n1 11 base=/dev/shm/claude/LAYOUT-DYN-TRACE/base after=/dev/shm/claude/LAYOUT-DYN-TRACE/after' </dev/null`
   -> `~/work/LAYOUT-DYN-TRACE/tools/{base,after}.counts.tsv` (cols: row, instr median, faults median, faults sorted).
   Bar: no row worse in instructions or faults; dynamic faults fall.
3. Gate (clippy, static, affected): `ssh keke '~/bin/jobrun --script ~/work/LAYOUT-DYN-TRACE/gate.sh layout-dyn-trace-gate gate' < gate.sh`
   (NOTE: gate.sh should run under `~/bin/gate 16G`; check how other stories call it, e.g. jobs.tsv kinds, and
   adjust). Plants: `ssh keke '~/bin/jobrun --script ~/work/LAYOUT-DYN-TRACE/plants.sh layout-dyn-trace-plants plants' < plants.sh`
   (makes plantprod from `after`, then `cargo xtask plants handoff/LAYOUT-DYN-TRACE-plants.txt --dir .../plants-<n>`);
   commit `results.txt` as `handoff/LAYOUT-DYN-TRACE-plants.txt`.
4. Docs: D- row via `ops reserve` (records/decisions/D-27/*.toml shape; the decision: libc.so.6 laid out from libc's
   list plus the dynamic traces, libc.a unchanged, the traced libc.so.6 is the static-list link), a release note
   fragment `docs/release-notes.d/LAYOUT-DYN-TRACE.md` with the measured table, report json, precheck
   (`cargo xtask precheck --jobs <labels> --head <sha>`), `ops handback-check`.

## Not to redo

The base build and snapshot (`/dev/shm/claude/LAYOUT-DYN-TRACE/{base,base.lists}` on keke; base steps: trace-at-build
87.5 s, trace-at-build-ldso 21.2 s, libc-link 5.7 s, ld 23.6 s, total 821.0 s, load ~40).
