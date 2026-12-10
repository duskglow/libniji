# TRIPWIRE-HONEST-GAINS: the tripwire and SYSTEMIC count only real gains, cost in dollars and distinct trains

Id: TRIPWIRE-HONEST-GAINS
Kind: ops
Priority: 76
Size: M
Host: -
Model: opus
Effort: medium
BUDGET: 90 tool calls / 150k
Premise: backlog #32, #204, #233, #9085 and the 11-29 frame-grouping note are still true on liella-ops main 1127979 (BACKLOG-G1-TRIAGE, 12-10). `ops/tripwire.py:79` `is_gain` counts any measured before != after as a gain, so a regression or a size cost counts (#9085: validation 10666 -> 12410 s showed as gain: yes). Nothing dedupes impact entries a run carries over from an earlier run. The thresholds (`tripwire.py:46`: 3 continuations, 8 agent-h, 3 reds, excused by any gain in 24 h) are not what owner ruling #8157 says: review at the 5th story, at $20 cumulative or at 8 session legs with no LANDED measured gain, and re-arm on a landed gain or after a review that decides to continue. `ops/systemic.py:59-71` counts story stems per signature, so one red train of 3+ members raises SYSTEMIC (#3080, train 976). The digest frame check (`ops/notify.py:115`) does not group a series (RELEASE-SNAPSHOT-1201A/B/C).

## The change

1. Impact entries get a direction. A gain is a measured change in the good direction for its kind (perf, faults, size: lower; accuracy, coverage: higher; `cost`: never). An entry whose direction is unknown is not a gain. Dedupe an entry carried forward from an earlier run of the same chain (same kind, what, before and after).
2. Implement #8157 as ruled: story count, cumulative `runs.cost_usd` ($20, settable) and legs, judged against landed measured gains only. Re-arm on a landed gain or after a review that decides to continue. Keep the existing 24 h growth guard and the rule of one review at a time.
3. SYSTEMIC counts distinct trains per signature (or distinct culprits, where attribution exists), not story stems.
4. The frame check groups chain members and numbered series (X-1201A/B/C) as one theme.
Each with a test that fails on the old code (ops suite). Dry-run the new rules on the live ops.db (read-only) and report which chains would have fired in the last 14 days and which did.

**Deliverable:** commit on a liella-ops task branch, the ops suite green, and the dry-run table in the hand-back.

**JOBS:** none (Kind: ops: name the ops test command and its result).
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
