# PERF-NUM-PARSE-CURSOR handoff (leg 3: PERF-NUM-PARSE-CURSOR-2)

Branch `task/perf-num-parse-cursor-2`, merged with origin/next (df3115782); code head d0e7a3ccf plus this record.
Role keke:~/w/n3 (sync with `--base origin/next`).

## Why plants4 failed (leg 2)

Its baseline (`cargo xtask so && cargo xtask waste-counts`, unmutated) was red, so no plant ran: run row
`strtod_digits` 119.4 per unit (limit 51.1: the float parse retried its head at every doubling) and the strtol
family's tail rows (limit 1, a constant step of about 10). Both are fixed (below). One red row is left, strtod's
tail (RULING #11332), so the waste-counts plants still cannot run; the test-judged plants run on their own file.

## Done (leg 3)

- Merge of origin/next; the retired `parse_i64_short` and `strtol_short` measure-sites rows deleted, the `Legacy`
  tier-name ceiling 40 -> 38 (8cbc4ed22, #11142).
- 153cbec7d: `parse_float_text` skips the retry while the units learnt since the last parse are all decimal digits
  (that parse ran to the end on a digit, so it would run out again): a long run is parsed about once.
  `Source::digits` returns the unit after the run (no re-peek); `digit_of` is one table load (`DIGIT_VALUE`);
  `Stop::STOPS_AT_ZERO` (new, default false; `DigitRun` sets it): ZText's head loop tests for the terminator only
  where such a stop holds, not per unit. Extends TEXT-CURSOR's primitive (D-4.74); a D row is still to be written.
- d0e7a3ccf: limits lowered to the measured rows: strtoul tail 16 -> 1, wcstod_digits 150 -> 64.0,
  wcstol_digits 24.8 -> 18.8.
- Plants: handoff/PERF-NUM-PARSE-CURSOR-2-plants.txt (10: leg 2's seven, never run, plus float-digit-skip,
  digit-table-upper, digits-zero-test); the test-judged five in PERF-NUM-PARSE-CURSOR-2-plants-tests.txt.

## Jobs on code head d0e7a3ccf (keke)

- perf-num-parse-cursor-2-gate: rc 0 (direct tier, `affected: ok`).
- perf-num-parse-cursor-2-plants: rc 0, the five test-judged plants all CAUGHT (a64l-alphabet, inet-dot,
  ether-colon, digit-safe-bound, digit-table-upper). The five waste-counts plants have not run (red baseline until
  #11332 is applied).
- perf-num-parse-cursor-2-counts (153cbec7d, before the limits commit): rc 1, only strtod/strtof/atof tail red.

## Measured (keke, Zen 1, static libc.a, fast products; instructions per call; harness work/<story>/cnt.sh)

    row                  inherited  now (d0e7a3ccf)  glibc   bar
    strtoul "12345"      242        221              198     <= 225  MET
    strtol "12345"       243        222              193     <= 139 (retired STRTOL_HEAD path)
    strtoul16 "0x7fff"   293        258              201     <= 249
    strtod "1.5"         386        352              685     <= 238
    a64l "abc"            57         57               42     <= 93   MET
    inet_aton            480        480              656     <= 431
    ether_aton           412        412              247     <= 246

waste-counts (job perf-num-parse-cursor-2-counts, 153cbec7d): strtol/atoi/atol tail 1.0 (limit 1, #11141 met);
strtoul 1.0; strtod_digits run 51.43 (limit 51.1, passes); wcstod_digits 63.94; wcstol_digits 18.72;
inet_aton 6 (limit 5, within tolerance); RED: strtod/strtof/atof tail 102 (limit 74, threshold about 91).
T=0 rows were not re-measured on release products (NIJI_FULL_PROFILE=1): budget; that is the next step.

## RULING #11332 (answered, in force; not yet applied)

Measured: strtod T=0 386 -> 352 and T=4000 455 -> 454 against the inherited head, so no input is slower, but the
difference grew 69 -> 102 because T=0 fell. The T>0 extra is the 8-unit ZText head read (29 instructions in
`learn_at`) plus the parse of the head and its decision (73). A variant with one parse call site passed (step 81)
but was 22 slower at T>0, so it was not kept.
Coordinator: not 102, and not the slower variant. Judge the two separately, each tight:
- strtod/strtof/atof tail limit = T=4000 minus the smallest non-zero tail (T=1, or the smallest the harness has),
  set at the measured value with no headroom (flatness in the tail);
- T=0 gets its own instruction bound at its new value (locks the gain in);
- the head-read cost (T=1 minus T=0, #11140) is recorded, not bounded;
- every bound is set from release products (NIJI_FULL_PROFILE=1), not fast;
- strtol/atoi/atol stay at limit 1.

## Exact next step

1. Apply #11332 in waste-counts (xtask/src/waste.rs and bench/waste/tailcost.c: a T=1 tail point for the three
   float rows, the tail judged as T=4000 minus T=1, a T=0 bound kind in limits.tsv); set the bounds from a release
   build (NIJI_FULL_PROFILE=1 cargo xtask so && cargo xtask waste-counts). Record T=1 minus T=0.
2. Re-measure the T=0 rows above on release products (work/<story>/m.sh <role> full).
3. Then the full plants file handoff/PERF-NUM-PARSE-CURSOR-2-plants.txt (waste-counts plants need a green
   baseline), the direct gate, hand back.
4. A D-4.x row for `Stop::STOPS_AT_ZERO` (reserve the id with `ops reserve`).
5. Later: strtod T>0 cost, the 73 in the parse and decision on an 8-unit head (gdb trace by function: tr.sh).

## What not to redo

The merge and row deletions, the digit-run skip, the strtol step (now 1), the plants4 diagnosis.
