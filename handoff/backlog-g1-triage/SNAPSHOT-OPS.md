# SNAPSHOT-OPS: snapshot alerts follow the slot cadence and stay open until the tag exists; validate.py runs as a job

Id: SNAPSHOT-OPS
Kind: ops
Priority: 62
Size: M
Host: -
Model: opus
Effort: medium
BUDGET: 90 tool calls / 150k
Premise: backlog #62, #163, #9086 and #9091 (BACKLOG-G1-TRIAGE, 12-10). `ops/dispatcher.py:2140-2148` raises "publish it now" once, at a snapshot's hand-back, and nothing keeps it open until the GitHub tag exists (snapshot-2026-11-20.1 waited 3 h). `ops/yohane_landings.py:66` still says "Cut a snapshot", while state/SNAPSHOT-PROCEDURE.md:80-83 has two slots a day (include the fix in the next 04:00Z/16:00Z slot). The alerts at `ops/trend.py:211,237` say "find the cause" even when a cause is recorded (#9091). Snapshot agent time rose from 2.2 to 3.3 agent-h after validate.py, and nothing runs validate.py as a head-keyed job before the agent starts (#9086).

## The change

1. The publish alert stays open (re-notifying at the normal cadence) until the tag exists on GitHub (check with gh, cached); then it resolves itself.
2. The Yohane-fix alert says "include in the next slot (<time>)", and the slot reminder fires only when a fix is pending.
3. Trend alerts name the recorded cause and its fix when the alert row has one (a settable cause note per metric); otherwise they keep the current text.
4. Measure first for #9086: agent-h per snapshot for the last 6 snapshots. If validate.py's steps (tools/snapshot/validate.py) can run unattended as a head-keyed job, admit the snapshot agent on its verdict. Estimate the saving before building anything. If this changes the snapshot procedure, stop with a RULING NEEDED.

**Deliverable:** liella-ops commits with tests, plus the #9086 measurement and recommendation.

**JOBS:** none (Kind: ops: name the ops test command and its result).
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
