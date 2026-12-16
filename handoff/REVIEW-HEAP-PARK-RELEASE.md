# REVIEW-HEAP-PARK-RELEASE handoff (planning; no code)

Branch `task/review-heap-park-release`. The review is `plan/reviews/REVIEW-HEAP-PARK-RELEASE.md`.

## Verdict
Not a rabbit hole. The heap code converged in leg 5 (6cc2363dc); legs 6 to 8 were the fast-profile start-up fault
bound, a bounds-file merge conflict and an edit of a generated file. Challenge #13164 was flagged early, and the
coordinator agreed (not a rabbit hole; P2 lands per the owner ruling).

## Decisions in force
- Owner ruling 12-16 (#13159/#13160): P2 lands with DYN_TRUE_BOUND 48/45 (D-X.1004).
- #13155: the all-instructions thread churn excess goes to P3.

## Open questions (for the owner or coordinator)
- RULING: until LAYOUT-JITTER-PLAN lands, treat a fast-profile-only +1 start-up fault (release row unchanged, the
  story's own code cold) as recorded and routed, not as a story hold. This amends #4347.
- Re-measure the GUI shape and the burst shape on the final code head, release profile, against base and glibc.
  Record the result as runs.impact and put it in the release note. Otherwise this is the first item of P3 (owe #778).
- Owe #780 says "+1 start-up fault"; the measurement is fast only, release unchanged at 45.

## Evidence read
ops log of all 4 members; briefs -1 and -4 in full; report JSONs of -1 to -4 on their branches; handoff/heap.md on
task/heap-park-release-4; the diff of the branch against next (bench/budgets.tsv, D-3.33, hot_text_bounds.tsv,
release note); docs/plans/MEM-FOOTPRINT.md §2.3 and §3; docs/architecture.md (which profile ships). The measurements
were taken on mei (legs 3-8) and keke (legs 1-2).

## Not to redo
The premise check and the cost/gain table in the review.

## Next step
None for this story. The coordinator acts on the RULING NEEDED and INFORMATIONAL lines of the hand-back.
