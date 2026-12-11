# PERF-WIDE-CURSOR handoff (leg 1 -> leg 2)

Branch `task/perf-wide-cursor`, head d1896438a (one code commit on next c2f4fa143). Role mei:~/w/s1 (Skylake-SP:
plants dirs under /mnt/zram). Tools: mei ~/work/PERF-WIDE-CURSOR (`counts.sh`/`iter.sh`: so + waste-counts + bench
counters for cbench_memref and cbench_opt; `cmp.py base it1` compares counters-*.tsv niji_instr row by row;
`base/` = next's counters, `it1/` = leg 1's measurement; `dis/` = baseline disassembly).

## Done (d1896438a)

- `text::compare`: `unlent()` tested before each pair (an inlined `ZText::step` folds to its in-place read, no
  `learn_at` call on the path) and the first pair compared before the loop. `Locale::compare_wide` is `#[inline]`.
- Limits: tail rows wcschr, wcsspn, wcscmp_diff0, wcscoll_C_diff0 drop to 0 (they measure slope 0).
- D-4.74 body: one sentence on compare added.
- Plants file handoff/PERF-WIDE-CURSOR-plants.txt (compare-first-pair).

## Numbers (mei, static libc.a, in-tree tailcost `cargo xtask waste-counts`, T = 0/4000; base = next c2f4fa143)

    row               base      leg 1    bar        glibc
    wcscmp_diff0      78/78     31/31    <= 59      29
    wcscoll_C_diff0   105/105   86/86    <= 93      57
    wcsstr            211/211   (211)    <= 145*    44
    bench wcscmp_diff0_4000 67.1 -> 31.0; wcsstr_hit_64 368.5 / miss_64 352.5 (bars 306 / 305): NOT MET yet.

  *The brief's wcsstr bar (167 -> 145) came from TEXT-CURSOR's scratch tool; the in-tree tailcost reads 211 on next.
  The wcsstr row's cost depends on the literal needle's offset in its 16-byte line (see below).

## Measured and reverted (negative, record in the saturation register)

`strz::wide_len` reading HEAD (8) units one at a time, then to the end of that 16-byte line, before the scanner:
wcsstr tail 211 -> 174 and hit_64 368.5 -> 340.7, but miss_64 352.5 -> 387.8 (+10%: the needle "lazy cat" is 8
units, so the head ends just before its terminator and the scanner still runs) and wcslen_4000 2356.7 -> 2390.6
(+1.4%: 8-11 unit reads before the scanner on every long string). Reverted (two rows worse).

## Cause of the wcsstr rows (regression from TEXT-CURSOR, git diff of the merge bb5dbf29b)

The only change on wcsstr's path: the needle measure `wide()` went from the inlined Rust `scan` loop to
`wide_len` (out of line: alignment test, line head of 1-4 units, then `niji_machine_wcsnlen` + cpu::ready + D-4.21
settle). For needles of 2-8 units that call costs more than the old inline loop.

## Exact next step

1. Read the needle through the cursor's head (TEXT-CURSOR's own suggestion), not through `wide_len`: give ZText a
   whole read that reads its head unit by unit first (HEAD + 1 units, so an 8-unit needle's terminator is seen in
   the head) and calls the scanner only past it; wcsstr/wcswcs take the needle through it. wcslen/wcsz stay as on
   next (no wcslen_4000 change). Update the needle's row in bench/waste/measure-sites.tsv if the call changes.
2. Measure with iter.sh (job label perf-wide-cursor-it2), compare with `python3 -I cmp.py base it2`; keep only if no
   row is worse (mem* rows swing +-1-3% between runs on untouched code: layout; TEXT-CURSOR saw the same).
3. Second plant on the wcsstr change; then gate, plants, counts on the final head; report json; hand back.

## Jobs

- `perf-wide-cursor-base2` rc 0 (baseline on next), `perf-wide-cursor-it1` rc 0 (with the wide_len head, reverted).
- Started on d1896438a: `perf-wide-cursor-gate` (direct tier), `perf-wide-cursor-plants2` (plants-2 in
  /mnt/zram). SUPERSEDED: `perf-wide-cursor-base` (rc 128: script ran git in the role), `perf-wide-cursor-plants`
  (killed while queued: /dev/shm instead of /mnt/zram).
- Bench rows changed on untouched code in it1 (memset_64k +3.3%, memset_4k_off +1.6%, memcpy_4k_off +1.2%; re_mt4
  -7..-10%): layout or noise, as TEXT-CURSOR recorded.
