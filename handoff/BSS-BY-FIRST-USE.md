# BSS-BY-FIRST-USE handoff (leg 2, INCOMPLETE: do not land as it stands)

Branch task/bss-by-first-use, stacked on origin/task/static-archive-split-4 (merge base b48f812e0). Head: see the
last commit (layout fix b8e72b4a9 + this handoff). Role keke:~/w/r3, synced with `--base origin/task/static-archive-split-4`.

## Decisions in force (D-X.249; coordinator answer to #11440)

- `global_locale::SLOTS`: INLINE 1024 -> 36 (one 4 KiB page, page-aligned), a first-call entry of
  `crates/libc-so/startup-state.list`; spill chunks (D-7.20) beyond. b8e72b4a9 moved the entry to the END of the
  first-call tier (after `intl::RESOLVED`). It also changed `init_startup_data_pages_hold_at_every_data_phase` to find
  SLOTS by the map's symbol line inside a bare `.lbss` input (the split archive gives a first-call entry a bare `.lbss`
  section; the old lookup by `.lbss.<symbol>` name failed). A size of 4096 or less must be in the list: the access test
  refuses a start-up-touched object of up to 8 KiB outside the cluster.
- `classes::FILE_TABLES` removed: `ClassTable::for_file(perm)` makes a compiled view's table in the permanent arena.
- `heap::RESERVE_MEM` and `classes::POOL` stay static (agreed).

## Measured (counts2, dacd70239 vs b48f812e0, keke)

- libc.so.6 .bss 765 488 -> 380 432 B. Dynamic probe VmSize at main 11 924 -> 11 548 kB (VmRSS 1124 -> ~1060 kB).
  Static kit .bss -380..-384 KiB per program (seq 729 024 -> 335 808). Static probe VmSize: not measured (measure.sh's
  niji-cc found no include/ in ~/wl/products/<sha>-release-dyn; use the role's target/niji instead).
- wl_count instructions:u: flat (every row 1.0000 except static printf-loop 1.0003).
- **Page faults: WORSE on nearly every row**: about +3 per process dynamic, +4 static (seq 142 -> 145; printf-loop
  1 620 125 -> 1 680 126; static printf-loop 880 128 -> 960 125). That breaks the brief's bar.

## Cause found (keke, static kit seq, LANG=C, perf page-faults -d)

Image and mmap faults are equal; the stack has +4 pages (5 -> 9) at a 0x1000 stride, same page offset: a stack
probe of a ~20 KiB frame. `ClassTable::for_view` calls `perm.value(ClassTable::new())`: a 17 KiB table by value is
built on the stack (and probed) in a frame on the setlocale path, even when no compiled view is made. Under a
compiled locale it also writes 17 KiB of zeros into arena pages (the old .bss slot was touched only where used).
Gate2 (dacd70239) also failed the two layout tests b8e72b4a9 addresses (fork child with threads 8 > FORK_MT_BOUND 7,
SLOTS not found in .lbss); b8e72b4a9 is NOT verified (gate3/plants3 cancelled before they started: the head must
change anyway).

## Exact next step

1. Systemic fix: a permanent-arena primitive that hands back fresh ZEROED memory for a type whose all-zero bytes are a
   valid value, written in place (no by-value temporary, no zero fill of fresh mmap pages): e.g. `Permanent::zeroed<T:
   Zeroable>()` (in niji-boundary's arena, UNSAFE category as the arena's other uses). `for_view` uses it. Then check
   no other `perm.value(<large>)` exists (grep `value(` with large types).
2. Sync, then gate + plants (handoff/BSS-BY-FIRST-USE.plants, new RAM dir plants-4) + counts (measure.sh, with the
   static probe fixed). Bar: every wl_count page-fault row <= base; the stack fault count of kit seq LANG=C back to 5.
3. Percall: base tree for cbench is built at keke:~/work/bss-by-first-use/base-tree (target 641 MB);
   ~/work/bss-by-first-use/percall.sh (use `--only cbench_locale,cbench_malloc`) measures base then r3.

## Superseded jobs (keke)

gate (8529d15, layout red), gate2 (dacd70239, 2 layout reds), plants (msg fixed), counts (stale), percall (wrong
args), gate3/plants3/percall2 (cancelled: head must change). plants2 on dacd70239: 3/3 CAUGHT (the plants' code is
unchanged in b8e72b4a9 but will change with step 1).
