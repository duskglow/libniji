# PRINTF-ONE-ENGINE (handoff, leg 1)

Branch `task/printf-one-engine`, code head `30cc3b0c2` (later commits: this note and the report only). Role
shiki:~/w/sh3 (Haswell E5-2697 v3). Brief: ~/state/briefs/PRINTF-ONE-ENGINE.md; plan:
docs/plans/STDIO-ENGINE-DESIGN-ANALYSIS.md on origin/task/stdio-engine-design-analysis. Decision row D-12.36
(reserved, written in plan/07-decisions/s12-buffered-streams.md). Plants: handoff/PRINTF-ONE-ENGINE.plants (16).

## What is in
- `crates/core/src/printf/walk.rs`: `skim` (InOrder / Positional / Whole), `walk` over a `Source` (`InOrder`
  over a `VaArgs`, `ByIndex` after a types pre-pass), integer/%p/%c/%s/%ls arms from a stack scratch, everything
  else through `general` -> `conv_piece` (factored out of `render_from`, which now passes its one `Field`).
  `Unit::put_ascii` widens library ASCII for wide output (no decode). `is_conversion` is a `matches!` (was a
  23-byte linear search, ~66 instr per directive on every path).
- Boundary `format_at`: no registered conversions -> skim -> `format_walk` (LazyEnv: errno at entry, locale and
  MXCSR on first use) / `format_positional` (parse pre-pass, args by class, `walk(ByIndex)`, eager Env) /
  `format_whole` (the old parse+args+render). `ToWideBuffer::put` copies runs.
- Tests: core `printf::walk::tests` (78,000 single directives x 4 argument sets, byte and wide, plus sequences,
  positional and mixed numbering; skim table). Core printf lib tests 16/16 on the head (round-7 check).

## Counts (plan harness, ~/work/printf-one-engine/{base,after7}/summary.out on shiki; jobs
printf-one-engine-basecounts-1 and printf-one-engine-round-7; instr/call base -> head, ref)
%.2d 1480.8->845.1 (527.4); %o 1521.5->868.3; %p 1472.6->791.3; %.100s 1345.4->818.3; %.*s 1420.6->799.3;
fprintf %.*s\n 1621.7->947.3; %a 2363.1->1894.3; %Lf 1836.7->1429.8; swprintf %d 2106.7->773.9 (548.6);
%ls 2229.4->790.3 (400.4); fwprintf %d\n 3709.5->2481.2 (967.1); %1$d 1490.9->1489.8; fprintf %1$d 1718.7->1702.4;
%1$.2f 1840.4->1924.5 (+4.6%, 0.98x ref). Simple-tier rows (%d, %02d, %x, %s, %.2f, %.3f, %g, %e, %f 1e300,
fprintf %d/%.2f, asprintf, 8d/9d, lld): +0.0..0.1%; dprintf %d +0.4% (1495.9->1502.2).

## Open (not done in this leg)
1. Brief target not met yet: general rows within 10% of simple twins (%.2d 845 vs %02d 451). The simple tier's
   failed attempt (simple_conv + format_planned, ~170 instr) still runs first. Next: make `walk` the first
   path for byte output and measure it against the simple-tier rows; retire simple tier / render_lone /
   render_pair_s / bare %s / PlanCache only where the loop meets each row (owner's condition, brief).
2. `%1$.2f` +4.6% and the whole-format path ~+85 instr vs base (round 6 measured %1$d +6.8% there); cause not
   found (skim ~30 + an extra frame explain part). Through ByIndex the float row was 2030: profile
   (gen2.c case 0, ~/work/printf-one-engine/h) showed parse_from 21.6%, format_positional 20.8%, general
   10.7%, format_float 10.7%. Find it before more routing.
3. Brief step 5 (asprintf collect-then-copy; %If / grouped-float allocation; PRINTF-LOOP-FIRST-FORMAT #9523): not
   started.
4. fwprintf %d still 2.57x: the stream codec side (WideToStream), not the loop.
5. instr_limits rows (EPYC 7551) are all simple-tier formats; not re-run with `cargo xtask bench` in this leg.

## Exact next step
Wait for `printf-one-engine-gate-1` and `printf-one-engine-plants-1` on shiki (started 05:38Z on 30cc3b0c2; results
in ~/logs and /dev/shm/claude/printf-one-engine/plants-1/results.txt), copy the plants results to
handoff/PRINTF-ONE-ENGINE-plants.txt, then item 1 above. Harness: ~/work/printf-one-engine/h/round.sh <name> on
shiki (check + build + counts + gen2 profile; compare with base/summary.out).
