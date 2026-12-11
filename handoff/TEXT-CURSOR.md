# TEXT-CURSOR handoff (after TEXT-CURSOR-2, leg 3)

Branch `task/text-cursor-2` (stacked on `task/text-cursor`), code head `8ead60961` (code as `f7b16730f` plus a test), base next `1ff4cfa16` (next has
changed only `csys/src/machine/entry.S` since the chain's base 7a52806b3, so base counts carry over). Role kanon:~/w/kn2.
NOT LANDABLE YET: bar 4 (T = 0 rows no worse than next) still fails on several rows, see the table.

## Decisions in force (D-4.74, records/decisions/D-4/D-4.74.toml; leg 3 appended "HEAD READS")

- One cursor trait `niji::text::Source` (crates/core/src/text/source.rs): `peek`/`bump`/`taken`, bulk hooks
  `window`/`take`/`digits`. `Held` (text in memory): `known`, `more`, `rest`, and now `ended()` (the known units reach
  the end). `Known` = the explicit slice adapter. Rulings #10548 (D-4.74 amends D-4.14: the wide vector scanner under
  the byte scanners' contract) and #10549 (no 464-site `strz::whole` rename; key `Whole::` reasons in measure-sites
  once PRECHECK-WASTE-CHECKS lands) stand.
- `strz::ZText` (boundary) state is `p, known, pos, head, ended` (no slice field). Its first `strz::HEAD` (8) units are
  read ONE AT A TIME as an engine peeks (no window lent there, engines go unit by unit); past them the scanner lends
  windows (end of the 64-byte group, then doubling to 4096 bytes). `Held::more` in the head reads a scalar batch up
  to `HEAD`. The out-of-line part is `strz::learn_at(p, have, head, limit) -> (known, ended)` on plain values, so an
  inlined engine keeps the cursor in registers (taking `&mut self` there forced it into memory: ~25 instr/unit).
  ZText implements `digits` itself (peek + in-place take per digit).
- `strz::wide_len` reads units to the end of the start's 16-byte line before `niji_machine_wcsnlen` (a short
  `wcsspn` set or `wcsstr` needle pays no scanner call).
- Engines (`find`, `find_or_end`, `find_where`, `span`, `to_end`, `compare`) are `#[inline(always)]` and peek directly
  after an empty window (`first()` is gone; it re-called `window()`); `find` skips `find_unit` on an empty window.
