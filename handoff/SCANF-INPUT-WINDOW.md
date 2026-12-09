# SCANF-INPUT-WINDOW: one windowed input model for scanf (design B)

Branch `task/scanf-input-window`, stacked on `task/strtod-parse-core` (74cea81c1, not landed). Role: mei `~/w/s3`
(Skylake-SP; plants dir `/mnt/zram/claude/SCANF-INPUT-WINDOW/plants-<n>`). Sync with
`--base origin/task/strtod-parse-core`. Decision D-12.37 (reserved, record written). Head at leg-1 end: ed48e4749 (WIP).

## What is in (leg 1)

- `scanf::Input<'s>` lends `Lent::Units(slice, last)` / `Lent::One(unit)` / `End` and is told the units taken
  (`lend(used)`, `finish(used)`). `Reader` peeks then bumps; `refill` is the only dynamic call (one per window).
- Byte stream: `stdio_compat::lend_window` / `consume_window` + core `State::window` (fill as getc does).
  Strings: `strz::Chunks` (64-unit chunks, never measured; sound: `take` is clamped to the last chunk). Wide
  stream: one decoded character, given back once at `finish(0)`.
- Integers: `num::parse::read_integer` (Cursor machine, width via `Limited`; scanf `read_int` gone).
  Floats: narrow fields scanned/parsed in place (`InPlace`), copied (`Copied`) only on straddle/wide/`'`.
  Text: byte runs stored at once (`Out::put_bytes`), terminator stored directly (no TryVec alloc).
- strtol/strtoul stay on their OWN parser (commit a70b0476f): sharing `read_integer` made strtoul_hex
  262 -> 306 (+17%) after two tuning attempts. RULING NEEDED item below; do not re-share without a fix.

## Counts (plan harness, mei, instr/call; before = 74cea81c1, after = a70b0476f code; `~/work/SCANF-INPUT-WINDOW/`)

| row | before | after | stock |
|---|---:|---:|---:|
| fscanf_d | 3172.2 | 1171.9 | 835.5 |
| sscanf_d | 1197.0 | 1004.8 | 990.8 |
| sscanf_d_long_tail | 1570.3 | 985.9 | 1278.1 |
| sscanf_2d | 1935.6 | 1566.3 | 1400.2 |
| sscanf_x | 1199.0 | 1016.8 | 993.8 |
| sscanf_lf | 3339.8 | 1625.4 | 2247.2 |
| sscanf_lf_short | 1694.5 | 1209.1 | 1454.5 |
| sscanf_s | 1875.6 | 1202.0 | 678.5 |
| sscanf_set | 1530.3 | 1170.0 | 660.6 |

(the counts-final job ran on 4677a49e6 = shared strtol; its strto rows are superseded; rerun on the final head.)
Kept gains: printf/fprintf code untouched (a1-a4 printf rows within 0.3% of before); strtod/strtof rows unchanged
(362.3/232.2/742.7/272.2). bench/instr_limits.tsv has no scanf/strto rows.

## Exact next steps (leg 2)

1. `cargo xtask static` reds: (a) fuzz-check: `fuzz/fuzz_targets/scanf.rs` does not build (fuzz/ is its own
   workspace: run `cargo xtask fuzz-check`, likely an import of `FmtUnit`/`Lent` or the `Text` type params);
   (b) `docs/release-notes.d/SCANF-INPUT-WINDOW.md` needs the `---` front matter (copy another note's header).
   Then `cargo xtask clippy` (boundary's `unsafe fn new` allow was just added, unverified).
2. `cargo test -p niji --test scanf_engine` (sink now merges a text stored in pieces) and `--lib scanf`.
3. Jobs on the final head: gate (`cargo xtask affected --run`), plants
   (`handoff/SCANF-INPUT-WINDOW-plants.txt`, 8 plants, 2 need `cargo xtask so`), counts
   (`~/work/SCANF-INPUT-WINDOW/counts.sh <tag>` via `jobrun --script`, compare with `before.summary.log`).
4. Not done: strtod's bounded head (brief item 4, second half; strtod_long_tail 561 vs stock 492). A safe rule:
   parse `strz_n(s, 64)`; decided when the head holds the terminator, or `used > 0 && used + 8 <= len` and
   `head[used] != '('`; else the whole string. Measure the extra parse against strz's cost first.
5. Report json + hand-back. SUPERSEDED: counts-before/a1..a4 (development), plants (killed, stale head),
   counts-final (ran the shared-strtol head).

## Rulings to ask

- Share `read_integer` with strtol/strtoul (brief item 2)? Costs strtoul_hex 262 -> 306 as built; recommend
  keeping strtol's parser until the shared machine meets that row (a follow-up with a profile of the digit loop).
