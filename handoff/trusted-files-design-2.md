# TRUSTED-FILES-DESIGN-2 handoff

Branch task/trusted-files-design-2. Adds records/decisions/D-X/D-X.253.toml (the trust-boundary decision).

Source draft: liella-ops origin/task/ids-issued-once-2, handoff/ids-issued-once-D-X.253-draft.toml (commit 17568ee).
Checked against docs/plans/TRUSTED-FILES-DESIGN.md sections 1 to 5, 7 and 8, and the landed D-X.254, D-X.281, D-X.284.

Changes from the draft:
* Dropped the draft's comment lines; `tests` now names five landed tests (trust_report, search_cache, exec_stack).
* The draft pointed to "differences rows" for the SONAME guard. No such row or test has landed (LOADER-CACHE-SONAME
  is not built), so the text says the row lands with that story.
* Labelled the rulings R2 to R6 and the "Accept r1 through r6" source; added the extension by D-X.254, D-X.281, D-X.284.
* Reworded the R6 clause: the verity half of the writers' test is skipped with a printed reason (the plan's default).

Not redone: nothing else. Next step: static run on the build host (cargo is absent on this host).
