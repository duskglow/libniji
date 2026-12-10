# STRTOL-HEAD-PARSE: hand-off (DO NOT LAND: evidence, no library change)

Branch `task/strtol-head-parse`, base `origin/next` 9b818d928. The coordinator's note of 2026-12-10T22:37Z (owner
12-10) stopped the story: strtol will be the first adopter of the NUL-bounded cursor (EFFICIENT-BY-CONSTRUCTION
pillar 1), not a bounded-head patch. The branch carries the patch commit (62e31f961), its revert (c565f11f3) and
this evidence; the net library change against next is nothing.

## What was tried (`strtol-head-parse/head-parse.patch`, applies to 9b818d928)

The existing parser (`prefix` then `digits`, shared as `run`) also ran over a 32-unit head (`strz_n`/`wcsz_n`) in
strtol (after the STRTOIMAX one-pass shapes), the strtoul family and the wcstol/wcstoul families. Decision rule:
every unit the parse examines lies at or before `end + 1` (the digits stop at `end`; the prefix looks two units
past a `0` at `i` only when that `0` is a digit, so `end >= i + 1`), so the head decides when it is the whole text
or `end + 1 < head.len()`; otherwise the whole-text parse runs as before. The s08 clause test checked head against
whole at every cut (22 texts, 8 bases, both dialects, signed/unsigned, narrow/wide); export tests added texts
crossing the 32nd unit. Plants written (`strtol-head-parse/plants.txt`, 7), not run: stopped before the gate.

## Measurements (user instructions per call, Haswell-EP, `cargo xtask so` products, static link; 3 runs each)

Harness `strtol-head-parse/strto_rows.c` (STRTOL-ON-READ-INTEGER's plus 4 long-tail rows) and `run.sh` (reads
column 3 of the `ctr` line; the old runner read column 7, which now prints 0). Outputs (value, end, errno)
identical to glibc in both runs. Jobs on shiki: `strtol-head-parse-counts-before` (9b818d928, libc.a 11f3cc83),
`strtol-head-parse-counts-after` (62e31f961, libc.a def16eb8).

| row | next | head parse | delta | glibc |
|---|---|---|---|---|
| strtol_5 / _neg / strtoimax_5 / _long_tail / _end | 142 / 142 / 142 / 143 / 149 | 142 / 142 / 142 / 143 / 148 | 0 | 194-204 |
| strtol_space "  12345" | 334 | 299 | -34 | 205 |
| strtol_hex0 "0x1f3a7",0 | 348 | 313 | -34 | 211 |
| strtoll_oct0 "0755",0 | 316 | 281 | -35 | 178 |
| strtol_19 | 783 | 749 | -34 | 474 |
| strtol_ovf (20 digits) | 818 | 789 | -28 | 491 |
| strtol_hex_tail "0x1f3a7 "+4 KB,0 | 681 | 325 | -356 | 218 |
| **strtoul_hex "0x1f3a7",16** | 262 | **306** | **+44** | 216 |
| **strtoul_dec "4000000000"** | 312 | **376** | **+64** | 299 |
| **strtoul_neg "-5"** | 160 | **188** | **+28** | 119 |
| **strtoul_ovf (21 digits)** | 509 | **609** | **+99** | 510 |
| strtoul_long_tail "12345 "+4 KB | 562 | 282 | -280 | 206 |
| strtoul_hex_tail | 597 | 317 | -280 | 223 |
| wcstol_5 | 270 | 256 | -13 | 214 |
| wcstol_long_tail (1 K units) | 5755 | 322 | -5432 | 235 |
| sscanf_d / _long_tail / _2d / _x / _i_hex / _ld_neg | 1049 / 1035 / 1610 / 1061 / 1112 / 1126 | same (+-1) | 0 | 992 / 1313 / 1402 / 995 / 1053 / 1116 |

Premise check: the "next" column reproduces #10390's before-numbers row for row on this host class, and the
strtol gains match its B variant (-34 to -35 against -36/-37/-57/-67 there: B also changed the digit loop).

## Open findings for the cursor work

1. The bar was not met even before the stop: the short strtoul rows got slower (+28 to +99). Not profiled.
   Likely causes to check first: the head path wraps the parse in `Option<ParsedUnsigned>` plus a second
   `with_errno` call site per helper, and strtoul has no one-pass tier ahead of it as strtol has (strtol's short
   rows did not move because STRTOIMAX answers them first). The cursor design should keep a cheap common-shape
   tier for strtoul too.
2. The long-tail rows are where measuring the whole text costs most today: wcstol_long_tail 5755 vs glibc 235
   (24x), strtoul_long_tail 562 vs 206, strto*_hex_tail ~600-680 vs ~220. A NUL-bounded cursor removes this by
   construction; these four rows (in `strto_rows.c`) are a ready acceptance check.
3. The `end + 1` rule (above) is the exact look-ahead bound of the current grammar, if the cursor needs it.

Do not redo: the head-parse variant of the old parser (measured above).
