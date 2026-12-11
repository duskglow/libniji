# TEXT-CURSOR handoff (after leg 2 of run 1)

Branch `task/text-cursor`, code head `66cc62fb4` (base next 7a52806b3). Role shiki:~/w/sh5. NOT LANDABLE YET: bar 4 (T = 0 rows no worse) fails, see the table.

## Decisions in force (D-4.74)

- **One cursor trait, `niji::text::Source`** (crates/core/src/text/source.rs, re-exported from `niji::text`): scanf's
  `num::parse::Cursor` moved and widened, as the coordinator's 12-10 23:50Z note asked. `peek`/`bump`, `taken()`,
  bulk hooks with defaults `window()` (none: engines go unit by unit), `take(n)`, `digits(base)` (window-aware).
  `Held: Source` = text in memory (`known`, `more`, `rest`) for the floating head parse and collation by rules.
  `Known` = the explicit slice adapter. `bytes::Unit::{as_code, of_code}`. scanf's sources (Reader, Copied, InPlace,
  Limited) implement Source (`taken` = `used()`; no window yet, so scanf behaves as before).
- **`strz::ZText`** (boundary) implements Source + Held; `bump` = `take(1)`, `take` clamped to scanner-reported units.
- **Integer engine = the prototype's** `strto_int` (white space, then `read_integer`), `strto_i64`/`strto_u64`;
  `parse_i64`/`parse_u64` generic over Source; `0b` only when `bin` (C23 strtol, scanf `%b`). Leg 1's look-ahead
  `prefix`/`digits` are gone. Narrow strtol keeps `parse_i64_short` (STRTOL_HEAD) until PERF-NUM-PARSE-CURSOR.
- **One lint**: leg 1's `text-reads` (xtask/src/textreads.rs, docs/text-reads.tsv) is withdrawn; PRECHECK-WASTE-CHECKS'
  `measure-sites` (handed back, not landed) is the allow-list. Flag #10490 (info) says so.
- Kept from leg 1: `niji_machine_wcsnlen` (scan.S SSE2/AVX2), `strz::wide_len`, the engines, the adopters, the tests,
  the four cbench_opt rows.

## Jobs (shiki) and results

- Final head (code) `66cc62fb4`: `text-cursor-l2-gate2` (direct gate; running at hand-back: prechecks, products,
  xtask tests, `-p niji` (+ products), charmaps, legacy, locale ok so far), `text-cursor-l2-plants2` (8 of 8 CAUGHT,
  rc 0; results in handoff/TEXT-CURSOR-plants.txt), `text-cursor-l2-counts3` (~/work/TEXT-CURSOR/counts.sh: merge base
  7a52806b3 vs head, each built in RAM; tailcost harness then `bench --compare --counters` of cbench_opt, cbench_locale,
  cbench_memref, cbench_startup in the release profile; the bench part was still running at hand-back).
- Superseded: leg 1's `text-cursor-gate2` (stopped at 00:47Z, superseded; had passed -p niji, -p niji-boundary
  native/interposed/products, charmaps, legacy, locale, math); `text-cursor-l2-clippy1` (2 errors, fixed; clippy2
  clean); `text-cursor-l2-quick1` (cancelled while queued); `text-cursor-l2-counts1` (refused: script not installed);
  `text-cursor-l2-gate1`, `text-cursor-l2-counts2` (stopped: head changed); `text-cursor-l2-plants1` (on 9c9a4911d:
  6 CAUGHT, the AVX2 head plant SURVIVED because the exports settle every answer (D-4.21) and the sweep did not count
  rescans; the SSE2 found-path plant faulted (SIGSEGV) outside its message; both fixed in 66cc62fb4).

### Tail cost (counts3, tailcost harness, fast-profile libc.a, static, user instructions per call, run 2 of 2)

    row (T=0/200/4000) | glibc                | base                 | after               
    wcstol           |  214.0  235.0   235.0 |  268.0 1278.0 20278.0 |  441.0  366.0   366.0
    wcstoul          |  219.0  240.0   240.0 |  256.0 1267.0 20267.0 |  439.0  360.0   360.0
    wcstod           |  727.0  727.0   727.0 |  268.0 1287.0 20287.0 |  686.0  504.0   504.0
    wcscmp_diff0     |   32.0   32.0    32.0 |   59.0 2059.0 40059.0 |  272.0  266.0   266.0
    wcscoll_C_diff0  |   60.0   60.0    60.0 |   93.0 2093.0 40093.0 |  288.0  282.0   282.0
    wcschr           |   28.0   28.0    28.0 |   68.0 1268.0 24068.0 |  178.0  175.0   175.0
    wcsspn           |   57.0   57.0    57.0 |  126.0 1126.0 20126.0 |  254.0  251.0   251.0
    wcsstr           |   44.0   44.0    44.0 |  145.0  145.0   145.0 |  175.0  175.0   175.0
    strtok_r         |  124.0  124.0   124.0 |  163.0  203.0   475.0 |  318.0  322.0   322.0
    strsep           |   72.0   72.0    72.0 |  132.0  172.0   444.0 |  236.0  240.0   240.0
    strtol           |  194.0  201.0   201.0 |  140.0  141.0   141.0 |  139.0  140.0   140.0
    strtoul          |  199.0  206.0   206.0 |  225.0  273.0   545.0 |  298.0  341.0   613.0
    strtoimax        |  194.0  201.0   201.0 |  140.0  141.0   141.0 |  139.0  140.0   140.0
    atoi             |  195.0  202.0   202.0 |  141.0  142.0   142.0 |  140.0  141.0   141.0
    atol             |  194.0  201.0   201.0 |  140.0  141.0   141.0 |  139.0  140.0   140.0
    strtod           |  690.0  690.0   690.0 |  238.0  368.0   368.0 |  465.0  355.0   355.0
    sscanf_d         |  999.0 1009.0  1307.0 | 1064.0 1052.0  1052.0 | 1055.0 1041.0  1041.0
    strspn           |   36.0   36.0    36.0 |  127.0  167.0   439.0 |  127.0  167.0   439.0
    strcmp_diff0     |   28.0   28.0    28.0 |   28.0   28.0    28.0 |   28.0   28.0    28.0

