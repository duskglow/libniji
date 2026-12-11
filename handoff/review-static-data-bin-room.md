# Hand-off: REVIEW-STATIC-DATA-BIN-ROOM (independent review, planning)

- Branch: task/review-static-data-bin-room. Review: plan/reviews/REVIEW-STATIC-DATA-BIN-ROOM.md. No code changes.
- Verdict: not a rabbit hole in its gain (measured: start-up bin 12,232 -> 11,768 of 12,288; threaded and single
  fork faults unchanged); a scope and landing problem. Recommendation: freeze the scope and land (merge next, re-gate,
  drop the spawn #498 test if its fix is not cheap); remaining #498 tests go into a new story from next.
- Premise challenge flagged as #11096: runs.impact holds measured gains (runs 2858, 2914); the tripwire drops
  them as superseded (#10281). Of the 3 reds, 1 is about the work: member 1 was a host fault (kanon refused user
  namespaces, #10672), member 2 was report-head mechanics (e002402f8 judged, tip 05065448a already fixed), member 3
  was the code review.
- Process items for the coordinator and the owner: scope-frozen continuations (generalise #9806); handback-check
  judges the branch tip for train-owned files; the tripwire reports "measured, not landed" separately; host-fault
  verify reds count as not-failure; no refresh when the remaining wall time cannot cover the leg.
- Not redone / not checked: bin size on current next was not re-measured (no build; -4 is 190 commits behind next).
  The member 4 cost (~$7.5) is the tripwire total minus runs 2858/2884/2914.
- Next step: the coordinator answers #11096 and decides on the RULING NEEDED lines of the hand-back. Member -4 is
  still running (leg 3); this review touched nothing of it.
