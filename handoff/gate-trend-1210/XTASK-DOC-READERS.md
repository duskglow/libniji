# XTASK-DOC-READERS: a file read only by xtask modules selects those modules' tests, not the whole xtask suite

Id: XTASK-DOC-READERS
Kind: code
Priority: 85
Size: S
Host: -
Model: opus
Effort: high
BUDGET: 120 tool calls / 200k
Premise: GATE-TREND-1210 replayed the 120 story gates of 12-07..10 on next 611a2680a. In 22 of them no xtask/ file
changed, yet the full xtask suite (`cargo test -p xtask`, 10-25 min a gate; keke median 25.3) ran. The only reason was
a doc or data file whose readers the selection note names, and every reader is an xtask module. Examples:
docs/RELEASE-NOTES.md (reader xtask/src/oldname.rs), spec/tools/header_check.py (xtask/src/headers/slices/s12.rs),
spec/tools/table_keys.tsv (xtask/src/table_keys.rs), plan/headers-inventory.tsv (xtask/src/visibility.rs). Cost: 99
xtask step-min/day, at most 20.9 gate wall-min/day. records/ already selects only its reader tests (XTASK-RECORD-READERS,
ruling #9761). RULING NEEDED before code: this extends #9761 to "docs read by code" and data inputs; recommended yes,
on #9761's two conditions.

## The change
1. Where the selection says "docs read by code ... its readers: xtask (<module>)", select that module's unit tests
   (and any xtask test that reads the file, found by the same path-reader scan as #9761), never a hand-kept list. Do
   not select `cargo test -p xtask`. Do this only when every reader of the file is an xtask module. A file that a
   crate test or a product also reads keeps its current selection.
2. Plants both ways: a broken reader of such a file is caught; a NEW xtask test that reads the file is picked up by
   the scan.
3. Replay (`cargo xtask affected --list --files <f>`) before/after for the files above. Report the xtask step seconds
   on the next 5 gates this narrows, against the per-host medians above.

**Deliverable:** the selection change, plants, replays, a D-X row.
**JOBS:** gate, plants.
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
