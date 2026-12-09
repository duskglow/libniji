# HEAP-GROWTH-IN-PLACE(-2) (2026-12-09)

Branch `task/heap-growth-in-place-2` (continues `task/heap-growth-in-place`), role keke:~/w/n1 (Zen 1).
Files changed against next: `crates/rt/src/heap.rs`, `crates/rt/tests/heap_and_sync.rs` (LS-HEAP-FOOTPRINT: same
area), plants `handoff/plants/HEAP-GROWTH-IN-PLACE.plants`, record D-3.31.

## Findings (run 1)
* Premise mechanism was false (challenge #9494, accepted). Static `du -s tree` makes ONE realloc; 14282 mallocs of
  264-312 B (fts entries), about 2800 live at the peak. Its "memmove first touch" is small-block fill.
* Bisect: af62ba45a (D-3.26) vs 3c1b0b64b: du static faults 3522 -> 3772 per 10 runs (job heap-growth-in-place-bis-af62).
  The current slab was filled to its end while the class's other slabs held freed, already written blocks.

## Change (D-3.31)
Per-slab touched frontier (record word 7 `R_FRONT`); `K_END` stops the current slab's search there; `refill`
opens the next word, or (cold `reuse_partial`, only when a partial slab exists) makes the partial slab current
when >= 64 of its opened blocks are free. `alloc_small` and the fast paths unchanged; class table untouched
(issue-21 bound kept).

## Run 2: the ls-l-enUS / sed-s +1 fault (ruling #9560) has a cause and a fix
`.data.rel.ro` of the static `ls` grew 0x7fe0 -> 0x8028 (+72 B = three 24-byte panic location records, all in
`make_current`'s frontier line: `CLASSES[c]` index, `div_ceil` divide-by-zero, `clamp`'s assert). It was 32 B
short of a page, so `.data` moved up a page (0x8f8000 -> 0x8f9000) and its written page 0x90f crossed a 16-page
fault-around window (0x910): +1 fault per run. Found with a scratch ELF scanner (lists `file:line:col` of panic
location records whose file matches; base 31 heap.rs records, head 34). Fix 583d4784a: `blocks(c)` first (makes the
index check redundant), `checked_div`, `max/min`. Final static ls: 31 heap.rs records, `.data.rel.ro` 0x7fe0,
`.data` at 0x8f8000 (as base); ls-l-enUS back to 3522.

sed-s static +1 remains, another cause: static sed text grew 0x8c0 (`reuse_partial` +1028 cold, `list` outlined
+599, `refill` +416, `make_current` +290, `malloc_trim` +235, `after_free` -467). That moves
`niji_guard_begin` 0x70fc00 -> 0x7104c0, across the 0x710000 fault-around window edge (page 0x710 newly
faulted; the other text pages only shift by one). sed runs it 8 times, all from qsort (C comparator -> guard
frame, gdb backtrace). No traced layout mode runs qsort's guard path, so the guard functions are not in the hot
group and their fault depends on total text size: layout jitter, ruling asked (recommend accept + a layout
follow-up that traces qsort's guard frame). Dynamic sed-s is unchanged (272 = 272).

## Numbers (keke, Zen 1; base b2af8d87f; jobs heap-growth-in-place-2-counts-static and -counts-b)
| row | base | run 1 head | final static | glibc | final dynamic (base) |
|---|---|---|---|---|---|
| du faults | 3772 | 3632 | 3632 (1.132 -> 1.090x) | 3332 | 4032 (4172) |
| tar-c faults | 436 | 436 | 436 (1.087x) | 401 | 470 (470) |
| ls-l-enUS faults | 3522 | 3532 | 3522 | 3112 | 3932 (3942) |
| sed-s faults | 235 | 236 | 236 | 212 | 272 (272) |
instructions:u within +-0.11% on every row (du -0.27%). The dynamic job (counts-b) exits 1 on du's held level
1.1891x: base is already 1.252x, the branch 1.210x (a pre-existing red the change narrows).

## Notes
* The role is synced with `--base origin/next`, not the stacked parent branch: this story continues the same
  unlanded code, and against the parent tip `affected` selects 0 tests.
* Fragility (not this story's): a static program's `.data.rel.ro` holds every reached panic location record; at
  32 B of slack, any two new panic sites anywhere in libc add a fault to ls-l-enUS.

## Not to redo
The first form (cold `advance` from `alloc_small`) measured the same. gdb FinishBreakpoint tracing is too slow
under load; pagemap-at-exit is the tool. wl_alloctrace.sh ignores WL_LINK=static on the remote side.

## Next step
Target du/tar-c static <= 1.10x: du 1.090x met; tar-c 1.087x met (measured on base b2af8d87f).
CONFLICT: `crates/rt/src/heap.rs` conflicts with next (b6faa1db5, 5f3cdcd30, 0ab0c5325, 7c3a2e649, adf306f48:
bitmaps sized per class, slab index carried to its record). Not a mechanical merge: `K_END`/`R_FRONT` count
bitmap words, which next now sizes per class. The brief named no merge; a continuation that merges next, re-ports
D-3.31, and reruns gate, plants, static counts and the start-up pair is the next step (ruling asked).
Layout follow-up (not this story): give the layout trace a mode that calls qsort with a C comparator so
`niji_machine_guard`/`niji_guard_begin`/`niji_guard_end` join the hot group. Static `.data.rel.ro` of ls has 32 B
of slack before the next page (any two new panic sites in reached code add an ls-l-enUS fault).
