# SLICE-CONTRACT-CARRY: an accepted slice-contract ruling carries to the chain's continuations

Id: SLICE-CONTRACT-CARRY
Kind: code
Priority: 40
Size: S
Host: -
Model: opus
Effort: medium
BUDGET: 40 tool calls / 80k
Premise: backlog #271 (#8536 repeated #8492 on SL-HEADERS-UNSHIPPED-REST-3): the slice-contract check in `xtask/src/precheck.rs:33-35` goes red with RULING NEEDED whenever a SL-HEADERS-* branch changes the shared header generator. It has no memory of a ruling already accepted for the same chain. The cost is low: one story hit it since 11-26 (ops.db events, BACKLOG-G1-TRIAGE 12-10).

## The change

Let precheck read an accepted ruling record (for example a line in the chain's decision row, or a records/ entry naming the chain and the generator files). When a continuation changes the same generator files, the red becomes a NOTE; a newly changed file stays red. Test both cases. If no further continuations of the header slice series are planned, close the item as MOOT instead and say so.

**Deliverable:** a branch on next, the gate, plants.

**JOBS:** gate (direct tier), plants on new or changed code.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
