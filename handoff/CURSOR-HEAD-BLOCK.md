# CURSOR-HEAD-BLOCK: the C-text cursor's head as one aligned block (leg 1)

Branch `task/cursor-head-block`, head: see `handoff/reports/CURSOR-HEAD-BLOCK.json`. Base: next 3a05e4b2b.
**Leg 1 result: the block head alone is slower on next. Do not land this head.**

## What leg 1 did
- `strz::ZText` (crates/boundary/src/strz.rs): the 8-unit unit-by-unit head (`HEAD`, `head` field, `read_next`,
  the head branches of `step`/`seek`/`window`) replaced by `head_block`: the aligned 32-byte block holding the
  start (two aligned SSE2 `read_volatile` loads, `_mm_cmpeq_epi8`/`_epi32`, movemask, bytes before the start
  shifted off), then the next 32-byte block only if the first holds no terminator. It is called from `learn_at` when
  `have == 0 && limit.is_none()` (out of line, `#[inline(never)]`). `unlent()` is now 0, so engines go straight to
  windows. A wide pointer not 4-aligned, or a non-x86_64 target, takes the scanner's first window. ARCH tags added
  (arch-audit).
- Test `machine_scanners::text_cursor_head_block_reads_only_the_pages_of_the_text_at_every_alignment`: byte texts
  (strtok_r subject and delimiter set, strsep set) and wide texts (wcschr, wcschrnul, wcsspn, wcscmp, wcstol) with
  0 to 80 units at every unit offset of the first 64 bytes after an unmapped page (zeros before the text), and
  ending on the last unit before an unmapped page, on both scan levels. Green on keke (check2).
- Plants `handoff/CURSOR-HEAD-BLOCK-plants.txt`: second block read unconditionally (crosses the page), shift
  removed (mask), wrong second-block index. Plants run `cursor-head-block-plants2` (keke) was still running when
  leg 1 ended.
- D-4.74 amendment row written (plan/07-decisions/s04): **it describes the block head; it must be rewritten to
  match whatever leg 2 keeps.**

## Measured (keke, EPYC 7551 Zen 1, tailcost with tails 0/200/4000/100000, static libc.a, ASLR off, two niji runs, drift 0)
Before = next 3a05e4b2b (`cursor-head-block-counts-base`), after = cf739a816 (`cursor-head-block-counts2`).
Instructions per call (T = 0 / T >= 200; glibc in brackets):

| row | before | after | glibc |
|---|---|---|---|
| wcschr | 43 / 43 | 106 / 116 | 28 |
| wcsspn | 77 / 77 | 140 / 150 | 57 |
| wcscmp_diff0 | 78 / 78 | 190 / 210 | 34 |
| wcscoll_C_diff0 | 105 / 105 | 213 / 233 | 62 |
| wcstol | 277 / 286 | 321 / 323 | 214 / 235 |
| wcstoul | 260 / 270 | 320 / 322 | 219 / 240 |
| strtok_r | 116 / 116 | 263 / 274 | 124 |
| strsep | 99 / 99 | 207 / 218 | 72 |
| wcstod | 421 / 499 | 407 / 444 | 721 |
| ether_aton | 264 / 308 | 241 / 285 | 247 |

Every other row unchanged (strtoul, strtod, inet_aton and the other narrow parsers do not read through the cursor
on next; they do on `task/perf-num-parse-cursor`, not measured here). Logs: keke `~/logs/cursor-head-block-counts-base.log`,
`~/logs/cursor-head-block-counts2.log`; script `~/work/CURSOR-HEAD-BLOCK/counts.sh <tag>`.

## Reading of the numbers
The unit-by-unit head was not the cost for answers inside the first few units: there it is inline, in registers,
a handful of instructions a unit. The block head costs per cursor an out-of-line `learn_at` call, the block, and
then the engine's window path (slice search, `find_unit`, `compare_windows` out of line, `ByteSet::read` over a
window), about 60 to 70 instructions a cursor. strtok_r, strsep, wcscmp and wcscoll hold two cursors and pay it
twice. The block only wins where the old path reached the scanner's first window (wcstod's head parse, ether_aton):
the block is cheaper than a strnlen call plus its settle check.

## Decisions in force
Premise challenge for the coordinator: "the head is the shared T = 0 cost" does not hold on next's cursor users. A
block read as the first read costs more than the unit loop for short answers. PERF-NUM-PARSE-CURSOR's T = 0 gap may
have another cause; profile there before blaming the head.

## Exact next step (leg 2)
1. Profile first (§11): `perf record`/`perf annotate` on `tc-niji wcschr` and `tc-niji strtoul` (the latter on a
   scratch merge with `task/perf-num-parse-cursor`). Find where the T = 0 instructions go.
2. Candidate (not built): a hybrid. Keep the inline unit-by-unit head for `peek`/`step`/`seek` (the old code: git show
   3a05e4b2b:crates/boundary/src/strz.rs, lines 920-1280). Use `head_block` only where the head runs out and
   `learn_at` would call the scanner for the first window (`have * unit < 64`). Short-answer rows would stay where
   they were, and rows past the head (wcstod, ether_aton) would gain. Measure with counts.sh; keep only if no row is
   slower.
3. If kept: rewrite the D-4.74 amendment, rerun plants (the plant patterns stay valid if `head_block` keeps its
   lines), gate, counts. If nothing wins: revert the strz.rs/source.rs change, keep the page-edge test (it holds for
   the unit-loop head too), and hand back DO NOT LAND with the table above.

## What not to redo
The base counts (`cursor-head-block-counts-base`) are valid for next 3a05e4b2b. Gate `cursor-head-block-gate` (on
9c7e2cf5e) passed every test (10915 passed, 0 failed; conformance 138); its only red was arch-audit, fixed in
cf739a816. `cursor-head-block-gate2` was stopped (its head is the regression).
