# PERF-NUM-PARSE-CURSOR handoff (leg 8: PERF-NUM-PARSE-CURSOR-5)

Branch `task/perf-num-parse-cursor-5` (on leg 7's branch; origin/next 2134658cb merged in, ruling #11511). Role
mei:~/w/s1 (Skylake-SP; sync `--base origin/next`). Job scripts on mei in ~/work/PERF-NUM-PARSE-CURSOR-5/: rel.sh <tag>
(release products, a T = 0/1/200/4000 table from a scratch copy of tailcost.c, release waste-counts), counts2.sh <tag>
(rel.sh, clippy, static), counts.sh (A/B: the code, then the same with the per-unit terminator test in the digit run).
Plants: handoff/PERF-NUM-PARSE-CURSOR-5-plants.txt (3).

## Decisions in force (rulings #11488, #11460, #11511; D-4.78, D-4.79)

- A parser moves to the cursor only where release counts are no worse than origin/next at T = 0, 1, 200 and 4000.
- D-4.79 (this leg; review CR-PERF-NUM-PARSE-CURSOR-4-R1 blocking 1): `Stop` has no STOPS_AT_ZERO hint; `ZText::seek`
  always tests the terminator. `ZText::digits` calls `unsafe fn ZText::seek_zero_stop` (precondition: the stop holds
  for the zero unit) with a `DigitRun`, which only a `Radix` (2..=36; `Radix::new` refuses the rest) builds.
  `read_integer` takes `Option<Radix>`: the base is checked once, in `strto_int` (its existing check) and as scanf
  constants. Not an `unsafe trait`: the unsafe audit allows `unsafe impl` only in the allocator category.
- strtod_digits run limit: next's 63.07 (WASTE-LIMIT-STRTOD-DIGITS-2, landed); no exclusion needed any more.

## Table: release instructions per call, mei, T = 0 / 1 / 200 / 4000

| row | origin/next (lib code as 207202317) | leg 7 branch | this leg (final) | per-unit test (B) |
|---|---|---|---|---|
| strtoul, strtoull | 278 / 277 / 317 / 589 | 220 / 221 / 221 / 221 | 219 / 220 / 220 / 220 | 230 / 235 / 235 / 235 |
| strtoul_hex | 309 / 308 / 348 / 620 | 256 / 257 / 257 / 257 | 258 / 259 / 259 / 259 | 256 / 261 / 261 / 261 |
| wcstol | 258 / 268 / 268 / 268 | 236 / 237 / 237 / 237 | 236 / 237 / 237 / 237 | 243 / 251 / 251 / 251 |
| wcstoul | 258 / 269 / 269 / 269 | 237 / 238 / 238 / 238 | 235 / 236 / 236 / 236 | 243 / 251 / 251 / 251 |
| sscanf_d | 968 | 968 | 954 / 942 / 952 / 952 | 968 |
| strtol, atoi, strtod, a64l, inet, ether | as leg 7 | | unchanged | |

B was measured on the first version (Radix built inside read_integer: strtoul 226/227, wcstol 242/243); the shortcut
is worth 8 (strtoul), 6 (hex), 8 (wcstol), 10 (wcstoul) at T >= 1 there, so it stays. Next's library code is unchanged
since 207202317 (next's 19 commits touch headers, spec and xtask header tools only). Jobs: perf-num-parse-cursor-5-counts
(A/B, first version), perf-num-parse-cursor-5-counts-c (final code), perf-num-parse-cursor-4-next-relcounts-2 (next).

## State at hand-back

Final code c25ca98d2; later commits touch handoff/ only. Jobs on mei: direct gate perf-num-parse-cursor-5-gate (rc 0);
plants perf-num-parse-cursor-5-plants (3 of 3 caught, dir /mnt/zram/claude/PERF-NUM-PARSE-CURSOR-5/plants-1); release
counts perf-num-parse-cursor-5-counts-fin (counts2.sh: the table's final column reproduced, release waste-counts,
clippy and static all rc 0).

## What not to redo

The A/B measurement; the leg 7 next table; the inet/ether and float-retry measurements (leg 7).

## Open (not this branch)

strtoul_hex is 2 above leg 7's branch (still 51 below next at T = 0). Review notes 2 to 4 and 6 of
CR-PERF-NUM-PARSE-CURSOR-4-R1 (strtol_long #[cold] on unmeasured shapes, t0 bounds only on release counts, strtoul vs
strtoull tail limits 1/16, no __isoc23_strtoul row) and note 1 (a page-end test for the zero-stop seek) are follow-ups.

## Next step

None on this chain once it lands.
