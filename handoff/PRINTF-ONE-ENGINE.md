# PRINTF-ONE-ENGINE (handoff, leg 2)

Branch `task/printf-one-engine`, code head `4894a0a40` (later commits: this note and the report only). Role
shiki:~/w/sh3 (Haswell E5-2697 v3). Brief: ~/state/briefs/PRINTF-ONE-ENGINE.md; plan:
docs/plans/STDIO-ENGINE-DESIGN-ANALYSIS.md on origin/task/stdio-engine-design-analysis. Decision row D-12.36
(plan/07-decisions/s12-buffered-streams.md). Plants: handoff/PRINTF-ONE-ENGINE.plants (18).

## What is in
- Leg 1 (`f8d48efcd`..`30cc3b0c2`): `crates/core/src/printf/walk.rs` one-pass loop (`skim`, `walk` over
  `InOrder`/`ByIndex`, stack-scratch integer/%p/%c/%s/%ls arms, `general` -> `conv_piece`), `Unit::put_ascii`
  widening, boundary `format_at` routing (format_walk / format_positional / format_whole), `ToWideBuffer::put`
  runs. Tests: core `printf::walk::tests`.
- Leg 2 (`4894a0a40`): brief step 5, first item. `Gather` sink (boundary printf.rs) for asprintf/vasprintf/
  obstack_printf: first 256 bytes on the stack, past that one heap vector; one copy into the caller's malloc
  block / obstack; lends its stack through `Out::room`. `Collect` (TryVec) stays for `collect`/`collect_chk` and
  the registered-handler vfprintf. Conformance `s12_symbols_printf.c`: a 602-byte asprintf and obstack_printf
  result built across the stack-to-heap move. Plants `gather-spill-prefix`, `gather-bytes-heap`; plant
  `poe-wide-room` re-anchored with perl (plants-1 refused it: two sites).

## Jobs (shiki)
- gate-1 and plants-2 (on 30cc3b0c2) were stopped by this leg: superseded by the new head (host saturated).
- check-8 on 4894a0a40: clippy + so + asprintf/obstack_printf conformance tests, rc 0.
- counts-8 rc 0. gate-2 red from my own counts job running `cargo xtask so` in sh3 during its products tests (27 x "the products are missing"); rerun alone as gate-3 (PENDING). plants-3 stopped on poe-wide-ascii (a " | " in its pattern, rewritten with ^); plants-4: 13 CAUGHT, poe-s-prec and poe-ls-prec SURVIVED: equivalent (Env::text/Env::wide return at most the precision by contract), marked equivalent:; all 18 rerun as plants-5 (PENDING). Never run a counts job in sh3 while a gate runs there.

## Counts (plan harness; base ~/work/printf-one-engine/base/summary.out, leg-1 head after7, this head after8)
Job printf-one-engine-counts-8 (instr/call base -> this head, ratio to the reference): asprintf %d 822.4 -> 721.3
(1.14x -> 1.00x). Every other row within 0.1% of leg 1. Rows ahead of stock against base: %d +0.0 (0.81x), %02d,
%x, %s, %10s, 8d/9d, lld, %.2f (0.72x), %.3f (0.67x), %e, %g (0.79x), %g17, %f 1e300 (0.16x), fprintf %d, fprintf
%.2f (0.72x), all within +-0.1%; %1$.2f +4.5% (1840.4 -> 1923.5, 0.98x: inside the 5% bound, open item 2); dprintf
%d -0.1%. General rows: %.2d -43.0%, %o -43.0%, %p -46.3%, %.100s -39.2%, %.*s -43.8%, fprintf %.*s -41.6%, %a
-19.8%, %Lf -22.1%; wide: swprintf %d -63.3%, %ls -64.6%, fwprintf %d -33.1%. Full table:
~/work/printf-one-engine/after8/summary.out on shiki.

## Open
1. Brief target not met: general rows within 10% of simple twins (%.2d 845 vs %02d 451). The simple tier's
   failed attempt (simple_conv + format_planned, ~170 instr) still runs first. Making `walk` the first path for
   byte output would regress every simple-tier row (walk ~800 vs simple ~450 on %d), which the owner's
   condition forbids; the loop's per-directive cost must come down first (profile gen2 cases on walk).
   Retire simple tier / render_lone / render_pair_s / bare %s / PlanCache only where the loop meets each row.
2. `%1$.2f` +4.6% (within the 5% bound, 0.98x ref) and whole-format path ~+85 instr: cause not found.
3. Brief step 5, rest: %If / grouped floats past 128 bytes allocate; PRINTF-LOOP-FIRST-FORMAT (#9523).
4. fwprintf %d 2.57x: the stream codec side (WideToStream).
5. instr_limits rows (EPYC 7551) not re-run with `cargo xtask bench`; plan-harness simple-tier rows +0.0..0.1%.

## Exact next step
Confirm gate-2/plants-3/counts-8 (logs ~/logs/printf-one-engine-*.log, plants results
/dev/shm/claude/printf-one-engine/plants-3/results.txt -> copy to handoff/PRINTF-ONE-ENGINE-plants.txt), then
open item 1: profile walk on %.2d/%o/%p against the simple tier's %02d path and cut the per-directive cost.
