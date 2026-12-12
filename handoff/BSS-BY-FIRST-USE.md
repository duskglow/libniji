# BSS-BY-FIRST-USE handoff (leg 1 -> refresh)

Branch task/bss-by-first-use, stacked on origin/task/static-archive-split-4 (merge base b48f812e0). Head: dacd70239.
Role keke:~/w/r3, synced with `--base origin/task/static-archive-split-4`.

## Decisions in force (D-X.249; coordinator answer to #11440)

- `global_locale::SLOTS`: INLINE 1024 -> 36 (one 4 KiB page, page-aligned), declared in the first-call tier of
  `crates/libc-so/startup-state.list`; later entries use the existing D-7.20 spill chunks. 36, not 64: at 64 the
  table was an 8 KiB start-up-touched static outside `.data1`; gate `bss-by-first-use-gate` (head 8529d15) failed
  `hot_text_products::init_startup_data_accesses_are_in_the_data1_cluster` and
  `init_data_clusters_hold_at_every_text_phase` (fork child with threads 8 pages > FORK_MT_BOUND 7). dacd70239 is
  the fix; gate2 checks it.
- `classes::FILE_TABLES` removed: `ClassTable::for_file(perm)` makes a compiled view's table with `perm.value`
  (boundary's permanent arena) for the first 16 views; later views or ENOMEM get WALK_TABLE. Test
  `locale::tests::compiled_view_tables_are_made_at_view_build` (crates/core/src/locale/mod.rs).
- `heap::RESERVE_MEM` and `classes::POOL` stay static (coordinator agreed; reasons at the arrays and in D-X.249).
  No follow-up for POOL.

## Jobs (keke), started on head dacd70239 at about 03:25Z

- `bss-by-first-use-gate2` (direct gate), `bss-by-first-use-plants2` (handoff/BSS-BY-FIRST-USE.plants, 3 plants,
  dir /dev/shm/claude/bss-by-first-use/plants-2), `bss-by-first-use-counts2` (~/work/bss-by-first-use/measure.sh:
  wl_count dynamic + static vs b48f812e0 on seq printf-loop sort-enUS ls-l-enUS grep-i-utf8 gawk-utf8 du gzip-c sort-C,
  then VmSize/VmRSS at main of a probe, static and dynamic, and `size` .bss of libc.so.6, static empty/probe and
  the static kit, BASE and NEW; lines `measure:` and `==`/`--` sections in ~/logs/bss-by-first-use-counts2.log).
- Superseded: `bss-by-first-use-gate` (failed, fixed by dacd70239), `bss-by-first-use-plants` (2 caught, 1 WARN-NO-MSG:
  never-made plant caught by "one allocation per view"; msg fixed), `bss-by-first-use-counts` (stale code, killed),
  `bss-by-first-use-build` (clippy + so on 3705057, rc 0).

## Exact next step

1. `ssh keke '~/bin/jobwait bss-by-first-use-gate2 bss-by-first-use-plants2 bss-by-first-use-counts2'` until done.
2. Gate red: read the FAIL lines; a start-up layout bound again means SLOTS placement (try `so-only` or a
   different tier) — do not grow INLINE back.
3. From counts2: VmSize at main BASE -> NEW (expect about -380 KiB: 112 KiB - 4 KiB SLOTS + 272 KiB tables), .bss
   deltas, and no wl_count row worse (instructions, faults). Per-call locale/heap rows were not run: the hit path,
   the heap and lookups below index 36 are unchanged code; run `cargo xtask bench --compare --counters` on a locale
   row if the hand-back must name a percall job.
4. Write handoff/reports/BSS-BY-FIRST-USE.json (impact: size VmSize, measured numbers), `ops handback-check
   BSS-BY-FIRST-USE --head <sha> --jobs "..."`, hand back.
