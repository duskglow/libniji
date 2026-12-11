# CURSOR-HEAD-BLOCK: the C-text cursor's head as one aligned block (closed: DO NOT LAND the block read)

Branch `task/cursor-head-block`; head: see `handoff/reports/CURSOR-HEAD-BLOCK.json`. Base: next 3a05e4b2b.
**Result: the block head is slower on next, so it does not land. Ruling #11212 (coordinator, 12-11T20:08Z): no
hybrid, keep the unit head, hand back INCOMPLETE with the table.** The branch's last commit restores `strz.rs`,
`source.rs`, the `machine_scanners` test and the D-4.74 row to next's versions. Only the handoff files differ from
next.

## What was built (leg 1, in history only)
- At cf739a816: `strz::ZText` with the 8-unit head (`HEAD`) replaced by `head_block`. It reads the aligned 32-byte
  block holding the start with two aligned SSE2 loads, shifts off the bytes before the start, and reads the next
  32-byte block only when the first holds no terminator. `unlent()` is 0, so engines get windows from the first
  unit.
- The page-edge test `text_cursor_head_block_reads_only_the_pages_of_the_text_at_every_alignment` (machine_scanners)
  covers byte and wide texts of 0 to 80 units, at every offset after an unmapped page, ending on the last unit before
  an unmapped page. It was green on keke. Plants `handoff/CURSOR-HEAD-BLOCK-plants.txt`: 3 of 3 caught (run
  `cursor-head-block-plants2`). The plants file is kept as a record. Its patterns match only cf739a816's code.
- Leg 2 built a hybrid but never measured it: the unit head is kept, and `head_block` is used only for the first
  window past it. It was dropped by the ruling and never committed.

## Measured (keke, EPYC 7551 Zen 1, tailcost, static libc.a, ASLR off, two niji runs)
Unit head = next 3a05e4b2b (`cursor-head-block-counts-base`). Block head = cf739a816 (`cursor-head-block-counts2`).
Each cell is instructions per call: unit head / block head / glibc. Run-to-run drift: one row in either log
(env:mktime T=500, 3722.0 vs 3722.1). 47 of 58 rows are identical.

| row | T=0 | T=200 | T=4000 | T=100000 |
|---|---|---|---|---|
| wcschr | 43 / 106 / 28 | 43 / 116 / 28 | 43 / 116 / 28 | 43 / 116 / 28 |
| wcsspn | 77 / 140 / 57 | 77 / 150 / 57 | 77 / 150 / 57 | 77 / 150 / 57 |
| wcscmp_diff0 | 78 / 190 / 34 | 78 / 210 / 34 | 78 / 210 / 34 | 78 / 210 / 34 |
| wcscoll_C_diff0 | 105 / 213 / 62 | 105 / 233 / 62 | 105 / 233 / 62 | 105 / 233 / 62 |
| strtok_r | 116 / 263 / 124 | 116 / 274 / 124 | 116 / 274 / 124 | 116 / 274 / 124 |
| strsep | 99 / 207 / 72 | 99 / 218 / 72 | 99 / 218 / 72 | 99 / 218 / 72 |
| wcstol | 277 / 321 / 214 | 286 / 323 / 235 | 286 / 323 / 235 | 286 / 323 / 235 |
| wcstoul | 260 / 320 / 219 | 270 / 322 / 240 | 270 / 322 / 240 | 270 / 322 / 240 |
| wcstod | 421 / 407 / 721 | 499 / 444 / 721 | 499 / 444 / 721 | 499 / 444 / 721 |
| ether_aton | 264 / 241 / 247 | 308 / 285 / 247 | 574 / 551 / 247 | 7324 / 7301 / 247 |
| env:strftime_Y (T=0/50/500) | 208 / 206 / 251 | | | |

On next, strtoul, strtol, strtod, inet_aton and the other narrow parsers do not read through the cursor, so their
rows did not change. They do read through it on `task/perf-num-parse-cursor`, which was not measured here.

## Reading
The unit head does not cost much for answers inside the first few units: it is inline and kept in registers, a few
instructions a unit. The block head adds about 60 to 70 instructions a cursor: the out-of-line `learn_at` call, the
block itself, and then the engine's window path (slice search, `find_unit`, `compare_windows`, `ByteSet::read`).
Rows that hold two cursors pay that twice. The block wins only where the old path already reached the scanner's first
window, as in wcstod and ether_aton.

## For the owners of the open gaps
- PERF-NUM-PARSE-CURSOR (owe #525): the wcstod gain at T>=200 (499 to 444) and ether_aton's 23 fewer instructions
  are long-number data for the number parser to judge there. They are not a reason to change the shared head. That
  branch's T = 0 gap needs a profile before anyone blames the head.
- PERF-WIDE-CURSOR: the wide rows above are next's baseline. Nothing here changes them.
- Informational: ether_aton grows with the tail (264 at T=0, 7324 at T=100000) while glibc stays at 247: its cost
  grows linearly with the text after the address (cause not profiled here). That is a separate story, not this head.

## Decisions in force
No D-4.74 amendment. The unit head (`HEAD` = 8) stays as on next.

## What not to redo
Do not build the block head or the hybrid again (ruling #11212). The base counts are valid for next 3a05e4b2b.
