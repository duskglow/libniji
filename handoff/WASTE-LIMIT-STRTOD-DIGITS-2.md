# WASTE-LIMIT-STRTOD-DIGITS-2 handoff

Branch: task/waste-limit-strtod-digits-2, the same content as task/waste-limit-strtod-digits (code head 65f16a5d9)
plus this note and its report. No code or data changed in this leg (coordinator: bookkeeping only).

What this leg settled: the inherited jobs `waste-limit-strtod-digits-base` and `-base2` (shiki) ended rc=1 by
design. They are baselines of origin/next 2072023, which still carries limit 51.1, and their only red line is run
row `strtod_digits`: 63.07 per unit over 51.1. That count is the evidence for the new limit, so the jobs are
SUPERSEDED, not defects. The proof on the head is `waste-limit-strtod-digits-counts` (shiki, rc=0): row
`strtod_digits` 63.07 against limit 63.07, all rows within their limits.

Recheck on current next: nothing has landed on next since 2072023, so the 63.07 release count still holds.

Decisions in force: as in handoff/WASTE-LIMIT-STRTOD-DIGITS.md (release products set bounds).

Open question (carried): release products cost 63.07 per digit against 51.07 on fast-profile products; unexplained,
not profiled. A performance story could profile it.

Next step: none; the branch lands.
