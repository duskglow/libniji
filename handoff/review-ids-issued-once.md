# Handoff: REVIEW-IDS-ISSUED-ONCE

- Branch: task/review-ids-issued-once (libniji). It adds only `plan/reviews/REVIEW-IDS-ISSUED-ONCE.md`, plus this
  note and the report JSON. No code.
- Verdict: not a rabbit hole. Continue with one named change: before IDS-ISSUED-ONCE-3 is unheld, make `.issued` a
  projection of the reservation table for the owner's whole continuation chain, written on every sync_role.sh and
  by `ops reserve`.
- Why: the -3 writer matches the story exactly, and sync_role.sh (-4) clears `.issued` for a new owner. So a
  continuation X-2 is refused X's number, though holder_problem (CI) accepts it. Flagged as #12815.
- Decisions in force: none made here. The rulings are in the review and in the hand-back.
- Do not redo: the chain history was read in full (ops log of all 5 members, briefs, reports on the branches, review
  files R1, R2 and R3, the runs table). The numbers are in the review's members table.
- Next step (coordinator):
  1. Admit -5 (merge only).
  2. Decide whether the `.issued` projection rides -5 or goes in its own small ops leg.
  3. Unhold -3 after it is deployed.
  4. Close the chain when -3 lands.
