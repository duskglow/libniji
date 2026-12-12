# PERF-NUM-PARSE-CURSOR handoff (leg 7: PERF-NUM-PARSE-CURSOR-4)

Branch `task/perf-num-parse-cursor-4`, origin/next 207202317 merged in (ruling #11511). Role mei:~/w/s1 (Skylake-SP;
sync `--base origin/next`). Job scripts on mei in ~/work/PERF-NUM-PARSE-CURSOR-4/: rel.sh <tag> (release products, a
T = 0/1/200/4000 table from a scratch copy of tailcost.c, then release waste-counts), cs.sh <tag> (rel.sh, clippy,
static). Plants: handoff/PERF-NUM-PARSE-CURSOR-4-plants.txt (9: the branch's changes against next).

## Decisions in force (rulings #11488, #11460, #11511; D-4.78)

- A parser moves to the cursor only where release counts are no worse than origin/next at T = 0, 1, 200 and 4000.
- Every bound comes from release counts and none is above next's: `t0` = the lower of next's value and the
  branch's. The strtod_digits run limit is left to WASTE-LIMIT-STRTOD-DIGITS (coordinator): release counts here are
  red on it at 63.07 against 51.1, exactly as on next.
- WINDOW-BIN-BYTES release stays 2/2 for `tool`.

## Table: release instructions per call, mei, T = 0 / 1 / 200 / 4000

| row | origin/next 207202317 | this branch |
|---|---|---|
| strtol, strtoimax, atol | 134 / 137 / 135 / 135 | 130 / 133 / 131 / 131 |
| atoi | 135 / 138 / 136 / 136 | 131 / 134 / 132 / 132 |
| strtoul, strtoull | 278 / 277 / 317 / 589 | 220 / 221 / 221 / 221 |
| strtoul_hex | 309 / 308 / 348 / 620 | 256 / 257 / 257 / 257 |
| strtod, atof | 268 / 281 / 351 / 351 | same |
| strtof | 267 / 280 / 352 / 352 | same |
| a64l | 85 / 89 / 129 / 401 | 58 / 67 / 67 / 67 |
| wcstol | 258 / 268 / 268 / 268 | 236 / 237 / 237 / 237 |
| wcstoul | 258 / 269 / 269 / 269 | 237 / 238 / 238 / 238 |
| wcstod, inet_aton, inet_addr, ether_aton | next's code | same |
| run strtod_digits / wcstod_digits / wcstol_digits (per unit) | 63.07 / 133.83 / 23.71 | 63.07 / 133.83 / 17.72 |

Jobs: perf-num-parse-cursor-4-next-relcounts-2 (next, kind baseline), perf-num-parse-cursor-4-relcounts-2 (branch
7e45dd730; the final head only tightens the signed t0 bounds).

## Done (this leg)

- Next's code for strtol/atoi/atol/strtoimax (STRTOIMAX head) and strtod/strtof/atof (bounded float head); the
  one-body strto_word/IntParse::ranged removed (nothing left to share). The strtoul family reads through the cursor
  via next's generic `num_compat::strtoul`.
- Reverted to next, measured worse at T = 0: the inet_aton (+11), inet_addr (+21) and ether_aton (+159) cursor parses;
  the parse_float_text digit-run retry skip (strtof +1, wcstod +2 at T = 200/4000, though wcstod_digits fell
  133.8 -> 57.9 per unit).
- Layout: cursor strtoul (2110 B) plus next's strtol_narrow (1936 B, full parse inlined) overflowed the `tool` bin
  (3 of 2, the {tool} group 344 B over). strtol_long (cold, out of line, as strtod_long) fixes it and is 4 instr
  cheaper per call.

## What not to redo

The next measurement above; the layout diagnosis (bin 2 room vs the {tool} group, layout-bins.tsv); the inet/ether
and float-retry measurements.

## Next step (exact; refresh of leg 7)

1. Jobs running on mei for head 5fd2ef5b0 (final code): perf-num-parse-cursor-4-gate-2 (direct gate) and
   perf-num-parse-cursor-4-plants-2 (9 plants, dir /mnt/zram/claude/PERF-NUM-PARSE-CURSOR-4/plants-2). Wait:
   ssh mei '~/bin/jobwait perf-num-parse-cursor-4-gate-2 perf-num-parse-cursor-4-plants-2'; fix what they find.
   Superseded: perf-num-parse-cursor-4-gate and -plants (killed: the head changed when the strtod_digits row went back).
2. After the gate: git fetch; if origin/next moved, merge it (ruling #11511; coordinator: merge next before the final
   counts), sync, then final release counts on the final head:
   ssh mei '~/bin/jobrun --script ~/work/PERF-NUM-PARSE-CURSOR-4/cs.sh perf-num-parse-cursor-4-counts counts fin' < cs.sh
   (the script is installed on mei; send it from the scratch copy or cat it there). Expected: red only on run row
   strtod_digits (63.07 vs 51.1, owned by WASTE-LIMIT-STRTOD-DIGITS, same on next); table as above; tool 2/2.
3. handoff/reports/PERF-NUM-PARSE-CURSOR-4.json; ops handback-check; hand back COMPLETE with the table above,
   JOBS: mei:perf-num-parse-cursor-4-gate-2, mei:perf-num-parse-cursor-4-plants-2, mei:perf-num-parse-cursor-4-counts;
   INFORMATIONAL: the strtod_digits release red (coordinator-owned). Follow-ups: wcstod run gain without the +2 at
   T = 200/4000; inet_aton/ether_aton on the cursor without the T = 0 cost.
