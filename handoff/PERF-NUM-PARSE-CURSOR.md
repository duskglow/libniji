# PERF-NUM-PARSE-CURSOR handoff (leg 1)

Head cacb3bd56 (pushed). Jobs on keke: perf-num-parse-cursor-base2 (killed in its cbench_opt compare after the tail
table and the locale/netdb compares were saved: superseded as a whole), -after1 (rc 1: its clippy step failed;
the tail table above it is valid for 026389529), -lint1 (rc 1, legacy test types), -lint2 on cacb3bd56 (rc 1:
clippy CLEAN, static red on the items in step 0 below).

Branch `task/perf-num-parse-cursor`, stacked on `task/text-cursor-7` (c8fe40621; TEXT-CURSOR not on next yet:
sync with `--base origin/task/text-cursor-7`). Role keke:~/w/r4. Code commit 026389529.

## Done (code commit 026389529)

- Every narrow export of brief items 1-3 reads through `strz::byte_text`: strtoul/strtoull/strtouq/strtoumax and
  `_l`, `__strtou*_l`, `__isoc23_`, `__strtou*_internal` (group 0); strtol family (`strtol_narrow`); strtod/strtof
  (`strtod_narrow`/`strtof_narrow`), `niji_strtold_bits`, atof, atoi, atol, atoll; a64l; inet_aton, inet_addr;
  ether_aton, ether_aton_r. The `group != 0` paths (`strtol_group`, `strtof_group`) still measure (with_group
  needs the slice): left as they are.
- Retired: `STRTOL_HEAD` (`strtol_short`, `parse_i64_short` and its test `short_path_agrees`), `STRTOD_HEAD`
  (`strtod_long`, `strtof_long`, `strto_float_head`, `strtod_head`, `strtof_head`).
- Engines over `Source`: `num::a64l` (at most 6 `step`s; alphabet by its runs, no 64-entry search),
  `inet_compat::{number, parts, aton, network}` (network's trailing-space check is one `seek`), `net::ether::read`
  (`parse(&[u8])` wraps it for `ether_line`). Slice callers pass `Known`.
- Test: `s8_10_c_0` checks all 256 bytes against the literal alphabet and the six-digit limit.
- Bench: 10 rows in cbench_opt before `wcstol_tail200` (strtoul_tail200/4000, strtod_tail200/4000, a64l_tail200,
  inet_aton_tail200, strspn_tail4000, strtok_r_line200, snprintf_lit200, strptime_tail200), budgets.tsv rows
  (ratio_host 1.10, informational). wcstol_tail200 and wcscmp_diff0_4000 already existed.
- Plants written, not run: handoff/PERF-NUM-PARSE-CURSOR-plants.txt (6).

## Measured (keke, Zen 1, waste-counts: libniji T=0, T=4000, slope, limit, glibc slope)

Before (inherited head c8fe40621, job perf-num-parse-cursor-base2):

    a64l 93/411/318   strtod 272/357/85   strtof 271/359/88   atof 272/357/85   strtol 139/140/1
    strtoul 290/603/313   strtoul_hex 320/633/313   inet_aton 431/745/314   inet_addr 423/737/314
    ether_aton 246/560/314   wcstod 429/507/78   wcstol 277/286/9   wcstoul 260/270/10

Bench before (base2; counters saved in keke:~/work/PERF-NUM-PARSE-CURSOR/base/counters-cbench_{locale,netdb}.tsv;
the cbench_opt base was stopped unfinished: its rows are not touched by this code).

After (commit 026389529, job perf-num-parse-cursor-after1: `cargo xtask so`, waste-counts --reference, clippy):

    a64l 145/158/13   strtod 386/455/69   strtof 383/452/69   atof 386/455/69   strtol 304/318/14
    strtoimax 304/318/14   atoi 305/319/14   atol 304/318/14   strtoul 282/293/11   strtoul_hex 322/333/11
    inet_aton 548/548/0   inet_addr 542/542/0   ether_aton 508/507/-1

Tails: flat or one step (the digit run ended by the terminator vs by a unit). T = 0: WORSE on every row but
strtoul (a64l +52, inet_aton +117, ether_aton +262, strtod +114, strtol +165 vs its retired head). DO NOT LAND this
commit as it is. Likely cause, unproven: the generic engines (`num::a64l`, `inet_compat::{number, parts, aton}`,
`ether::read`, `parse_float_text`, `strto_int`) are not inlined into the export, so the `ZText` lives behind
`&mut` in memory and every `peek`/`bump` loads and stores its fields (TEXT-CURSOR's "keep its state in registers"
needed the engine inlined); `parse_float_text::<ZText>` also re-enters through `text::more` after the unit-by-unit
head. Profile before changing it.

## Open: the T = 0 bar (the next leg's work)

The brief's bar and both coordinator notes need each T = 0 row no worse than today and back to next: strtoul
<= 225, strtoul_hex <= 249, strtod/strtof/atof <= 238, wcstol <= 268, wcstoul <= 256, wcstod <= 268, strtol no
worse than 139 (today's head path, now retired), strtod_c bench back to 282, gawk-sum back to next. Shared cause
(TEXT-CURSOR handoff): the digit loop in `read_integer`/`Source::digits` (digit_of letter branch, checked mul/add,
`seek` closure) and `parse_float_text` out of line, plus `ZText`'s unit-by-unit head (HEAD = 8) before a float
parse. Fix in the engine (one path), never per export: e.g. a base-10 run of at most 19 digits without overflow
checks, `u64::MAX / base` cutoff otherwise; `parse_float_text` on a ZText: one parse when the known units end
before the head is full.

## Exact next step

0. Clear static (lint2 on cacb3bd56): fuzz target `digits_dots` (fuzz/ is its own workspace) calls
   `inet_compat::aton`/`network` with a slice: pass `&mut niji::text::Known::new(..)`, then `cargo xtask fuzz`'s
   build check; delete the bench/waste/measure-sites.tsv rows static names (`s08_numeric.rs __isoc23_strtoul strz`
   and the others it lists: sites now read through cursors) and the limits.tsv `norow` lines it names (`norow
   strtouq`, ...). Re-run `cargo xtask static` until clean.
1. Profile strtoul/strtol/strtod at T = 0 (static libc.a, `perf record -e
   instructions:u` on a loop of one call) and fix the shared digit loop and float entry.
2. Lower bench/waste/limits.tsv tail slopes for the rows now flat (reference slope + 2), run
   `cargo xtask waste-counts --reference`, then the gate (`cargo xtask affected --run`), the plants file, counts
   (waste-counts + `bench --compare --counters` cbench_locale, cbench_netdb, cbench_opt), and a gawk-sum workload
   count.
3. Add a page-end test for the narrow parsers if none covers them (machine_scanners has the wide one).

## What not to redo

The baseline table above; the export plumbing; the plants file (fix its lines only if `cargo xtask plants` rejects
one).
