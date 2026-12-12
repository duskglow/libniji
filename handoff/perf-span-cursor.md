# PERF-SPAN-CURSOR handoff

Branch `task/perf-span-cursor`, code head 4e2d8535a (base next b4b6f968f). Host keke (Zen 1), role n2.

## Done
- strspn, strcspn, strpbrk and the `__strspn_c1..3`, `__strcspn_c1..3`, `__strpbrk_c2..3` forms read the subject
  through `strz::byte_text` with `text::span` / `text::find_where`. The set is read through its own cursor
  (`bytes::ByteSet::read`), as strtok does, so it is not measured either.
- strverscmp, `__strverscmp`, versionsort and versionsort64 go through a new streaming engine,
  `niji::text::compare_versions`, over two sources. `bytes::compare_versions` is its slice form, so one engine
  serves both (pillar 2). versionsort reads `d_name` through `strz::dirent_text`, which replaces the measuring
  `strz::dirent_name`.
- measure-sites rows for the removed measures and the `norow` lines of the compat forms are gone. The waste slope
  limits of strspn, strcspn, strpbrk and strverscmp_diff0 are now 2.
- strtok/strsep were not changed: TEXT-CURSOR already reads them through the cursor (flagged #11097).

## Counts (keke Zen 1, instructions per call, T = 0/200/4000; kit handoff/perf-pattern-audit/kit/tailcost.c)
| row | glibc | before | after |
|---|---|---|---|
| strspn | 36 | 127/167/439 | 72/72/72 |
| strcspn | 43 | 116/156/428 | 65/65/65 |
| strpbrk | 41 | 119/159/431 | 68/68/68 |
| strverscmp_diff0 | 44 | 107/187/731 | 87/87/87 |
| strtok_r | 124 | 116/116/116 | unchanged |
| strsep | 72 | 99/99/99 | unchanged |
| strcasestr | 247/284/293 | 306/379/651 | unchanged (reverted, below) |

Jobs: perf-span-cursor-counts-before (base), perf-span-cursor-counts-after2 (span and strverscmp rows; code unchanged since), perf-span-cursor-counts-2 (final head).

## Proof
- Black-box probe, glibc vs libniji (job perf-span-cursor-probe; source kept in the agent scratch, not committed):
  same output on all 609,961 strverscmp pairs of strings of up to 4 characters over `012a.`, 14 long-run pairs, and
  3,000 random strspn/strcspn/strpbrk/strcasestr cases of up to 9,000 bytes at alignments 0..63.
- Tests: s4_3_c_6 gained one pair per run rule (values from the probe). sym_strcasestr gained two matches that cross
  the 8-byte head and a 64-byte group; they apply to any future cursor form of strcasestr.
- Plants: handoff/PERF-SPAN-CURSOR-plants.txt, 5 plants (span set, strcspn negation, integral run, fractional
  zeros, versionsort argument order).

## Not done / next
1. strcasestr through the cursor (`conv::find_text_ci`: searches `Held::known()` window by window with needle-1 bytes
   of overlap, grows the window before searching it while the window cannot hold the needle). It was flat
   (437/446/446) but dearer than 306/379 at T = 0/200, so it was reverted (commit 3). The profile (perf record,
   instructions:u, "abXab"/"bx") split it as: find_core 37% plus its out-of-line closure 12%, the find_text_ci loop
   29%, learn_at 7%, needle strlen 8%. Next: a fixed cost at or below the measured path before it goes through the
   cursor. Two options: search the head bytes with find_core's scalar loop inlined (no window loop for windows under
   16 bytes), or measure only `m` bytes up front. The design is in the reverted commit 7a901559d^..adc750570
   (conv.rs hunk).
2. Saturation register: the remaining fixed T = 0 gaps (strspn 72 vs 36, strcspn 65 vs 43, strpbrk 68 vs 41,
   strverscmp 87 vs 44) need an SR record (`records/saturation/SR-<n>.toml`, id via `ops reserve`, then
   `cargo xtask records-gen`). It is not written yet because a regenerated file after the gate would have made the
   gate stale. This is the next story's fixed-cost work: the ByteSet build (32-byte table) for each call dominates
   a 2-byte set.
3. The proof rows `strspn_tail4000` and `strtok_r_line200` do not exist on next (PERF-NUM-PARSE-CURSOR has not
   landed). The waste-counts rows (bench/waste/tailcost.c) and the audit kit cover the same inputs.
