# STORY-GATE-CPU-SPLIT handoff (planning; done)

Branch task/story-gate-cpu-split (handoff files only; nothing in the product changes). No jobs run: logs and ops.db only.
Scripts and extracted data: ~/w/.scratch/STORY-GATE-CPU-SPLIT/ (bin/extract.py runs on a host over ~/logs/<label>.log;
bin/run_extract.sh, analyze.py, sample.py, steps.py; jobs.tsv, jobs_fig.tsv, analysis2.txt, sample.txt, steps.txt).
Rerun all: `bash bin/run_extract.sh && python3 -I bin/analyze.py && python3 -I bin/sample.py && python3 -I bin/steps.py`.

## Population
ops.db jobs, kind named, label like '%gate%' (not ci-gate): side A 11-27..12-03 n=49, side B 12-08..09 n=85, all rc 0;
every log found on its host, none overwritten later. Median wall 13.0 -> 20.8 min, CPU 52.6 -> 89.9 min.
The label filter mixes three log kinds: full `cargo xtask affected --run` logs (A 27, B 55), short ones (agent
tail/summaries: A 20 at 3.6 min, B 25 at 11.7 min) and hand commands (A 2, B 5). Medians below use the full logs.

## Sample: last 10 full gate logs per side (sample.txt)
| side | wall | CPU-min | targets selected | conformance | `Compiling` lines | cargo `Finished` s |
|---|---|---|---|---|---|---|
| A | 11.1 (0.8..90.5) | 48.5 (1.3..393) | 3 (0..296) | 0 (0..56) | 7 | 28.1 |
| B | 30.1 (9.3..60.2) | 172.6 (42.5..256) | 46.5 (0..234) | 9 (0..154) | 0 | 0.1 |
All full logs: targets selected median 3 -> 32 (q3 5 -> 106); B keke 85, shiki 74.5, mei 2.

## Cause: selection size (work), not per-selection cost
CPU per job by selection bin (all full logs): 0 targets A 48 / B 80 (n 11/15); 1-9: 67 / 65; 10-49: 104 / 110;
50+: 174 / 182. Per bin the cost is flat except the 0-target bin; the share of jobs selecting 50+ targets went
6/27 (22%) -> 25/55 (45%), and those jobs hold 5,056 of B's 7,674 CPU-min. B is the design series (heap, loader,
threads, stdio/printf/scanf, libm): changes in crates/boundary, crates/core/src, crates/rt select 100-280 targets
(STATIC-MALLOC-INTERNAL-2 230, SCANF-INPUT-WINDOW 234, LIBM-LD-HEADS-ON-CORES 282, LOCALE-ADDRESS-SPACE-2 261,
PTHREAD-GETATTR-STATIC-TLS-SIZE-2 241; full list in sample.txt). Most selected targets: one changed boundary file.
Runner step time (summed step wall, minutes per job; steps.txt): tests (`test -p` all passes) 10.7 -> 18.0,
products (`cargo xtask so`) 8.4 -> 9.2, "xtask tests that run no products" 14.8 -> 15.1. So +7 of the +9
step-minutes per job is the selected tests. Compile is not the cause where it shows: `Compiling`/`Finished` lines
are ~0 in B, but cargo builds inside a `test -p` step are not split out (see the missing line below).

## Missing figure (tooling story)
Logs cannot split compile from run inside a test step, nor give CPU per step. Proposed line, one per runner step:
`step: <name> build <s> run <s> cpu <s> tests <n>` (cargo --no-run time, run time, the step's rusage CPU, tests run).

## Fixes ranked by minutes per story (step-minutes per full gate; medians)
1. "xtask tests that run no products": ~15 step-min in almost every full gate on both sides, the largest fixed
   item. Shard/parallelise it (same tests): tooling. Narrowing when xtask is not touched: RULING NEEDED.
2. Wide selection from crates/boundary and core src changes: +7 min per story on B's mix. Any narrowing (one pass
   instead of native + exports-interposed + products, finer file->test map) changes what is tested: RULING NEEDED.
3. Products step 8-9 min per gate (libc-archive ~270 s on keke): reuse a cached product when its inputs match
   (PRODUCT-CACHE-KEY-INPUTS, from CI-GATE-TREND-CAUSE; landing state not checked here).
4. The step line above, so the next trend split is one query.

Open: why the 0-target bin rose 48 -> 80 CPU-min (host mix or the xtask step; not split). Do not redo the extraction.
