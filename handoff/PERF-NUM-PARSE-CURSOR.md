# PERF-NUM-PARSE-CURSOR handoff (leg 6: PERF-NUM-PARSE-CURSOR-3, refresh leg 2)

Branch `task/perf-num-parse-cursor-3`. Role mei:~/w/s4 (Skylake-SP; sync `--base origin/next`). Job scripts on mei in
~/work/PERF-NUM-PARSE-CURSOR-3/: rel.sh <tag> (release so, libc.a and its disassembly kept in /dev/shm, release
waste-counts), link.sh (links tailcost against a saved libc.a), cs.sh (rel.sh, then clippy and static).

## Open: challenge #11488 (decides whether this branch lands)

Release counts on mei, same harness, instructions per call at T = 0 / T = 4000:

| row | origin/next 89f60d855 | this branch |
|---|---|---|
| strtol, strtoimax | 134 / 135 | 228 / 229 |
| atoi | 135 / 136 | 229 / 230 |
| strtod | 268 / 351 | 350 / 439 |
| strtof | 267 / 352 | 347 / 436 |
| strtoul, strtoull | 278 / 589 | 228 / 229 |
| strtoul_hex | 309 / 620 | 264 / 265 |
| strtod_digits (run, per unit) | 63.07 | 63.42 |

(jobs perf-num-parse-cursor-3-next-relcounts, perf-num-parse-cursor-3-rel-v2.) Against next, the no-tail call of
strtol/atoi/atol/strtoimax/strtod/strtof/atof is 30-70% slower; only the unsigned rows and long tails gain. Earlier legs
compared with the inherited head (cursor-2), never with next, so #11332's strtod t0 350 locks in a value 82 above next.
Ruling #11488 (coordinator, 03:40Z): do not land as is. The next leg keeps next's heads for strtol/atoi/atol/
strtoimax/strtod/strtof/atof; only rows no worse than next at every tail length (T = 0, short, 4000) move to the
cursor: strtoul and strtoul_hex. T = 0 matters most. Not the aligned block head (CURSOR-HEAD-BLOCK measured it false,
#11212). Every bound is set from origin/next's release values and compared against next, never the inherited head.

## Done (this leg)

- The +9 per call on the integer rows (strto_word's `bool` rule) is now +7: the rule is passed as data (`max`,
  `IntParse::ranged`), one body, release tool mode 2/2 windows. Release, mei: strtol 228, strtoul 228 (inherited head
  221/220). Rejected, measured: the body returning the unranged answer for the wrappers to range (strtol 239).
  The remaining 7: the bound kept across the parse (spill and reload) and the saturating add. D-4.78 updated.
- Integer tail rows marked from1 in tailcost.c (#11460 (b)); waste-counts then requires a `t0` line per from1 row.
- Per #11488: the #11332 t0 bounds (strtod/strtof/atof 350/347/350) are replaced by next's release T = 0 counts for
  every from1 row (atof/strtod 268, strtof 267, atoi 135, atol/strtol/strtoimax 134, strtoul/strtoull 278,
  strtoul_hex 309), so release waste-counts on this branch is red on the signed and float t0 rows until the next leg
  restores next's heads (by design: it must not land as is), and
  `run strtod_digits` is next's release value 63.07 (51.1 was a fast-profile number). This branch measures 63.42
  (deterministic, +0.55%); the run slack (+0.5 +2%) lets it pass, so the bound does not catch it: the next leg must
  bring it to 63.07 or below (ruling: the +0.55% must not land).
- Plants file handoff/PERF-NUM-PARSE-CURSOR-3-plants.txt updated for the new code (7 plants; not run).

## What not to redo

The layout cause hunt (two inlined copies), the strtoul-row diagnosis (C23 redirect), the +9 diagnosis (the
compiler kept a range tail per rule; atoi in the static harness goes through the strtoimax export), the next
measurement above.

## Next step

Per #11488: restore next's strtol/atoi/atol/strtoimax and strtod/strtof/atof heads (as on origin/next; keep the
cursor for strtoul/strtoull/strtoul_hex, and the a64l/inet rows only where no worse than next at every T); re-measure
on release against origin/next (rel.sh on a role synced from a clean origin/next worktree gives next's rows); set the
float tail limits and any t0 bounds from next's release values; bring strtod_digits to <= 63.07; update the plants file
(digits-zero-test needs the integer t0 bounds it names, or a new message); then precheck, the direct gate, plants,
release counts, hand back.
