# PERF-NUM-PARSE-CURSOR handoff (leg 2)

Branch `task/perf-num-parse-cursor`, head 9c81ba363 plus this record, stacked on `task/text-cursor-7` (c8fe40621;
sync with `--base origin/task/text-cursor-7`). Role keke:~/w/r4. DO NOT LAND: the T = 0 bar is not met (table below).

## Done (leg 2)

- Static clean on 7fc15f445 (job perf-num-parse-cursor-lint3): fuzz `digits_dots` passes `Known`; the stale
  measure-sites rows (29) and `norow` lines (11) are gone.
- 267186ab9: `Source::digits` multiplies and adds unchecked below `SAFE = 1 << 58` (36 * 2^58 < 2^64), checked
  above; unit test `the_digit_run_saturates_at_the_top_of_every_base` (u64::MAX in every base 2..36, a larger
  last digit, one digit more). The small engines read through a cursor are `#[inline(always)]` (num::a64l,
  radix64_value, net::ether::read, inet_compat::{number, parts, aton}), so the ZText stays in registers.
- 37d0be70a: tail limits tightened for the rows now flat-ish (a64l 18, strtoul/strtoull/strtoul_hex 16,
  strtod/strtof/atof 74, inet_aton/inet_addr/ether_aton 5); strtoul plant anchored to one export.
- 9c81ba363: a saturated run takes its digits without the checked multiply (wcstol_digits had gone 24.8 -> 30.7
  per unit with 267186ab9; this fix is NOT yet measured).
- Plants file handoff/PERF-NUM-PARSE-CURSOR-plants.txt: 7 lines (added `digit-safe-bound`).

## Measured (keke, Zen 1, static libc.a, instructions per call at T = 0, scratch harness cnt.sh: 1M calls minus
an empty call; agrees with waste-counts' T = 0 column)

    row                  leg-1 head  37d0be70a  glibc  bar (next)
    strtoul "12345"      281         262        198    <= 225
    strtoul16 "0x7fff"   321         307        202    <= 249
    strtol "12345"       303         284        194    <= 139 (retired STRTOL_HEAD path)
    strtod "1.5"         387         387        685    <= 238
    a64l "abc"           144          57         43    <= 93   MET
    inet_aton            548         479        656    <= 431
    ether_aton           508         411        247    <= 246

waste-counts on 37d0be70a (job perf-num-parse-cursor-counts3, killed in its bench step when superseded): run rows
red: `strtod_digits` 119.4 per unit (limit 51.1; leg 1's strtod-through-ZText re-parses the head as it doubles,
2.3x) and `wcstol_digits` 30.7 (limit 24.8; fixed in 9c81ba363, unmeasured). Tail rows strtol/atoi/atol/
strtoimax keep limit 1 but measure about 14 (a constant step: the run ended by a terminator vs by NUL): red until
fixed; not loosened (RULING NEEDED if the step is accepted).

## Where the T = 0 cost is (gdb single-step of one call, libniji only)

- strtoul "1": 178 vs "" 86: the first digit costs ~92 (seek setup, ZText field write-back at NUL: 4 stores,
  `taken` arithmetic, the re-peek after the run, `used`); then ~17 per digit. Fixed cost is in
  `num_compat::strtoul<ZText>` (one out-of-line function: 6 pushes, spills).
- strtod "1.5": parse_float_text<ZText> 290, export 49, learn_at 38 (the 8-unit head read unit by unit).
- ether_aton: read ~20 per unit through peek/bump/peek; boundary wrapper + slot ~90 (pre-existing).
- Shared cause: ZText's unit-by-unit head (HEAD = 8, `read_next` per unit, `known` bookkeeping per unit). An
  aligned page-safe block read (16 bytes, NUL found by a vector compare, the way `learn_at` already reads to the
  64-byte boundary after the head) would reveal a short number in one step and make peek a compare and a load.
  That is TEXT-CURSOR's primitive (D-4.74): a design change for its owner or a ruling, not done here.

## Exact next step

1. Results of perf-num-parse-cursor-gate4, -plants4, -counts4 (queued or running at hand-back; code head 9c81ba363).
   `ops handback-check` on 7c534dff6 is red (lint, purity): origin/next has two bench/waste/measure-sites.tsv
   `tier-name` rows naming `parse_i64_short` and `strtol_short`, which this branch retires; at the merge with next
   delete both rows (not on this branch, so nothing to delete here).
2. Float entry: parse_float_text on a ZText: one parse, no re-parse on doubling (strtod_digits run row back <= 51,
   T = 0 <= 238).
3. ZText head as a block read (above), then strtoul/strtol/ether_aton fixed cost; strtol T>0 step to <= 2.
4. Page-end test for the narrow parsers if none covers them.

## What not to redo

Leg-1 baseline table (in git history of this file), the export plumbing, static fixes, the SAFE test and plant.
