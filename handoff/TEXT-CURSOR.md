# TEXT-CURSOR handoff (after TEXT-CURSOR-7)

**TEXT-CURSOR-7 (this run):** branch `task/text-cursor-7` = `task/text-cursor-6` + code commit `1ce8ebd18` (role
mei:~/w/s2). Only change: code review CR-TEXT-CURSOR-6-R2 blocking 1, the long-input rows of the shipped tail-cost
table. Everything below is TEXT-CURSOR-6's record and still holds.

## RUN ROWS: the counts catch faster-than-linear cost in any engine

- `bench/waste/tailcost.c` now counts run rows after the tail rows (`run<TAB>row<TAB>T<TAB>instr`): a parse whose
  result needs every unit of a run, at T = 4000 and T = 100000 (2 calls per round, minimum of 3 rounds): wcstod and
  wcstol on T + 1 digits and on T spaces (then "1.5" / "12345"), strtod on T + 1 digits. `xtask/src/waste.rs`
  judges instructions per unit between the two lengths against a `run<TAB>row<TAB>limit` line of
  `bench/waste/limits.tsv` (slack 0.5 + 2%); a run row with no limit, or a limit with no row, is red; precheck and
  the train run it as part of `waste-counts` (stored-pass key covers the program, limits and checker).
- Limits = today's counts (mei, static libc.a; identical in two runs): per unit (per call at T = 4000 -> 100000)

      row             limit  libniji per unit (per call)          glibc per unit
      strtod_digits    51.1   51.07 (220141 -> 5122891)             8.00
      wcstod_digits   150.0  149.98 (542116 -> 14940430)            7.00
      wcstod_sp        40.8   40.80 (137120 -> 4053466)            16.00
      wcstol_digits    24.8   24.71 (99823 -> 2472299)             14.00
      wcstol_sp        14.7   14.70 (59850 -> 1470728)             14.00

  The R1 defect (304.5M at 100001 digits) reads about 3160 per unit here ((304455951 - 726174) / 96000): red by 20x. The wide float rows sit at
  2.5x (spaces) to 21x (digits) glibc's per unit: PERF-NUM-PARSE-CURSOR's (re-parse per growth step, digit loop).
- Precheck cost: `tailcost-niji tail` (all tail and run rows) runs in 0.07 s on mei; no iteration cut needed.
- Plants (handoff/TEXT-CURSOR-7-plants.txt): `decimal-rescan` puts a per-digit re-read of the digits so far into the
  slice float core `decimal` (crates/core/src/num/parse.rs; narrow strtod reaches it through `Known`, not Held's
  growth) and must turn `run row strtod_digits ... faster than linear` red under `cargo xtask waste-counts`;
  `run-per-unit` breaks the per-unit formula, caught by the extended judge test. Both CAUGHT (plants-1): the
  mutant took strtod_digits from 51.07 to 272992.6 per unit (wcstod_digits 265890.1); the tail rows did not move.
- Jobs (mei, role ~/w/s2 synced clean at 1ce8ebd18; later commits are handoff prose only): `text-cursor-7-gate` rc 0
  (direct tier: products, xtask tests, static), `-plants` rc 0 (2 of 2 CAUGHT), `-counts2` rc 0 (`cargo xtask so &&
  cargo xtask waste-counts --reference`, the table above). Superseded: `-counts1` rc 1 (uncommitted tree, before the
  limits existed: "run row has no limit", the measurement the limits came from). Step 0 on the inherited head
  67fc129c1: clippy and static rc 0.
- The review's non-blocking notes (Held::reveal's doc, the re-parse of leading white space per retry, the Drip
  test's k order, ZText window comment rot, strtod_digits +1679) are left as they are: this run's brief said
  "Nothing else".

**TEXT-CURSOR-6:** branch `task/text-cursor-6` = `task/text-cursor-5` + code commit `abfdc0dd4`
(fixes code review CR-TEXT-CURSOR-5-R1 blocking 1; role mei:~/w/s1). Everything below this section is
TEXT-CURSOR-5's record and still holds, except where this section corrects it.

## GROW (D-4.74 clause appended this run): known units grow by doubling, enforced in the trait

- Defect (review): `parse_float_text` re-parsed every known unit after each `more()`, and a C-text cursor's windows
  stop at 4096 bytes, so wcstod/wcstof/wcstold (and `_l`, `__isoc23_`) were quadratic on a long digit run or long
  white space. Measured: wcstod on 100001 wide digits 304.5M instructions vs next 6.4M.
