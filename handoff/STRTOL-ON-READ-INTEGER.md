# STRTOL-ON-READ-INTEGER: hand-off (DO NOT LAND: evidence)

Branch `task/strtol-on-read-integer` (head: see the report); base `origin/next` af9a58a2f. Ruling #9666 stays in force:
strtol/strtoul keep their own parser; the duplication stays recorded (D-12.37, POST-SERIES #9666).

## What the branch holds (evidence, not for landing)

`num::parse::parse_i64`/`parse_u64` (and new `parse_i64_head`/`parse_u64_head`) run on `read_integer` through a
slice cursor `Text` (a `short` flag: the parse looked past the end of the slice, so a bounded head of a C string
can decide without measuring it). `prefix`/`digits` are gone; `read_integer`'s `bin` now gates `0b` for base 0 and 2
(scanf `%b` passes `bin: true`, so scanf is unchanged; C99 `strtol(.., 2)` keeps rejecting `0b`). The narrow
`strtol`/`strtoul` exports parse from a `strz_n` head and fall back to the whole text. Clause test
`short_path_agrees` now checks every cut of 30 texts x 8 bases x 2 dialects, signed and unsigned, head against
whole text (s08_numeric_clauses: 51 passed). Plants file ready, not run: `handoff/STRTOL-ON-READ-INTEGER-plants.txt`.

## Measurements (user instructions per call, Skylake-SP, `cargo xtask so` products, static bench link line)

Harness `handoff/strtol-on-read-integer/strto_rows.c`, runner `run.sh` (3 libniji runs identical to the
instruction; outputs (value, end, errno) identical to glibc on every row in both variants).

| row | next (before) | A: read_integer, head 20 | B: A + STRTOIMAX decimal tier kept, head 32, digit loop in locals | glibc |
|---|---|---|---|---|
| strtol_5 "12345",10 | 142 | 251 | 144 | 194 |
| strtol_neg | 142 | 258 | 144 | 197 |
| strtol_space "  12345" | 334 | 271 | 297 | 205 |
| strtol_hex0 "0x1f3a7",0 | 348 | 287 | 312 | 211 |
| strtol_19 (19 digits) | 783 | 517 | 716 | 474 |
| strtol_ovf (20 digits) | 818 | 1086 | 751 | 491 |
| strtol_end (endptr) | 149 | 263 | 151 | 204 |
| strtol_long_tail | 143 | 254 | 145 | 201 |
| strtoll_oct0 "0755",0 | 316 | 233 | 259 | 178 |
| strtoimax_5 | 142 | 251 | 144 | 194 |
| **strtoul_hex "0x1f3a7",16** | **262** | **289** | **289** | 216 |
| strtoul_dec "4000000000" | 312 | 348 | 348 | 299 |
| strtoul_neg "-5" | 160 | 183 | 183 | 119 |
| strtoul_ovf (21 digits) | 509 | 1113 | 574 | 510 |
| wcstol_5 | 270 | 282 | 282 | 214 |
| sscanf_d / _long_tail / _2d / _x / _i_hex / _ld_neg | 1048 / 1034 / 1609 / 1060 / 1111 / 1125 | same | same | 990 / 1277 / 1399 / 993 / 1050 / 1113 |

Jobs (mei): `strtol-on-read-integer-counts-before` (next), `-counts-a2` (A), `-counts-a3` (B), `-prof` (A).

## Why read_integer is slower (profile `-prof`, variant A, libniji only)

Everything inlines into `strtol_narrow`/`strtoul_narrow` (85%; `strnlen` of the head 8%). About half the
samples are the digit loop, ~22 instructions per digit (old short loop ~5): `digit_of` (letter fold, base
compare), checked mul+add with a saturating `over`, the `Option<u32>` peek with the `short` flag, and stack
stores of the cursor state. Keeping the loop's magnitude in locals (B) changed nothing on strtoul_hex (289 both).

## Open questions / next step (if reopened)

1. The bar fails on strtoul_hex/dec/neg (+27/+36/+23), wcstol_5 (+12), strtol_5 family (+2 in B). A meet needs a
   per-digit cost near the old `digits` (~10/digit): e.g. a base-specialised run in `Text::digits` (decimal and
   hex: no letter fold for base <= 10; overflow check only after 19 decimal / 16 hex digits instead of per digit),
   then profile again (`prof.sh`). Not tried: budget.
2. B's gains (strtol_space -37, hex0 -36, 19-digit -67, ovf -67, oct0 -57) come from the bounded head (no strlen)
   and could land on the OLD parser alone (head parse via `prefix`/`digits` over `strz_n`), a separate story.
3. scanf rows did not move in either variant (scanf's `read_integer` is untouched apart from the `bin` gate).

Do not redo: variant A (pure read_integer) and B's locals change: measured above.
