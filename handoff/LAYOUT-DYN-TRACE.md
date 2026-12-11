# LAYOUT-DYN-TRACE: libc.so.6's hot group from a dynamic trace at build (leg 3 of 3: code done, jobs pending)

Branch `task/layout-dyn-trace`, stacked on `task/hot-tracer-int3-2` (9cb5103a6). Role keke:~/w/n1 (sync with
`bash ~/src/liella-ops/tools/sync_role.sh --story LAYOUT-DYN-TRACE --base origin/next <worktree> keke n1`; the
script is mode 644, so run it with bash). Scripts in `~/w/.scratch/LAYOUT-DYN-TRACE/`, copied to keke
`~/work/LAYOUT-DYN-TRACE/`. `jobrun --script` reads the script's text from stdin:
`ssh keke '~/bin/jobrun --script ~/work/LAYOUT-DYN-TRACE/x.sh <label> <kind>' < x.sh`.

## Design (in force; D-X.229)

libc.a keeps libc's static list. `ldso_trace.sh` also traces libc.so.6's functions (`HOT_TEXT_LIB`) in `./true`
and `./tool <dir>` (`dyn_tool.c`), writes `libc.dyn.{true,tool}.names`; `hottext::so_lists` makes libc.so.6's list
(libc's keys, then tier `dynamic`) and signatures (`dyn-<mode>`); `so.rs::relayout_libc_so` lays a copy of
`hot-text.pre-group.a` out from them, relinks libc.so.6 with the first link's arguments, reruns the placement checks,
publishes, then `check_so_plan` holds the published library to its plan: members in plan order, no foreign
function inside the group, and (leg 3) every traced function inside a member. The traced libc.so.6 is the
static-list link (functions run do not depend on placement); no third, ungrouped link.

## Leg 3

- `layout-dyn-trace-after-so2` failed: `ldso_trace.sh` did not parse (an apostrophe inside `"${t:-...'s }"`).
  Fixed (d375453eb). No static check runs `bash -n` over tools/ scripts: INFORMATIONAL in the report.
- `layout-dyn-trace-after-so3` (keke, build, rc 0; crates were already compiled, so `so/total` 219.7 s is not an
  uncached total): `libc-dyn-text: true 47 names, tool 176 names`; 62 keys only the dynamic runs ran (tier dynamic);
  hot group 0x20000-0xbfffe, 527 members in plan order, no foreign function. Steps (base on INT3, same host, other
  load -> after): trace-at-build 87.5 -> 73.9 s, trace-at-build-ldso 21.2 -> 35.9 s, new libc-dyn-layout 11.4 s.
  Before INT3, trace-at-build was 419.5 s (hot-tracer-int3.md), so the added ~26 s keeps the build well under it.
  Static libc.a layout: STARTUP-TEXT-WINDOWS ok, 101 of 101 start-up functions in the group (unchanged contract).
- The prototype's (b) found 10 traced names outside the plan; all are aliases or entry labels of members
  (`__GI_strlen`, `bcmp`, `__memcmpeq`, `readdir64`, `niji_machine_move_avx2_entry`, ...), all inside the group.
  So the build check now covers them: `so_plan_errors(readelf, plan, traced)` (781567f24), new unit cases and plant
  `so-plan-traced-unchecked` (6 plants now).
- Docs: D-X.229 (reserved), `docs/release-notes.d/LAYOUT-DYN-TRACE.md`.
- First plants run (`layout-dyn-trace-plants`, rc 2) found a false red in the plan check on the `fast` profile: two
  drop_glue functions whose names differ only in `.llvm.<hash>` share list key h00372 and the linker ordered them
  against the plan rows. Order is now checked between keys only (7e7b5c57b; unit cases; plant
  `so-plan-key-order-strict`, 7 plants). The first gate (`layout-dyn-trace-gate`, stopped with kill-label: it
  tested pre-fix code) had static red on a home path in this handoff (fixed, 4f863754a); clippy was clean.
- `layout-dyn-trace-counts2` failed (rc 1): its tree copy in /dev/shm had lost validation/ (not explained);
  `layout-dyn-trace-counts3` reads the role tree instead.

## Pending jobs (launched 02:48Z on head 4f863754a's content; keke queue deep)

`layout-dyn-trace-gate2` (gate.sh: clippy, static, `~/bin/gate 16G ... affected --run`), `layout-dyn-trace-plants2`
(plants.sh: plantprod from the after snapshot, `cargo xtask plants handoff/LAYOUT-DYN-TRACE-plants.txt`),
`layout-dyn-trace-counts3` (counts.sh: measure_keke.sh on base and after snapshots, 11 runs, the role tree) -> `~/work/LAYOUT-DYN-TRACE/tools/{base,after}.counts.tsv`
(cols: row, instr median, faults median, faults sorted).

## Exact next step (if a leg or the dispatcher continues)

1. `ssh keke '~/bin/jobwait layout-dyn-trace-gate2 layout-dyn-trace-plants2 layout-dyn-trace-counts3'`.
2. Counts bar: no row worse in instructions or faults; dynamic faults fall. Put the table into the release note and
   the report's impact. If a row is worse, do not land: report it with the row.
3. Plants: copy the run's `results.txt` over `handoff/LAYOUT-DYN-TRACE-plants.txt` results (commit).
4. `cargo xtask precheck --jobs layout-dyn-trace-gate2,layout-dyn-trace-plants2,layout-dyn-trace-counts3 --head <sha>`.

## Not to redo

Base build and snapshot (`/dev/shm/claude/LAYOUT-DYN-TRACE/{base,base.lists}` on keke), the after snapshot
(`{after,after.lists}`, from after-so3; the leg-3 check change does not alter the layout).