- `parse_float_text` parses once when `ended()` (was: up to three parses of a short text); `parse_float_head` is final
  when the parse stopped on a unit that starts no continuation (not a letter, digit, `(` or the radix's first unit),
  computed only when the `8 + radix` room rule did not already decide.
- Default `Source::digits` returns to the window path once a window appears (a cursor lends none in its head).

## Jobs (kanon)

- Final head `8ead60961`: `text-cursor-2-gate2` rc 1, HOST, NOT THE CHANGE: every failing test needs a user namespace
  and kanon refuses `/proc/self/uid_map` writes (`unshare: write failed /proc/self/uid_map: Operation not permitted`):
  langpack_equals_the_reference, s17_users_clauses/s17_users_symbols set-id rows, conformance s17_setxid,
  s17_setxid_ids, s17_initgroups, s17_setxid_abort. Other stories' gates on kanon fail the same way (flag #10685).
  Every other step green: clippy, products, xtask tests, `test -p niji`, `-p niji-boundary` (machine_scanners) and
  interposed, legacy, locale (+products), math (+products, native), rt, charmaps, portable-scan set, fuzz-check,
  static. Rerun those namespace tests on another host. `text-cursor-2-plants2`: 6 of 6 CAUGHT (handoff/TEXT-CURSOR-2-
  plants.txt). `text-cursor-2-counts` (code of f7b16730f = final code; ~/work/TEXT-CURSOR-2/counts.sh: tail.sh, then
  `bench --compare --counters` of cbench_opt, cbench_locale, cbench_memref, cbench_startup on next and head): rc 0.
- Superseded: `text-cursor-2-gate` (stopped: head changed), `text-cursor-2-plants` (5 CAUGHT, ztext-digits-accumulate
  SURVIVED: the page-end test ignored wcstol's value; 8ead60961 checks it), `text-cursor-2-tail0`..`tail4`
  (per-change measurements, table below).
- Tools (kanon ~/work/TEXT-CURSOR-2, copy them to the next host with lab_copy): tail.sh (tailcost table glibc | next
  | head), prof.c/prof.sh (one short call in a loop under `perf record -e instructions:u`, per symbol), annot.sh (hot
  instructions of one symbol), counts.sh, benchcmp.py (niji_instr per bench row, base vs head). tailcost.c is
  PERF-PATTERN-AUDIT's harness.

## Bench rows (counts job, release profile, niji_instr per call, next -> head; 252 rows, 9 worse, 4 better)

    better: wcscmp_diff0_4000 40102 -> 95, wcschr_tail4000 20087 -> 107, wcslen_4000 20035 -> 2356,
            wcstol_tail200 1283 -> 295
    WORSE:  strtod_c/_en_us/_utf8 282 -> 358 (+27%), wcsstr_hit_64 306 -> 369, wcsstr_miss_64 305 -> 353,
            wcsstr_hit_4k/miss_4k +1.1-1.4%, startup_kinstr_c 157440 -> 160851 (+2.2%), re_mt4_distinct +1.0%

## Tail cost (tailcost, static libc.a fast profile, user instructions per call, T = 0/200/4000; kanon)

    row              | glibc            | next                 | leg 2 head       | this head (tail4)
    wcscmp_diff0     |  34   34   34    |   59 2059 40059      | 272  266  266    |  93   93   93
    wcscoll_C_diff0  |  62   62   62    |   93 2093 40093      | 288  282  282    | 130  130  130
    wcschr           |  30   30   30    |   68 1268 24068      | 178  175  175    | 104  104  104
    wcsspn           |  57   57   57    |  126 1126 20126      | 254  251  251    | 176  176  176
    wcsstr           |  44   44   44    |  145  145   145      | 175  175  175    | 167  167  167
    wcstol           | 214  235  235    |  268 1278 20278      | 441  366  366    | 291  290  290
    wcstoul          | 219  240  240    |  256 1267 20267      | 439  360  360    | 295  294  294
    wcstod           | 727  727  727    |  268 1287 20287      | 686  504  504    | 407  479  479
    strtok_r         | 124  124  124    |  163  203   475      | 318  322  322    | 232  232  232
    strsep           |  72   72   72    |  132  172   444      | 236  240  240    | 189  189  189
    strtoul (narrow) | 199  206  206    |  225  273   545      | 298  341  613    | 298  341  613
    strtod (narrow)  | 693  693  693    |  238  368   368      | 465  355  355    | 303  386  386 (*)
    strptime         | 465  465  465    | 4203 4245  4517      | 4699 4741 5013   | 4204 4246 4518

(*) before the lazy stop rule; the final head (counts job) measures strtod 303/356/356 (T = 200 below next's 368).
Every wide row is flat in the tail (T = 4000 minus T = 0 <= 4). Leg-by-leg on this run: tail1 (head reads) wcscmp
141, tail2 (+compact state, peek after empty window, float stop rule) 114, tail3 (+inlined engines, ZText digits)
100, tail4 (+register-friendly learn_at) 93.

## Where the remaining fixed cost is (exact, from prof.sh/objdump on tail3/tail4 builds)

- Head loop per unit is still ~12-14 instructions (window check, peek check, read, zero test, `known += 1`, compare,
  bump) against the base's ~6-8 (a scalar measure plus a slice search); wcschr reads 3 units, so ~20 of its 36 over.
- Export entry: 6 pushes/pops and the ZText set-up when the engine is inlined; the base had a smaller frame.
- Narrow strtoul/strtoul_hex (+73/+78, not an adopter: `Known` over a measured slice): the shared integer digit loop
  costs ~20 instr/digit (`digit_of`'s letter branch, `checked_mul`+`checked_add` with two flag tests, two counters).
- wcscoll_C_diff0 rose 115 -> 130 between tail3 and tail4 (inlining shift in `Locale::compare_wide`): unexplained.

## Open questions / rulings

- none new. Valgrind: the wide scanner reads whole aligned vectors past the terminator, as the byte scanners do
  (INFORMATIONAL, from leg 1). No release-notes fragment beyond docs/release-notes.d/TEXT-CURSOR.md yet.

## Adoption guide (for PERF-NUM-PARSE-CURSOR, PERF-SPAN-CURSOR, PRINTF-LITERAL-SPAN, STRPTIME-SETUP-ONCE)

1. At the export, replace `strz::strz(p)` with `strz::byte_text(p)` (wide: `strz::wide_text(p)`): NULL is `EFAULT`
   from the constructor, nothing is read first.
2. Give the engine the source (`&mut impl niji::text::Source`): searches, spans and compares use `niji::text::{find,
   find_or_end, find_where, span, compare}`; integers use `num::parse::strto_int` (or `parse_i64`/`parse_u64`); an
   end pointer is `taken()` (or the engine's `used`), never `s.len()`.
3. A grammar that needs look-ahead peeks one unit and takes a unit only once it continues the text. Never assume a
   window is lent: within a cursor's head it is empty and the engine peeks. Floating text needs `Held`
   (`parse_float_text`).
4. Needing the whole text (a copy, the length as the answer, a set, a key) is `Held::rest()` inside the engine or a
   whole read with its reason row in measure-sites.tsv. A slice already in hand goes in through `Known::new`.
5. Delete the site's measure-sites.tsv row; prove with a page-end test (machine_scanners
   `wide_functions_never_read_past_the_page_holding_the_terminator` is the pattern), a window-split test (text::source
   `Drip`: lent, never lent, and lent only past a head), a T = 0/200/4000 tail row, and plants on engine and adopter.

## What not to redo

The per-symbol profile above; the head/vector split; `first()`; the three-parse strtod; a slice field in ZText; an
`&mut self` out-of-line learn (all measured worse, numbers above).

## Exact next step

1. Add a bulk SEEK hook to `Source` (advance to the first unit where a predicate holds, or to the end; default: the
   current window/peek loop). ZText implements it as one tight in-place loop over the head (read, zero test,
   predicate, `i += 1`: ~5 instr/unit) then windows with `find_unit`/`position`. Rebuild `find`, `find_where`, `span`,
   `find_or_end`, `to_end` on it. Then a fused unit step for `compare`'s head (both cursors in one loop). Measure each
   with tail.sh (one build, ~5 min) and keep only what lowers T = 0.
2. Narrow strtoul: cheaper digit loop in `read_integer`/`Source::digits` (precomputed `u64::MAX / base` cutoff, one
   counter, decimal fast check before the letter branch); re-measure strtoul, strtoul_hex, wcstol, sscanf_d.
3. Narrow strtod (bench strtod_c 282 -> 358, tailcost 238 -> 303): `parse_float_text` on `Known` is slower than the
   base's direct `parse_float_bits` on the head slice; profile with prof.sh `strtod` and close it in the engine.
4. Explain wcscoll_C_diff0 (115 -> 130) and wcsstr (tailcost 145 -> 167, bench 64-unit rows +16-21%: `find_z`'s
   `T::len_at` path, the line head plus the scanner call per measure) with prof.sh.
5. startup_kinstr_c +2.2% (kernel instructions at start-up) and re_mt4_distinct +1%: recount; if real, find the cause
   (binary size or layout from the inlined engines?) before landing (no start-up row may get worse).
6. When every T = 0 row and every bench row is <= next: gate (with the user-namespace tests on a host that allows
   them), plants (this file's 6 plus any for the seek hook), counts.sh; then COMPLETE.