- Fix, in the cursor interface: `Held::more` is gone. A source implements `Held::reveal(&mut self, Reveal) ->
  usize` (learn some units; how many; 0 at the end). `Reveal` has a private field, so only `niji::text::more(t)`
  can call it, and `more` learns at least as many units again as `known()` holds. Every "decide on `known()`, else
  grow" loop is therefore linear in the units read whatever the source's window size; an engine cannot take the
  shortcut. `parse_float_text` was the only such loop (scanf and `compare_wide` take `rest()`); it now calls
  `text::more`. `rest()`'s default loops `more`; ZText still overrides it with one scanner pass.
- Guards: core `text::source::tests::the_float_parse_does_linear_work_on_long_runs` (Drip of 100000 units: digits,
  spaces then "1.5,", spaces only; Drip counts the units `known()` lends; bound 4x the text) and boundary
  `strz::tests::more_at_least_doubles_a_c_text_cursors_known_units` (100000-unit wide and byte C text: each `more`
  at least doubles, passes double by at most one window). Plants (handoff/TEXT-CURSOR-6-plants.txt):
  `more-one-reveal` (restores one window per retry, the re-parse) and `ztext-reveal-count`.

Long-tail table (scratch tool longtail.c, tailcost's method; static libc.a; user instructions per call; mei, ASLR
off; before = inherited head ce9dd21fd (code 28c70d335), next = 949081c67). Tail rows: the head the answer needs then
T units of ",lorem ..."; run rows: T + 1 digits, or T spaces then "1.5" (sp) or nothing (sponly).

    row                  T |  glibc       next        before        after
    wcstod               0 |    727        268          415          429
    wcstod            4000 |    727      20287          492          507
    wcstod          100000 |    727     500287          492          507
    wcstol         0/4000/100000 | 214/235/235  268/20278/500278  277/286/286  277/286/286
    strtod         0/4000/100000 | 688/688/688  238/368/368       272/357/357  272/357/357
    wcscmp_diff0   0/4000/100000 | 29/29/29     59/40059/1000059  78/78/78     78/78/78
    wcschr         0/4000/100000 | 25/25/25     68/24068/600068   43/43/43     43/43/43
    run:wcstod_digits     4000 |  28256     270428       726174       542102
    run:wcstod_digits   100000 | 700256    6414428    304455951     14940416
    run:wcstod_sp       100000 | 1600727   1600268    108259621      4053452
    run:wcstod_sponly   100000 | 1600124   1600127    108259488      4053315
    run:wcstol_digits   100000 | 1400235   3000148      2472286      2472286
    run:strtod_digits   100000 |  800196   5121174      5121212      5122890
    run:strtod_sp       100000 |  600688    907908       908389       908389

- Linear now: 4000 -> 100000 is x27.6 (digits) and x29.6 (spaces) for x25 the length. The re-parses still cost a
  constant: long wide runs are 2.3x (digits) and 2.5x (spaces) next's one measure + one parse (next itself is 9x
  glibc on digits). Owner: PERF-NUM-PARSE-CURSOR (for example: skip a re-parse while the newly learnt units are
  all digits, or all white space before any number).
- Cost of the check: wcstod +14 at T = 0 (415 -> 429) and +15 at T > 0 (492 -> 507), the bookkeeping of `more` on
  the one head read (a plain `#[inline(always)]` changed nothing; the first-reveal-unconditional form took it from
  +27 to +14). strtod_digits +1679 per call at T >= 4000 (constant, not per unit; Known path not touched: codegen
  of the shared parse; T = 0 unchanged). No bench compare or workload count ran (no other row reaches `more`).


