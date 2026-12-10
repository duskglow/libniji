# RESERVE-IDS: ops reserve can release an unused id and issues A-series ids

Id: RESERVE-IDS
Kind: ops
Priority: 50
Size: S
Host: -
Model: opus
Effort: medium
BUDGET: 50 tool calls / 90k
Premise: backlog #9094 and #9112(b) (BACKLOG-G1-TRIAGE, 12-10): `ops reserve` knows only the COMPAT, SR, SAT and D-X series, and it cannot release a reservation. COMPAT-44 is reserved and unused (compat-flags.md ends at COMPAT-42), and A-series ids (cdiff rows) are taken by hand.

## The change

Add `ops reserve --release <id>`, allowed only for a reservation whose story has not used it (checked against next). Add an A series that reads the highest A-<n> from its source of truth on next. Tests for both. Release COMPAT-44 if it is still unused.

**Deliverable:** a liella-ops commit, the ops suite green.

**JOBS:** none (Kind: ops: name the ops test command and its result).
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
