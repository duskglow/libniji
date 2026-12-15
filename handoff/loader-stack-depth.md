# LOADER-STACK-DEPTH handoff

Branch `task/loader-stack-depth` (from next `6b761cb1e`). Story: DYN-START-FAULTS E3/F3, the loader's start
touched 5 stack pages. State after leg 2: stack bar met (3 pages), instruction bar NOT met; do not land yet.

## Decisions in force

- Start tables live in the loader's scratch arena, not on the stack (leg 1: `Table::at_start`, never unmapped).
- Leg 2: one arena range per start step (`Block`, table.rs): `link`'s 8 per-object tables (room for
  `FIRST_OBJS` = 8 objects, edges 16), `finish`'s 5 and `run_init`'s 2 (room for `n`, known there). A table
  past its room grows on its own (`Table::grow`, cold, out of line; `reserve` keeps only the in-room path).
- The kit programs have 2-3 objects (gdb read `RECS_LEN` = 3); arena use at exit 4656 B (base) vs 7696 B.

## Measured (mei; release products: `NIJI_FULL_PROFILE=1 cargo xtask so`, NOT the default fast profile)

Scripts in mei:~/work/LOADER-STACK-DEPTH: `run2.sh <tag>` (base vs head counts, median of 5),
`split.sh <tag>` (start alone: entry patched to exit_group), `instr.sh`, `pad.sh` (stack offset sweep),
`step.py` + `symbolize.py` (exact per-symbol instruction counts by gdb single-step of our own ld.so/libc;
ls start-only takes < 60 s). Head h5 = this commit (jobs `loader-stack-depth-counts-5`, rerun on the final head as `loader-stack-depth-counts-7`: same counts within 15):

| row | base | h5 |
|---|---|---|
| stack pages (all 4) | 5 | 3 |
| instr ls en / C | 341539 / 251776 | 341935 / 252132 |
| instr bash en / C | 504102 / 418240 | 504475 / 419347 |
| instr gawk en / C | 718285 / 594210 | 718702 / 595325 |
| faults | within +-2 of base, no clear gain | |

Facts established (do not redo): instruction counts are deterministic with ASLR off and the delta is
real work, not stack alignment (pad.sh: constant across 16 stack offsets); libc.so.6 is identical but for
36 bytes, so the delta is all in ld.so; ld.so's memmove has no alignment-dependent path at these sizes;
`ld.so --list` differs by +23 only. Start-only delta (ls) +457 by step.py: `finish` +193, `run_init` +92,
`link` +72 net, memmove/move_sse2 +73, memset -42. The per-take cost was NOT the cause (leg 1's ~20 takes
vs one per step: same total); force-inlining the Block helpers changed nothing (h6, reverted).
bash/gawk C carry about +650 more AFTER the start (full minus start-only), not attributed yet: the gdb
single-step of full `bash --version` ran > 10 min (first try spewed 59 MB of gdb output; rerun with output
to /dev/null was stopped at hand-back after 8 min unfinished: give it a job and up to 15 min per run).

## Next (exact step)

1. Attribute the run-time +650 (bash C): step `bin-base/bash` and `bin-h5/bash --version` (step.py, output
   to /dev/null, STEP_OUT=stepb-<tag>.hist), then `symbolize.py <p-base dir> <p-h5 dir> stepb-base.hist stepb-h5.hist`.
2. Cut the start delta: in `finish`/`run_init` the tables are reserved to `n` at once and then overwritten
   (global, biases, hooks): build them straight in the block without the fill pass, or keep `finish`'s and
   `run_init`'s tables on the stack (their frames were not the deep pages; measure the stack pages again) and
   use the Block only for `link`, whose frame was the 2-page toucher.
3. Then gate, plants (file has 4 rows: 2 from leg 1, block-carve-stays and block-room-short), counts on the
   final head; JOBS: gate, plants, counts.
