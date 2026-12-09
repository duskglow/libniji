# SCANF-INPUT-WINDOW: one windowed input model for scanf (design B)

Branch `task/scanf-input-window`; head at leg-2 end: 0d5562ba7. Its base STRTOD-PARSE-CORE (74cea81c1) has LANDED
on next: sync with `--base origin/next`. Role: mei `~/w/s3` (Skylake-SP; plants dir
`/mnt/zram/claude/SCANF-INPUT-WINDOW/plants-<n>`, next free n = 4). Decision D-12.37 (record written in leg 1).

## What is in

- Leg 1: `scanf::Input` lends windows (`Lent::Units/One/End`); byte stream via `stdio_compat::lend_window` /
  `consume_window`; strings via `strz::Chunks` (64-unit chunks); integers via `num::parse::read_integer`; floats
  in place. strtol/strtoul keep their OWN parser (a70b0476f; sharing cost strtoul_hex 262 -> 306).
- Leg 2 (done, do not redo): static red fixed (release note front matter; fuzz-check was already green); clippy
  (strz `Chunks` above its test module); `%b` takes `0b` in every set again (read_integer regression caught by
  scanf_engine `integer_conversions`); scanf_engine/`--lib scanf`/s08_numeric_clauses/s08_numeric_symbols strto
  green. NEW: strtod/strtof bounded head (brief item 4): `num::parse::parse_float_head` (decided when whole, or
  used > 0 && used + 8 + radix.len() <= head.len() && stop != '('), `num_compat::strto{d,f}_head`, boundary
  `strtod_narrow`/`strtof_narrow` (short text: inlined old parse on the strz_n head) + cold `strtod_long`/
  `strtof_long`. Tests: s8_2_c_0 `head_parse_agrees` (every cut, 360 texts), sym_strtod/sym_strtof long cases.
  Plants file `handoff/SCANF-INPUT-WINDOW-plants.txt`: 13 plants, all patterns verified to match once.

## Counts (plan harness, mei, instr/call). before = 74cea81c1; final2 = 528f8cdaa (BEFORE the 0d5562ba7 fix)

| row | before | final2 | stock |
|---|---:|---:|---:|
| fscanf_d | 3172.2 | 1172.0 | 835.9 |
| sscanf_d / _long_tail | 1197.0 / 1570.3 | 1048.9 / 1034.8 | 991.1 / 1278.2 |
| sscanf_lf / _short | 3339.8 / 1694.5 | 1669.5 / 1253.2 | 2248.6 / 1455.5 |
| sscanf_s / _set | 1875.6 / 1530.3 | 1246.0 / 1214.0 | 678.9 / 661.0 |
| strtod_short / _pi / _1e300 | 232.2 / 362.3 / 742.7 | 319.2 / 449.4 / 834.8 (FIXED? rerun) | 688.8 |
| strtod_long_tail | 561.4 | 340.3 | 492.5 |
| strtof_pi | 272.2 | 357.3 (FIXED? rerun) | 901.0 |

Summaries: mei `~/work/SCANF-INPUT-WINDOW/{before.summary2.log,final2.summary.log}`; compare with my script
(`python3 -I cmp.py before.log after.log 0.01`, in `/home/claude/w/.scratch/SCANF-INPUT-WINDOW/`, with prof2.sh, before_prof.sh; trivial: per row niji/host columns).

## OPEN problems (the next leg's work)

1. strtod short rows: 0d5562ba7 should bring them back to ~232 (+ strnlen vs strlen difference). Rerun counts:
   `ssh mei '~/bin/jobrun --script ~/work/SCANF-INPUT-WINDOW/counts.sh scanf-input-window-counts-final3 counts final3' < counts.sh`
   (copy counts.sh from mei first). Gate (blocking, brief): each ahead-of-stock row within 5% of before
   (strtod_short <= 243.8, strtod_pi <= 380.4, strtod_1e300 <= 779.8, strtof_pi <= 285.8). If not met: drop the
   strtod head commits (528f8cdaa + 0d5562ba7 code) with a revert commit and report it as next: with numbers.
2. printf rows +83..97 SINCE LEG 1's FIRST COMMIT (a1 = 33356a0f5), printf code untouched: snprintf_p 1490 -> 1573,
   snprintf_dot100s 1365 -> 1459, snprintf_starprec_s 1448 -> 1542, fprintf_starprec_s 1616 -> 1710, swprintf_ls
   2223 -> 2317 (+4..7%; all behind stock 2.7-5.8x; others moved -1..-2%). Hypothesis: boundary crate codegen
   (profile fast: thin LTO, codegen-units 16) changed inlining in `printf::parse_from` (34% of snprintf %.100s).
   Job `scanf-input-window-prof-before` (mei, started 07:31Z) builds 74cea81c1 in
   `/mnt/zram/claude/SCANF-INPUT-WINDOW/before-src` and profiles `d.c` (strtod "2.5") and `s.c` (snprintf
   "%.100s") by symbol into `~/work/SCANF-INPUT-WINDOW/prof-before`; head's profile is in `.../prof2`
   (prof2.sh in scratch: same probes on `~/w/s3`). Compare per-symbol instructions; if the cause is a lost inline
   that can be restored cheaply, do it; else report RULING NEEDED with these numbers (the ratchet: no measured row
   slower; PRINTF-ONE-ENGINE replaces parse_from's path next).
3. sscanf rows are ~44 above leg 1's a70b0476f numbers since `strz::Chunks` (ed48e4749): still well below before;
   note as follow-up unless cheap.

## Then

4. `cargo xtask clippy` + `cargo xtask static` on the final head; gate `scanf-input-window-gate` was killed (stale)
   -> run as `scanf-input-window-gate-2`; plants -> `scanf-input-window-plants-4` with `--dir .../plants-4`;
   `cargo xtask precheck --jobs <labels> --head <sha>`.
5. Report json + hand-back. SUPERSEDED: counts-before/a1..a4 (development), counts-final (shared-strtol head),
   counts-final2 (528f8cdaa, before the wrapper fix), plants (leg 1, stale), plants-2/plants-3 and gate (killed:
   head moved), prof-before (diagnosis only).

## Rulings to ask

- Share `read_integer` with strtol/strtoul (brief item 2)? Costs strtoul_hex 262 -> 306 as built; recommend keeping
  strtol's parser until the shared machine meets that row.
- Whatever item 2 above concludes about the printf rows.
