# LAYOUT-DYN-TRACE: libc.so.6's hot group from a dynamic trace at build (leg 4, LAYOUT-DYN-TRACE-2: done)

Branch `task/layout-dyn-trace-2` (continues `task/layout-dyn-trace`), stacked on `task/hot-tracer-int3-2`
(9cb5103a6), not on current next. Role keke:~/w/n2. Scripts in `~/w/.scratch/LAYOUT-DYN-TRACE-2/`, on keke in
`~/work/LAYOUT-DYN-TRACE-2/` (tools/: measure_keke.sh, cnt.c, setinterp.py, validation/loader_proof.c from next).

## Design (in force; D-X.229)

libc.a keeps libc's static list. `ldso_trace.sh` also traces libc.so.6's functions (`HOT_TEXT_LIB`) in `./true`
and `./tool <dir>`; `hottext::so_lists` makes libc.so.6's list (libc's keys, then tier `dynamic`);
`so.rs::relayout_libc_so` relinks libc.so.6 from it; `check_so_plan` holds the published library to its plan
(order between list keys, no foreign function in the group, every traced function inside a member).

## Leg 4 (this run)

- gate2 red, two causes, both this branch's own: clippy `type_complexity` on `so_plan_errors`' tuple binding
  (split in two), and `trace_writes_the_names_at_one_address_in_byte_order` still matched the interpreter-only
  line `... if ldso else names` after the tracer chose by `image` (interpreter or library). The test now checks the
  `image` choice; plant `trace-lib-names-unrebased` (8 plants, 8 caught).
- counts2/counts3 red: `validation/loader_proof.c` is not in this stack (it landed on next later), so the role
  tree never had it. The counts compile next's copy from the tools dir.
- Measurement artefact found: the products' real path length moves instruction counts (`.../base` vs `.../after`,
  one character: gawk +130, grep +63, diff +62 between sides). An A/A run at equal-length paths
  (`layout-dyn-trace-2-aa`) put identical products within +-3 instructions. The table of record uses copies at
  equal-length paths (pb, pa, ph).
- `layout-dyn-trace-2-headcounts`: the final head's uncached full-profile build (849 s; trace-at-build 87.5 s,
  -ldso 37.5 s, libc-dyn-layout 12.1 s); 62 dynamic keys, 527 members in plan order, 174 traced functions all
  inside; its libc.so.6 function table is identical to the after snapshot's. Head vs base, median of 11 (all runs
  equal): no row more instructions (-0 to -6) or faults; faults down in 20 of 23 rows: empty dynamic main 56 -> 54,
  ls /usr 124 -> 118, gzip 78 -> 74, sort 226 -> 221, every --version row -1 to -2 except make (139, equal).
  Estimates in the brief were -4 and -16: the measured gain is about half and 40% of them.

## Open

- Not rebased: next gained `so.rs` changes (libc.so.6 data start-up cluster, LIBC-DATA-STARTUP-PAGES-2) and
  `validation/loader_proof.c`; the merge to next has to reconcile `so.rs`.
- The premise's per-program counts of functions outside the group were not recounted on next (needs a next build
  plus traces); next still has no dynamic libc.so.6 text trace (only the static list and ldso's own).

## Not to redo

Gate, plants and counts on head (see the report). Snapshots: `/dev/shm/claude/LAYOUT-DYN-TRACE/{base,after}`,
`/dev/shm/claude/LAYOUT-DYN-TRACE-2/{pb,pa,ph}` on keke.

## Next step

Land through the train after LAYOUT-DYN-TRACE's base (HOT-TRACER-INT3-2) lands; resolve `so.rs` against next.
