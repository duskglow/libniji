# CONT-RECHECK-AND-REMOVE-HOLDS: continuation drafts flag carried numbers, and removing a continuation re-points held stories to its base

Id: CONT-RECHECK-AND-REMOVE-HOLDS
Kind: ops
Priority: 60
Size: S
Host: -
Model: opus
Effort: medium
BUDGET: 60 tool calls / 100k
Premise: backlog #34 and the rest of #143 (BACKLOG-G1-TRIAGE, 12-10). `tools/draft_continuation.py` copies bounds and counts from the parent brief with no to-recheck mark, so a continuation briefs stale numbers as facts. `remove` (`ops/store.py:346`) moves same-chain holds to the live head (12749fe), and since a82a490 (12-10) a hold on a story that closed with no later link auto-releases with an alert. But a story of ANOTHER family held on a removed continuation X-2 (11-22: LOCALEDEF-ARCHIVE on UTIL-12-2) is still released, instead of re-pointed to X, the Stacks-on base that can still land.

## The change

1. draft_continuation marks every number it carries from the parent brief (bounds, counts, line numbers) as `(to recheck on current next)`, and adds one line telling the agent to re-measure before relying on them.
2. `ops remove` of a continuation re-points every hold waiting on it (of any family) to its Stacks-on base when that base is open, with an event line, before the release-with-alert rule applies.
Tests that fail on the old code (ops suite).

**Deliverable:** a liella-ops commit, the ops suite green.

**JOBS:** none (Kind: ops: name the ops test command and its result).
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
