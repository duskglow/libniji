# STDIO-PERF-FOLLOWUPS-3 (handoff)

State: branch `task/stdio-perf-followups-3` (on top of `task/stdio-perf-followups-2` 41606223f), code head cf1b376b2 (fix dde67114f, comment corrected in cf1b376b2)
(handoff commit on top). Jobs on cf1b376b2: gate-2 (21 suites, 8529 passed), plants-2 (1 CAUGHT), counts-3. Role mei:~/w/s3. Decision in force: D-12.35 (records/decisions/D-12/D-12.35.toml, amended).
Plants: handoff/STDIO-PERF-FOLLOWUPS-3.plants (results: handoff/STDIO-PERF-FOLLOWUPS-3-plants.txt).
Report: handoff/reports/STDIO-PERF-FOLLOWUPS-3.json. Earlier legs: handoff/STDIO-PERF-FOLLOWUPS-2.md,
handoff/STDIO-PERF-FOLLOWUPS.md.

## What this run fixed
CI red on 41606223f: cbench_startup/startup_instr_c 2241 > limit 2237 (keke, CI-STARTUP). Cause: every `exit` runs
`flush_all` under `with_list`, which the last leg had switched to the single-thread form. Because a cookie function
may create a thread while the lock is held, that form reads MUTEX-2's flag twice (take and release). Those two flag
checks cost more instructions than the one `lock cmpxchg` they replaced. Fix (dde67114f): `with_list`
(exit, fflush(NULL), fcloseall, __libc_freeres) is back on the atomic `lock_raw`/`unlock`, exactly the merge base's
code. `with_list_inner` (fopen's link, fclose's unlink, one flag read) and fclose's plain stream lock are unchanged,
so F-09's six LOCK instructions per fopen/fclose pair stay gone.

## Counts (mei; jobs counts-before, counts-after, counts-base, and counts-3 on cf1b376b2 (counts-2 failed: the gate rebuilt the shared target while it linked), Skylake-SP; startup rows, 3 counted runs each, 0% spread, instructions per process)
| tree | startup_instr_c | startup_instr_printf |
|---|---|---|
| merge base 70c0bf170 (job stdio-perf-followups-3-counts-base) | 2248 | 60051 |
| inherited head 41606223f (counts-before) | 2253 | 60059 |
| this head dde67114f (counts-after) | 2248 | 60053 |
startup_instr_c is back at the merge base (the CI excess on keke was +4 over its limit; this head removes 5).
ACCEPTED COST (D-12.35): startup_instr_printf +2 vs the merge base. stdout's first use calls `link` (stdio.rs, first-use
setup), whose list section takes the lock without atomics: about 2 more plain instructions for 2 fewer LOCK
instructions. The row stays well inside its limit, and CI passed it on the inherited head (6 more than this head).
On keke startup_instr_c is close to its limit on next for other branches too (another branch's CI on 12-09 measured 2259).

## Not to redo
The single-thread form on `with_list` is measured worse in instructions per process (above). Keep it atomic unless
the flag reads get cheaper. fopen/fclose pair counts: handoff/STDIO-PERF-FOLLOWUPS-2.md (unchanged code paths).

## Next step
Nothing remains for this story; land. Fix-forward still open from the last leg (optional): in fclose, read the flag
once for unlink and the stream-lock take (about 3 instructions per pair).
