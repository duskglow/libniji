# Handoff: REVIEW-LAYOUT-DYN-TRACE (planning, review only)

Branch: task/review-layout-dyn-trace. Review commit b3a8304a2; the head adds this record.
Output: plan/reviews/REVIEW-LAYOUT-DYN-TRACE.md. No code changes, no jobs run (JOBS: none).

## Verdict
The chain is not a rabbit hole. LAYOUT-DYN-TRACE-4 (b6eaac3ce, mei) is the approved change merged with next: direct
gate green, plants 2/2. It should be verified and landed. No further work on this chain.

## Findings for the coordinator and owner
- Tripwire "no measured gain" is false. Runs 2873 and 2892 store measured fault gains (empty dynamic main 50->48,
  ls /usr 114->109, net -27 faults over 23 rows). ops/tripwire.py's superseded rule drops them because the last
  member was merge-only and did not re-measure. Recommended fix: don't mark members superseded when the continuation
  was caused by a CI CONFLICT.
- The -4 brief's "## Why it keeps going red" was pasted from the XTASK-SPLIT/EBC chains and names the wrong files.
  The real conflict was tools/hottext/trace_gdb.py.
- tools/draft_continuation.py tag() is not idempotent, so "(to recheck on current next)" grows by one copy per
  generation (x3 in -4).
- Red 1 came from handing back with jobs queued behind 9 others on keke.
- so.rs libc.so.6 link pipeline hotspot: run 3's shared prepare/check function is the systemic fix.
- Owes #478/#481/#489: one post-landing layout measurement can settle all three.
- Gate bounds at 0% headroom (fork child faults 715/715, short programs 345/345, openat 5/5).

## Not to redo
Cost/hour figures were checked against ops.db runs and run_legs (read-only), and gains against runs.impact. Each
member's report was read on its branch.

## Next step
The coordinator acts on the RULING NEEDED lines in the hand-back.