Branch `task/text-cursor-5` (= `task/text-cursor-4` plus this note; continues `task/text-cursor-3`, stacked on
`task/text-cursor-2` -> `task/text-cursor`);
code head `28c70d335` (code `37a261fb2` + merge of next 40740507d); later commits are handoff prose only. Base next
`a1f8db999` for the numbers below (it changed only docs since the chain's base, so base counts carry over). Role mei:~/w/s4. Closed under the
coordinator's stop rule (REVIEW-TEXT-CURSOR #10753): the seek-hook step is finished; the T = 0 rows still above next
are listed below with the story that owns each.

## Decisions in force (D-4.74, records/decisions/D-4/D-4.74.toml; this run appended "SEEK")

- One cursor trait `niji::text::Source` (crates/core/src/text/source.rs): `peek`/`bump`/`taken`, `step` (take and
  return the next unit), `unlent` (units read one at a time before a window may be lent: `Known` 0, a C-text cursor
  `head - pos`, default `usize::MAX`), bulk hooks `window`/`take` and **`seek(&mut impl Stop)`**: take units up to the
  first one `stop` holds for. `Stop` is any `FnMut(T) -> bool`, or `Is(x)` (windows searched by `Unit::find_unit`).
  `find`, `find_where`, `find_or_end`, `span`, `to_end` and the default `digits` are one `seek` each. The trait is no
  longer dyn-compatible (generic `seek`); only one test used it as `dyn` (now generic).
- `strz::ZText`: state `p, known, pos, head, ended`, invariant `pos <= known`. Its `seek` is one loop over the head in
  place (read, terminator test, `stop`, step), then the scanner's windows; `step` reads one unit in place in the head.
  Its `digits` override is gone (the default on `seek` is the same loop).
- `compare` steps both sources together for `min(a.unlent(), b.unlent())` units, then `compare_windows` (out of line).
- Sets are never measured: `strz::WideSet` (`wide_set(p)`, NULL is EFAULT) reads a wide set in place per membership
  test (`member()`, `absent()`): wcsspn, wcscspn, wcspbrk, wcstok. `bytes::ByteSet::read(&mut source)` builds a byte
  set in one pass through the delimiter's cursor: strtok, strtok_r, __strtok_r, strsep, __strsep_g.
- `parse_float_text` on a source that already holds its whole text (`ended()`) is one `parse_float_bits` over it.
- Rulings #10548 and #10549 stand (wide scanner under the byte scanners' contract; no `strz::whole` rename now).

## Tail cost (tailcost, static libc.a, user instructions per call, T = 0/200/4000; mei, ASLR off)

    row              | glibc         | next              | TEXT-CURSOR-2 head | this head
    wcschr           |  25   25   25 |   68 1268 24068   | 104 104 104        |  43  43  43
    wcsspn           |  57   57   57 |  126 1126 20126   | 176 176 176        |  77  77  77
    strtok_r         | 124  124  124 |  163  203   475   | 232 232 232        | 116 116 116
    strsep           |  72   72   72 |  132  172   444   | 189 189 189        |  99  99  99
    wcscmp_diff0     |  29   29   29 |   59 2059 40059   |  93  93  93        |  78  78  78
    wcscoll_C_diff0  |  57   57   57 |   93 2093 40093   | 130 130 130        |  99  99  99
    wcstol           | 214  235  235 |  268 1278 20278   | 291 290 290        | 277 286 286
    wcstoul          | 219  240  240 |  256 1267 20267   | 295 294 294        | 260 270 270
    wcstod           | 727  727  727 |  268 1287 20287   | 403 478 478        | 415 492 492
    wcsstr           |  44   44   44 |  145  145   145   | 167 167 167        | 167 167 167
    strtoul (narrow) | 199  206  206 |  225  273   545   | 298 341 613        | 290 329 601
    strtod (narrow)  | 688  688  688 |  238  368   368   | 303 356 356        | 272 357 357

Steps (jobs tail1..tail3): seek + sets took wcschr/wcsspn/strtok_r/strsep below next; the fused compare took wcscmp
93 -> 78 and wcscoll 130 -> 99; the whole-text float parse took strtod 303 -> 272 (wcstod 403 -> 415, kept: it lowers
gawk-sum, below). Flatness (T = 4000 minus T = 0): every wide search/compare row and strtok_r/strsep 0; the number
rows step ONCE between T = 0 and T > 0 (digit run ended by the terminator vs by a unit) and stay flat after:
wcstol +9, wcstoul +10, wcstod +77, strtod +85 (strtod T > 0 357 is below next's 368).

## T = 0 rows still above next (coordinator stop rule, condition 2)

    row                next  head  delta  where the fixed cost goes (per-symbol profile)                  owner
    wcscmp_diff0         59    78   +19   all in the export body: two cursors' set-up, the frame of the    PERF-WIDE-CURSOR
                                          inlined head loop (first unit decides; no unit work left)
    wcscoll_C_diff0      93    99    +6   `Locale::compare_wide::<ZText>` not inlined (~50 instr body)     PERF-WIDE-CURSOR
    wcsstr              145   167   +22   needle is a whole read: `wide_len` line head + scanner call      PERF-WIDE-CURSOR
                                          (`niji_machine_wcspair` 41%, `find_wcs` 31% of the call)
    wcstol              268   277    +9   `num_compat::strtol::<ZText>` (sign/prefix peeks, strto_int)     PERF-NUM-PARSE-CURSOR
    wcstoul             256   260    +4   as wcstol                                                        PERF-NUM-PARSE-CURSOR
    wcstod              268   415  +147   `parse_float_text::<ZText>` head parse + stop rule               PERF-NUM-PARSE-CURSOR
    strtoul/strtoull    225   290   +65   not an adopter: `parse_u64::<Known>` (62% of the call): shared   PERF-NUM-PARSE-CURSOR
    strtoul_hex         249   320   +71   digit loop (digit_of letter branch, checked mul/add)
    strtod/strtof/atof  238   272   +34   `parse_float_text::<Known>` out of line vs next's inlined parse  PERF-NUM-PARSE-CURSOR
    bench strtod_c/_en_us/_utf8 282 -> 315 (+11.7%, counts3 on 28c70d335; was +27% before the whole-text parse)
    bench wcsstr_hit_64 306 -> 369, wcsstr_miss_64 305 -> 353, wcsstr_hit/miss_4k +1.1-1.4%                PERF-WIDE-CURSOR

## Real workloads (validation/wl_count.sh, every workload, base next; on 7bde28964): verdict PASS (0 failing)

- gawk-sum instructions:u +3.2% (1922.3M vs 1862.3M): strtod (profile: `parse_float_text::<Known>` 10.9% + strtod
  2.5% vs next's strtod 10.5%). The whole-text parse (37a261fb2) cuts strtod's cost by 31 of its 65 extra per call.
  No workload count ran on the final head (coordinator #10828: accepted; the nightly wl_kits re-checks after landing,
  owe #481). The rest is PERF-NUM-PARSE-CURSOR's (narrow strtod adoption).
- printf-loop page faults +5.0% (1680129 vs 1600133: +4 per process start, 20000 starts); +1..+10 faults on ls-lR,
  tar-c and others. libc.so.6 .text is 7.5 KB SMALLER; no start-up code changed: layout (START-UP LAYOUT JITTER, ruling
  #4347). RULING NEEDED in the hand-back.
- instructions:k up 1-3% on printf-loop, tar-tv, gzip-c, wc (kernel side of the same starts).

## Bench rows (counts3 on 28c70d335, base next 40740507d, niji_instr per call; 252 rows, 9 worse, 7 better)

    better: wcscmp_diff0_4000 40092 -> 67, wcschr_tail4000 20082 -> 42, wcslen_4000 20030 -> 2357,
            wcstol_tail200 1282 -> 271, re_mt4_distinct -18.9%, re_mt4_shared -9.8%, gettext_language_steady -2.1%
    worse:  wcsstr_hit_64 +20.7%, wcsstr_miss_64 +15.9% (PERF-WIDE-CURSOR), strtod_c/_en_us/_utf8 +11.7%
            (PERF-NUM-PARSE-CURSOR), memset_64k 35.0 -> 37.4, memcpy_64k 88.3 -> 90.7, wcsstr_hit/miss_4k +1.1-1.4%
            (memset/memcpy code not touched by this chain)
    The re_mt4 rows count kernel instructions too and swing between runs (+14.6% / +7.9% on 7bde28964): threaded noise.
    Tail fixed rows vs next (counts3): rand 83 -> 88, random 74 -> 81, qsort_8 970 -> 980, strftime_Y 208 -> 212,
    fputc_mem 365 -> 355; no changed file touches them (layout, unproven).

## Jobs

- Final code head 28c70d335 (code of 37a261fb2 merged with next 40740507d, coordinator #10787; the merge brings next's
  own code: heap, stdio, realloc.S, xtask, an auto-merged conv.rs), all on mei, role ~/w/s4 synced clean at 28c70d335:
  `text-cursor-3-gate3` rc 0, `-plants3` rc 0 (9 of 9 CAUGHT, handoff/TEXT-CURSOR-3-plants.txt), `-counts3` rc 0
  (tail.sh + bench compare, base next 40740507d; numbers above). TEXT-CURSOR-4 also ran clippy and static (rc 0) on
  fc9bef05a in shiki:~/w/sh4. TEXT-CURSOR-5 (no code work, no new jobs, coordinator note) re-ran static and clippy
  in the foreground on be6b1dadd in shiki:~/w/sh3 (both rc 0) and checked the three mei jobs with jobwait (all rc 0;
  counts3 logs head=28c70d335). Next is still 40740507d, so the counts3 numbers above are current.
- No final-head workload count (coordinator #10828): `text-cursor-3-wlcount3` never started (queued, gone when the
  mei role was released); shiki `text-cursor-4-wlcount` rc 1 (shiki has no ~/validation/build trees: `wl_prep: no
  link command for sort`); a start in the released mei:~/w/s4 was refused. The last count, on 7bde28964, passed.
- After the merge: 76 measure-sites.tsv rows and 43 limits.tsv `norow` rows deleted (exactly those static named:
  sites and exports this chain converted to cursors).
- Superseded: `-gate2` (rc 143, killed when the head moved), `-counts2` (rc 124) and `-wlcount2` (rc 2: `wl` refused a
  role synced dirty), all on 37a261fb2; `-plants2` rc 0 (9 of 9 on
  37a261fb2), `-gate`, `-plants` (8 of 8 CAUGHT), `-counts`, `-wlcount` (PASS) all rc 0 on 7bde28964 (numbers above
  are from those, base a1f8db999). Measurements: `-tail0..3`, `-prof0`, `-gawkprof`.
- Tools: mei ~/work/TEXT-CURSOR-3/tools (tail.sh, prof.c/prof.sh, annot.sh, counts.sh, benchcmp.py, tailcost.c,
  gawkprof.sh). lab_copy of a directory fails its manifest check across hosts (locale-dependent `sort`): copy files.

## Adoption guide (for PERF-NUM-PARSE-CURSOR, PERF-SPAN-CURSOR, PRINTF-LITERAL-SPAN, STRPTIME-SETUP-ONCE)

1. At the export, `strz::byte_text(p)` / `strz::wide_text(p)` (NULL is `EFAULT`, nothing read). A set argument is
   `strz::wide_set(p)` (wide) or `bytes::ByteSet::read(&mut strz::byte_text(p)?)` (bytes), never a measured slice.
2. Engines: `niji::text::{find, find_or_end, find_where, span, compare}`; a new search or digit run is one
   `Source::seek` with a `Stop` (`Is(x)` for one unit value); integers `num::parse::strto_int`; an end pointer is
   `taken()`, never `s.len()`.
3. Look-ahead: peek one unit, take it only once it continues the text. No window is lent in a cursor's head. Floating
   text needs `Held` (`parse_float_text`).
4. Needing the whole text is `Held::rest()` in the engine or a whole read with its reason row in measure-sites.tsv.
5. Prove with a page-end test (machine_scanners `wide_functions_never_read_past_the_page_holding_the_terminator`), a
   window-split test (text::source `Drip`), a T = 0/200/4000 tail row, a run row (T = 4000/100000, `run` limit) when
   the result can need a long run of the input, plants on engine and adopter.

## What not to redo

The per-symbol profiles above; the head/vector split; `first()`; the three-parse strtod; a slice field in ZText; an
`&mut self` out-of-line learn; a ZText `digits` override (the seek default is the same loop).

## Exact next step

After TEXT-CURSOR-7's jobs: the coordinator's decision on CR-TEXT-CURSOR-6-R2 blocking 1 (run rows added). A story
that lowers a wide float row's per-unit cost lowers its `run` limit in limits.tsv. The review's notes 1-7 (dead strtok_step/strsep_step,
the no-op `take` in strtok, `find_or_end` by closure, wide_len's inline D-4.21 check, `parse_float_text::<Known>`
inlining, comment rot, no unaligned wide test) were left as they are, as this run's brief asked (no other change).
The earlier chain's rows: The rows above go to their owning stories. PERF-WIDE-CURSOR:
inline the C-locale path of `Locale::compare_wide`; read a short needle through a cursor's head before any scanner
call. PERF-NUM-PARSE-CURSOR: narrow parsers adopt `byte_text`; a cheaper shared digit loop (decimal test before the
letter branch, `u64::MAX / base` cutoff, one counter); make `parse_float_text::<Known>` match the inlined parse.