**Bar 4 is NOT met.** Tails are flat (T = 4000 minus T = 0 <= 0 on every wide row), but the fixed cost rose:
T = 0 wcscmp_diff0 59 -> 272, wcscoll 93 -> 288, wcschr 68 -> 178, wcsspn 126 -> 254, wcstol 268 -> 441, wcstod
268 -> 686, strtok_r 163 -> 318, strsep 132 -> 236; narrow strtoul 225 -> 298 and strtod 238 -> 465 (fast profile;
the release-profile bench rows were not in yet). Short strings are the common case: this must not land as it is.

Diagnosis (not yet measured piece by piece): every call now pays a first `learn` (scanner call to the end of the
64-byte group, then the D-4.21 settle) before the first unit, where the base walked 1-2 units; texts that end inside
the first window pay a second step (the floating head parse runs twice: `parse_float_head` cannot know the text
ended, so it says None and `parse_float_bits` runs again).

## Open questions / rulings

- RULING NEEDED (flag #10467, from leg 1): D-4.14 says OD-C2 did not cover wide text; the brief ordered the wide
  scanner. Recommend: amend D-4.14 by D-4.74 (wide text read by aligned vectors under the byte scanners' contract).
- Not done: `strz::whole(p, Whole::<reason>)`. Recommend doing it inside PRECHECK-WASTE-CHECKS' `measure-sites` once it
  lands (the lint reads the `Whole::` value; baseline `strz()` rows stay `legacy`), not as a 464-site mass rename.
- Valgrind: the wide scanner reads whole aligned vectors past the terminator (as the byte scanners do). INFORMATIONAL.

## Adoption guide (for PERF-NUM-PARSE-CURSOR, PERF-SPAN-CURSOR, PRINTF-LITERAL-SPAN, STRPTIME-SETUP-ONCE)

1. At the export, replace `strz::strz(p)` with `strz::byte_text(p)` (wide: `strz::wide_text(p)`): NULL is `EFAULT`
   from the constructor, nothing is read first.
2. Give the engine the source (`&mut impl niji::text::Source`): searches, spans and compares use `niji::text::{find,
   find_or_end, find_where, span, compare}`; integers use `num::parse::strto_int` (or `parse_i64`/`parse_u64`); an
   end pointer is `taken()` (or the engine's `used`), never `s.len()`.
3. A grammar that needs look-ahead peeks one unit and takes a unit only once it continues the text (read_integer's
   `bare_prefix` shows how to answer "0x" without looking two ahead). Floating text needs `Held` (`parse_float_text`).
4. Needing the whole text (a copy, the length as the answer, a set, a key) is `Held::rest()` inside the engine or a
   whole read with its reason row in measure-sites.tsv. A slice already in hand goes in through `Known::new`.
5. Delete the site's measure-sites.tsv row; prove with a page-end test (text on a page's last units before PROT_NONE,
   machine_scanners `wide_functions_never_read_past_the_page_holding_the_terminator` is the pattern), a window-split
   test (text::source's `Drip`, with and without a window), a T = 0/200/4000 tail row (tailcost / cbench_opt), and
   plants on the engine and the adopter.

## Exact next step

1. Read counts3's bench part (`grep -E "wcstol_tail200|wcscmp_diff0_4000|wcschr_tail4000|wcslen_4000|strtod_"
   ~/logs/text-cursor-l2-counts3.log` on shiki): release-profile base/after/glibc for the four new rows.
2. Bring T = 0 back to the base (bar 4) inside the primitive, not per function: (a) `ZText` serves the first units
   by plain unit reads, each checked non-zero (reading unit k is safe once units 0..k-1 were non-zero), and calls the
   vector scanner only when an engine asks past them (or past the 16-byte line); (b) `Held` tells an engine that the
   known units reach the end (`ended()`), so `parse_float_text` passes `whole = true` and parses once; (c) measure
   each with the tailcost harness (counts.sh) before keeping it. Then gate, plants, counts again.
3. After PRECHECK-WASTE-CHECKS lands: `Whole::<reason>` keyed in measure-sites, stale rows of the adopters dropped.
