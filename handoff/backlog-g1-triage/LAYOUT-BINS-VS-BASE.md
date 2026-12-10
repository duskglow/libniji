# LAYOUT-BINS-VS-BASE: a red data-bin verdict names the objects new or grown against next

Id: LAYOUT-BINS-VS-BASE
Kind: code
Priority: 55
Size: M
Host: -
Model: opus
Effort: medium
BUDGET: 90 tool calls / 150k
Premise: backlog #75 (#6992) is still true on next 611a2680a (BACKLOG-G1-TRIAGE, 12-10). `xtask/src/binbudget.rs` diffs text bins against a base plan (`NIJI_LAYOUT_BASE_BINS`; `fmt_grown` at :196), but `data_verdict` (:395) takes no base. A data-bin red (rodata1, data1, .got, RELRO, .data, .bss) therefore names its largest members but not what grew. CI exports only the text base file.

## The change

1. Write the start-up data objects per bin to a base file beside layout-bins.tsv, with stable keys, as the text plan has.
2. data_verdict takes an optional base (from a second env var, or from one combined file) and names the new or grown objects, largest growth first, as fmt_grown does.
3. CI (liella-ops ops/ci.py) exports the second base file for trains. That half is an ops change: agree it with the coordinator.
Unit tests on synthetic plans, plants on the diff, and one real red reproduced from a recorded link map if one exists.

**Deliverable:** a branch on next, the gate, plants; the ops half as a note or as a separate ops commit.

**JOBS:** gate (direct tier), plants on new or changed code.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
