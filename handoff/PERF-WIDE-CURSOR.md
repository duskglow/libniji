# PERF-WIDE-CURSOR handoff (leg 2, final)

Branch `task/perf-wide-cursor`, code head 17989f56e (on next c2f4fa143). Role mei:~/w/s1 (Skylake-SP: plants under
/mnt/zram). Tools: mei ~/work/PERF-WIDE-CURSOR (`iter.sh`/`counts.sh`; `cmp.py base it2` compares the counters
tsv row by row; `base/` next's counters, `it1/` leg 1's reverted try, `it2/` this head's code).

## Done

- d1896438a (leg 1): `text::compare` tests `unlent()` before each pair and compares the first pair before the loop;
  `Locale::compare_wide` `#[inline]`. Tail limits of wcschr, wcsspn, wcscmp_diff0, wcscoll_C_diff0 set to 0.
- eb3384cd6 + 17989f56e (leg 2): wcsstr/wcswcs read their needle through the cursor: `wide_text(n)` then
  `ZText::whole` (HEAD + 1 units in place, then the scanner once). `whole` is a `wcsz` reader in xtask waste.rs
  READERS, so the measure-sites check still sees the whole-measure (both rows got a written reason). The first
  form, a reader `strz::wcsz_short`, was red in the hand-back check on the merge with next: next's one-engine lint
  (EBC-ONE-ENGINE-LINT) reads `*_short` as a tier-named second path; 17989f56e removes it (same inlined read). New test
  `wcsstr_reads_the_needle_no_further_than_its_terminator_at_a_page_end` (needle 0..=40 units, terminator the
  last mapped unit; found, not found, all but the last unit found). Records: D-4.76 (amends D-4.74), SR-91.
- Plants (plants-3 on eb3384cd6): 2 of 2 CAUGHT (compare-first-pair, needle-whole-rest),
  handoff/PERF-WIDE-CURSOR-plants.txt; plants-4 repeats them on 17989f56e (results in
  mei:/mnt/zram/claude/PERF-WIDE-CURSOR/plants-4/results.txt).

## Numbers (mei, static libc.a; base = next c2f4fa143; it2 = eb3384cd6, the same read; counts3 = final head)

    row                    base     after    bar      glibc
    wcscmp_diff0 (tail)    78/78    31/31    <= 59    29
    wcscoll_C_diff0        105/105  86/86    <= 93    57
    wcsstr (tail table)    211      142      <= 145   44
    wcsstr_hit_64          368.5    293.7    <= 306   472.0
    wcsstr_miss_64         352.5    282.6    <= 305   476.0
    wcscmp_diff0_4000      67.1     31.0              29.0
    wcslen_4000 2356.7 -> 2355.5; wcschr_tail4000 42.1 -> 42.0; wcstol_tail200 271.4 -> 271.2

Rows worse in it2 vs base: memcpy_64k +15%, memset_64k +18% (glibc's own count of the same rows swings
59.0/75.5/67.5 and 32.9/56.6/37.2 across base/it1/it2: rep-string instruction counts, noise), ngettext_found
652.2 -> 675.2 (+3.5%, glibc steady 659.8; it1 651.6; code untouched by this branch; see the counts job for the
repeat), and nine rows +0.5..1.6% (mem*, layout, as TEXT-CURSOR saw).

## Decisions in force

D-4.74 (TEXT-CURSOR) plus D-4.76: a caller that needs the whole wide text reads it through `ZText::whole`;
`wide_len` keeps only its line head (reading 8 units in it made wcslen_4000 +1.4% and miss_64 +10%: SR-91, do not
retry). Leg 1 added one sentence on compare to the D-4.74 record body (a description of current code).

## Open

- The brief's wider story (vector wide scanner, every wcsto*, wcscasecmp, wcstok through the cursor) was cut by
  the coordinator to TEXT-CURSOR's leftovers; those bars are met. The wcsstr tail row (142 vs glibc 44) is the
  haystack search (`strz::find_wcs`), not the needle: a separate story if wanted.
- ngettext_found +3.5% on untouched code: confirm noise or layout from the counts job (see hand-back).

## Jobs (mei)

Final head 17989f56e: `perf-wide-cursor-gate3`, `perf-wide-cursor-plants4`, `perf-wide-cursor-counts3` (counts3 waits
for gate3 to end: both write target/niji). On eb3384cd6: gate2 rc 0 (30 suites, 11822 passed, 0 failed),
plants3 2/2 CAUGHT, it2 rc 0. SUPERSEDED: counts (rc 1: gate2 rebuilt target/niji while it linked), counts2
(killed: head changed), leg 1's gate and plants2 (killed while queued: head changed).

## Exact next step

Check counts3 against `base/` (`python3 -I cmp.py base <dir>` after copying target/niji/bench/counters-*.tsv): the
bars above, and ngettext_found back near 652 (else a layout note).
