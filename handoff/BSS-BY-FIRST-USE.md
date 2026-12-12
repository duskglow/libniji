# BSS-BY-FIRST-USE handoff (leg 4, BSS-BY-FIRST-USE-2)

Branch task/bss-by-first-use-2 (continues task/bss-by-first-use; its stack base STATIC-ARCHIVE-SPLIT-4 has landed,
merge base with next b48f812e0). Role keke:~/w/n2, synced with `--base origin/next`.

## Decisions in force (D-X.249; coordinator answers #11440, #11533)

- `global_locale::SLOTS`: INLINE 1024 -> 36 (one 4 KiB page, page-aligned), the last first-call entry of
  `crates/libc-so/startup-state.list`; spill chunks (D-7.20) beyond.
- `classes::FILE_TABLES` removed: `ClassTable::for_file(perm)` makes a compiled view's table in the permanent arena,
  built out of line (`#[cold] #[inline(never)]`) so no process enters the 17 KiB frame unless a view gets a table.
- `heap::RESERVE_MEM` and `classes::POOL` stay static (agreed, reasons at the arrays and in D-X.249).

## Leg 4

- 99103ae58: the verify lint red (clippy::collapsible_if in hot_text_products.rs, this branch's own SLOTS check;
  origin/next does not have that code) fixed with a let-chain.
- 8072abdd0: the gate red every leg had (gate, gate2, gate4: `init_data_clusters_hold_at_every_text_phase`, forkmt
  child 8 > FORK_MT_BOUND 7 at every lbss/data pad) traced and fixed. perf record of the probe's last fork child
  (scratch forkmt2.sh, products of `cargo xtask so`): the extra fault is `fork::child_reset` ->
  `spawn::after_fork_child` READING `spawn::SHELL_USERS`, an ordinary `.bss` word that with the large tables gone
  landed alone on page 0x750000. A threaded fork takes SHELL_LOCK in lock_all, which sets USED_SPAWN, so every
  threaded fork child reads it: it belongs in the list's `cluster fork` (D-X.235) and is there now. Leg 2's cause
  (SLOTS after MAPS) was wrong; its comment is replaced. (The wl_count release products did not show the fault:
  their layout differs; check layout faults on `cargo xtask so` products.)
- Systemic gap seen, not done (scope of this leg was what blocks landing): nothing checks that a word a reset step
  READS under a bit that lock_all sets is in `cluster fork`; the cluster is kept by hand ("A lock added to lock_all
  joins this group" covers locks, not counters). Candidate check: the access test could fault-trace the forkmt child
  and refuse a `.bss` page outside the clusters.

## Jobs (keke) on 8072abdd0, one after another

gate2 (`bss-by-first-use-2-gate2`), then plants (`bss-by-first-use-2-plants`, handoff/BSS-BY-FIRST-USE.plants), then
counts (`bss-by-first-use-2-counts`, ~/work/BSS-BY-FIRST-USE-2/measure.sh: wl_count dynamic+static vs b48f812e0,
VmSize/RSS probes, .bss; the static probe now compiles with NIJI_SYSTEM_HEADERS=1 and its build is informational).

## Leg 4 end: coordinator ruling on #11618 = option (2), in progress (WIP commit)

Finding: the compiled-locale table build cost ~+9 faults per en_US process (counts4: ls-l-enUS +60 dyn / +70 static
over 10 processes, sort-enUS +7/+9; perf of static ls -l: make_view_table 5 stack-probe pages + ~4 arena copy pages).
Ruling: keep FILE_TABLES static, land only the SLOTS half, after showing ls-l-enUS and sort-enUS faults back to base
(dynamic and static, release) and VmSize down ~112 KiB. Option (1) (boundary zeroed arena) is NOT started here.
Done in the WIP commit: crates/core/src/locale/{classes,mod,view}.rs and D-5.10's row restored to b48f812e0
(POOL keeps its static-reason comment).
Remaining, in order:
1. D-X.249 row (plan/07-decisions/x-implementation-decisions.md): rewrite: moved = SLOTS only; kept static =
   RESERVE_MEM, POOL and FILE_TABLES (why: a compiled view's table built at view build cost ~9 faults per en_US
   process, numbers above). Release note docs/release-notes.d/BSS-BY-FIRST-USE.md: drop the class-table part.
   grep the tree for FILE_TABLES / for_file(perm) / make_view_table / D-X.249 leftovers.
2. Plants: the three in handoff/BSS-BY-FIRST-USE.plants target removed code; replace with one plant on SLOTS, e.g.
   crates/legacy/src/global_locale.rs `#[repr(C, align(4096))]` -> `#[repr(C)]`, caught by
   hot_text_products' SLOTS page-boundary check (msg:not on a page boundary), or `INLINE: usize = 36` -> `= 37`
   (two pages). Delete handoff/BSS-BY-FIRST-USE-plants.txt (results of the old plants) or replace it.
3. clippy + static, sync (--base origin/next), gate, plants, then counts (~/work/BSS-BY-FIRST-USE-2/measure.sh on
   keke, label e.g. bss-by-first-use-2-counts2); bar: every wl_count fault row <= base, VmSize ~ -112 KiB.

## Option (1), not started (its own story only if per-call shows the arena costs nothing; #11533, #11618)

Under a COMPILED locale the class table is still built by value and copied into the arena. Ruling: a boundary-side
zeroed arena (`Permanent::atomic_u32s::<N>()`, ClassTable stage1 behind a reference) only if per-call
cbench_locale on release shows the extra load costs nothing against origin/next; otherwise keep the cold build.
Not measured yet: `~/work/bss-by-first-use/percall.sh --only cbench_locale,cbench_malloc` is the starting point.

## Exact next step

The "Remaining, in order" list above (leg 4 end), from step 1. Jobs gate2 and plants on 8072abdd0 are superseded by the
WIP commit (FILE_TABLES restored); counts on 8072abdd0 was stopped.
