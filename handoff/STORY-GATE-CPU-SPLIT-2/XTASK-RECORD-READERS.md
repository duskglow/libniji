# XTASK-RECORD-READERS: on a records/-only change, run the xtask tests that read records/, not the whole suite

Kind: code (tooling, selection). Size: M. Proposed by STORY-GATE-CPU-SPLIT-2; ruling #9761 accepted (14:08Z) with
the two conditions below, which are part of the spec.
Premise: 12-08..09 story gates: 19 of 55 non-FULL gates selected the whole xtask suite only for a `records/` or
view-input file ("the xtask unit tests and `cargo xtask static`: records, records-gen, register, compat-ids, trace,
layout"); that step ran median 1071 s (keke 4-CPU runs 1072-2036 s), 349 step-min in two days, and outlasted the
products build in 22 of 25 record-only gates (handoff/STORY-GATE-CPU-SPLIT-2.md). The train stays the FULL gate.

## The change
1. In xtask/src/affected.rs, when every changed file is a record or view input (and nothing else selects the xtask
   tests), select instead of `cargo test -p xtask`: the unit tests of the reader modules the note names, plus every
   xtask test (unit or integration) that reads `records/`, plus `cargo xtask static` as today.
2. **Condition 1 (ruling):** the set of tests that read `records/` comes from a path-reader scan run at selection
   time (extend the existing `path_readers` / `readers_of` rule), never from a hand-kept list, so a new reader is
   selected the day it is added. State what the scan reads and what it cannot see (a reader through a helper in
   another file), and how that case is covered (the helper's callers count as readers, or the module is kept whole).
3. **Condition 2 (ruling):** plants prove it both ways, through `cargo xtask plants`: (a) a records/ change that
   breaks a reader in the set is caught by the narrowed selection; (b) a NEW test that reads records/ (added in
   the plant) is selected by the scan. One plant per reader module at least.
4. Selection notes keep saying why each test was chosen; `--list` shows the narrowed set.

## Proof
Direct gate green; plants (both directions) caught; before/after of the selected xtask tests for 3 of the 19
record-only gates (replay their changed-file lists with `cargo xtask affected --list`). After landing, report the
minutes saved on the next 10 record-only gates (ruling #9761 asks for it): xtask step seconds before (this record's
median per host) and after.
