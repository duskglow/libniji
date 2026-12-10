# REVIEW-STATIC-MALLOC-INTERNAL (handoff)

Branch `task/review-static-malloc-internal`, based on next 762175bc6; head is the commit that adds this note.
Kind: planning; no code and no jobs (JOBS: none). Output: `plan/reviews/REVIEW-STATIC-MALLOC-INTERNAL.md`.

## Decisions in force (read, not changed)
#7583 (owner: internal allocations go through a replaced malloc, documented exceptions allowed), #9467 (coordinator:
static route cost accepted; the bound did not move), owner 12-09 05:51Z "ratchet unchanged".

## Findings in one line each
- Verdict: continue with a named change; -4 is the last run in this form. Stop rule: 0 on both start paths or stop.
- 2 of the 4 "measured gains" are repairs of the chain's own regressions; 1 real gain (opendir 0 -> 3 routed).
- -3 head: +2396 instructions on the dynamic empty main (#9956), unexplained (the code runs on the static path only);
  +2 on static start (leg 1, startup-pair) against about 1 instruction of headroom (next 2236 vs 2237 on keke).
- Process: start-up bounds found one per CI train; tripwire review runs alongside the continuation it reviews;
  runs.impact counts repairs as gains; affected selection missed s12_malloc_fails (unrouted).

## Open questions (for the owner)
- If -4 cannot reach 0: documented exception under #7583 for static programs, or a link-time design (RETHINK)?

## What not to redo
The premise check (agent-hours 2.5 + 2.85 + 3.35 = 8.7) and the red attribution are in the review; reread it rather
than the ops logs.

## Exact next step
Coordinator: pass recommendation items 1-3 to STATIC-MALLOC-INTERNAL-4 by `ops tell`; route the process items.
