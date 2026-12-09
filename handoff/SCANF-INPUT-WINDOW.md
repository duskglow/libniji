# SCANF-INPUT-WINDOW: one windowed input model for scanf (design B)

Branch `task/scanf-input-window-3` (continues `task/scanf-input-window-2` and `task/scanf-input-window`); base
STRTOD-PARSE-CORE (74cea81c1, on next; sync with `--base origin/next`; merges cleanly with next 708066bb3). Library
code as in leg 3 (fba21f954) except printf.rs, which is back at the merge base (leg 4, below). Decisions D-12.37 and
D-12.38. Leg 5 role: mei `~/w/s2`; plants dirs `/mnt/zram/claude/SCANF-INPUT-WINDOW-3/plants-<n>` (next free n = 2).

## What is in (do not redo)

- Leg 1: `scanf::Input` lends windows; byte stream via `stdio_compat::lend_window`/`consume_window`; strings via
  `strz::Chunks`; integer fields via `num::parse::read_integer`; floats parsed in place.
- Leg 2: `%b` takes `0b` again; strtod/strtof bounded head (`num::parse::parse_float_head`, `strtod_narrow`/
  `strtof_narrow` + cold `_long`).
- Leg 3: printf's +94 rows were traced to a layout-dependent table search in `printf::is_conversion` (D-12.38).
- Leg 4 (SCANF-INPUT-WINDOW-2):
  - printf.rs is back at the merge base: PRINTF-ONE-ENGINE-2 put the same `match` on next, so this branch's copy
    only made the merge conflict. D-12.38 keeps the layout reason and names next's code. The printf plant went with it.
  - Ruling #9666 in force: strtol/strtoul keep their own parser until `read_integer` meets strtoul_hex (262 as
    built against 306 shared); scanf uses `read_integer`. On the post-series list.
  - Coordinator note 12-09 (startup_instr_c red in trains 1151-1154): measured, this branch does not move it.
- Leg 5 (SCANF-INPUT-WINDOW-3; leg 4 ended red only on a refused command, its work was done):
  - Clippy and static green on the inherited head 1f402a62d (`scanf-input-window-3-lint`).
  - `stdio_short_io fscanf_mismatch_leaves_byte_and_eof_repeats` now scans "5ab" with %d twice (1/5, then 0 at
    'a'; glibc 2.39 probe on mei agrees). The consume-unpublished plant fails it at once and its plants line runs
    only that test: the other fscanf tests loop forever under the plant, which had cost the 600 s timeout.
  - No library code changed: the leg 4 counts below still describe this head.

## Evidence (leg 4)

- startup_instr_c, keke (EPYC 7551), staged static `cbench_startup` built on mei (release), next 47b00a3c1 vs
  next + this branch (scratch merge 3065ace6a, printf.rs taken from next), 5 interleaved rounds: 2236 in every round on
  both (limit 2237). `perf stat` of one `true` child: page faults next 10, 10, 10, 11, 11 vs merged 9, 9, 10, 10, 10;
  instructions:u 3109-3110 on both. Same PT_LOAD count (text +25 KB, no read-only flip). startup_kinstr_c medians
  161536 vs 164677 (+1.9%; next's own spread 159993-190948). Jobs keke `scanf-input-window-2-startup-count-2`, `-3`.
- Counts, plan harness (`~/work/SCANF-INPUT-WINDOW/harness`), mei Xeon 8151, the same two staged trees, instr/call:

| row | next | next + branch | stock |
|---|---:|---:|---:|
| fscanf_d | 2886.0 | 1117.8 | 835.5 |
| sscanf_d / _long_tail / _2d / _x | 1093.9 / 1466.3 / 1856.6 / 1095.9 | 1019.9 / 1005.9 / 1569.2 / 1033.9 | 990.9 / 1278.1 / 1400.2 / 993.8 |
| sscanf_lf / _short | 2801.4 / 1502.3 | 1990.6 / 1288.1 | 2247.3 / 1454.5 |
| sscanf_s / _set | 1819.5 / 1372.1 | 1353.0 / 1097.9 | 678.5 / 660.7 |
| strtod_short / _pi / _1e300 | 231.2 / 361.3 / 734.7 | 240.2 / 370.3 / 743.6 | 688.8 / 1156.2 / 1397.1 |
| strtod_long_tail | 558.4 | 357.3 | 492.4 |
| strtof_pi | 271.2 | 280.2 | 901.0 |
| strtol_5 / strtoul_hex | 139.2 / 261.2 | 139.2 / 261.2 | 194.3 / 216.2 |
| printf rows (all 33) | | within 0.4 of next | |

  Job mei `scanf-input-window-2-counts-2`. The strtod/strtof short rows pay +9 (1.2-3.9%) for the bounded head,
  inside the owner's 5%; the long tail gains 36%.

## Jobs (mei unless named)

- `scanf-input-window-2-lint` (inherited head 69aee6418): clippy and static rc 0.
- `scanf-input-window-2-gate`: direct tier plus `NIJI_FULL_PROFILE=1` so and `hot_text_products` (§9).
- `scanf-input-window-2-plants`: 13 CAUGHT, 0 SURVIVED (`handoff/SCANF-INPUT-WINDOW-plants.txt`).
- Stages: `scanf-input-window-2-stage-next`, `-stage-merged` (tarballs in `~/work/scanf-input-window-2/`).
- Leg 5, final head: `scanf-input-window-3-gate` (direct tier plus `NIJI_FULL_PROFILE=1` so and `hot_text_products`),
  `scanf-input-window-3-plants` (`/mnt/zram/claude/SCANF-INPUT-WINDOW-3/plants-1`).

## Open / next step

1. Nothing left in this story: it should land.
2. The CI red of leg 3's run (`fstree_products fstree_equals_the_reference`) was on the reference side: the host's
   stat chain stopped at l35, not l40 (the test's own message calls it a fault in that run). Not this branch's code.
3. Follow-ups (not this story): sscanf_s/_set are still 2x stock (`strz::Chunks`); strtol onto `read_integer`
   when it meets strtoul_hex.
