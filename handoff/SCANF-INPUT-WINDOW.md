# SCANF-INPUT-WINDOW: one windowed input model for scanf (design B)

Branch `task/scanf-input-window`; base STRTOD-PARSE-CORE (74cea81c1, landed on next; sync with `--base origin/next`).
Code head: fba21f954 (leg 3); the handoff commits after it touch only `handoff/`. Role: mei `~/w/s3` (plants dirs
`/mnt/zram/claude/SCANF-INPUT-WINDOW/plants-<n>`, next free n = 6). Decisions D-12.37 (corrected in leg 3) and D-12.38.

## What is in (do not redo)

- Leg 1: `scanf::Input` lends windows; byte stream via `stdio_compat::lend_window`/`consume_window`; strings via
  `strz::Chunks`; integer fields via `num::parse::read_integer`; floats parsed in place. strtol/strtoul keep their own
  parser (sharing cost strtoul_hex 262 -> 306).
- Leg 2: static/clippy fixes; `%b` takes `0b` again; strtod/strtof bounded head (`num::parse::parse_float_head`,
  `strtod_narrow`/`strtof_narrow` + cold `_long`).
- Leg 3: counts on 0d5562ba7 meet the strtod gate. The printf +94 rows since a1 are diagnosed and fixed (fba21f954):
  `printf::is_conversion` searched a 23-byte table with `<[u8]>::contains`, which costs more or less depending on
  how the linker aligns the table. The branch's new rodata moved the table, so `parse_from` ran 431 -> 525
  instructions per `snprintf("%.100s")`, exact Intel PT count on our own static binaries, with byte-identical code.
  It is now a `match` (D-12.38). D-12.37 corrected: strtol keeps its parser; strtod reads a bounded head.

## Counts (plan harness, mei, instr/call). before = 74cea81c1; final3 = 0d5562ba7; final5 = fba21f954

| row | before | final3 | stock |
|---|---:|---:|---:|
| fscanf_d | 3172.2 | 1171.9 | 836.2 |
| sscanf_d / _long_tail | 1197.0 / 1570.3 | 1050.4 / 1036.3 | 991.8 / 1279.2 |
| sscanf_lf / _short | 3339.8 / 1694.5 | 1670.4 / 1254.0 | 2249.3 / 1456.0 |
| sscanf_s / _set | 1875.6 / 1530.3 | 1247.2 / 1215.0 | 679.1 / 661.3 |
| strtod_short / _pi / _1e300 | 232.2 / 362.3 / 742.7 | 240.3 / 370.4 / 751.3 | 689.4 / 1157.2 / 1398.3 |
| strtod_long_tail | 561.4 | 358.5 | 492.8 |
| strtof_pi | 272.2 | 280.4 | 901.7 |
| snprintf_dot100s / starprec_s | 1365.2 / 1448.3 | 1460.2 / 1543.3 (fixed in fba21f954) | 435.7 / 416.7 |

final5 (fba21f954) is in `~/work/SCANF-INPUT-WINDOW/final5` on mei. The report json has its numbers when they
came in before the hand-back. Compare with `$S/work/SCANF-INPUT-WINDOW/cmp.py before.summary2.log final5.summary.log`.

## Jobs (mei)

- `scanf-input-window-gate-3` (final head; starts after counts-final5 ends): the proof gate, PENDING at hand-back.
- SUPERSEDED `scanf-input-window-gate-2` (fba21f954): 11743 tests passed, 138 conformance passed. The only red is static
  private-paths, caused by a home path in this handoff, now fixed.
- SUPERSEDED `scanf-input-window-plants-4`: 11 CAUGHT, 3 SURVIVED. The three that survived (consume-unpublished,
  stale-window, conversion-letter-dropped) did so only because scanf_products/printf_products skipped:
  `SKIPPED ...: no localedef`, since the plants run cannot start localedef.
  `scanf-input-window-plants-5` reruns those three on the locale-free tests the plants file now names.
- `scanf-input-window-lint-3`: clippy rc 0; static rc 1 (the same private-path line).
- Do not run two jobs in `~/w/s3` at once: the gate replaced `target/niji` under counts-final4 (void).

## Open / next step

1. If plants-5 or counts-final5 had not ended at the hand-back, check them. For final5, the printf rows should be at or
   below before (1365/1448/1616/2223) and every other row as in final3.
2. `cargo xtask precheck --jobs scanf-input-window-gate-3,scanf-input-window-plants-5,scanf-input-window-counts-final5 --head <sha>`.
3. Follow-ups (not this story): sscanf rows about 44 above leg 1 since `strz::Chunks`. The plants harness should
   provide localedef, or the product tests should say why they skip; this is INFORMATIONAL.

## Rulings to ask

- Share `read_integer` with strtol/strtoul (brief item 2)? As built, it costs strtoul_hex 262 -> 306. Recommendation:
  keep strtol's parser until the shared machine meets that row.
