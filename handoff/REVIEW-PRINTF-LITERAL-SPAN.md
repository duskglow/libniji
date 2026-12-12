# REVIEW-PRINTF-LITERAL-SPAN handoff

Branch `task/review-printf-literal-span`; head: the commit that adds this file. Planning review, no code.
The review: plan/reviews/REVIEW-PRINTF-LITERAL-SPAN.md.

## Findings in force

- The tripwire premise "no measured gain in runs.impact" is false: run 3277 (PRINTF-LITERAL-SPAN-4) records
  measured release gains (20770 -> 2605, 641 -> 611). `tripwire.chains()` drops them because PRINTF-PLAN-ONCE
  (another chain) is stacked on -4 and the superseded rule does not compare chain stems. Flag #12039.
- The chain met its main bar (<= 1 instr per literal byte) in -2 leg 2. The later cost went to a residual chase
  (+27, +5 on the fast profile, +8 on release) and to process (branch aging, purity fold, reruns).
- #12030 was accepted before this review finished (coordinator note 23:27Z); the review agrees, and the coordinator
  asked it to assess PRINTF-PLAN-ONCE instead. Finding: as written, neither of its mechanisms targets the measured
  short-row residual. snprintf has no plan cache, `"%d"` goes through render_lone, and no measured shape reaches 0.
  Rescope it as measure-first.

## Open questions (for the coordinator / owner)

- PRINTF-PLAN-ONCE rescoped as measure-first: `find_u8`'s short-input cost, or D-12.21's cache extended, or stop.
- Which standing rule governs trades: CLAUDE.md "no measured row slower" or thread_common principle 4 "no real
  workload gets slower overall".
- Whether story job evidence stays valid when the head differs from the tested content only outside the affected
  set.

## Not to redo

The cost split per leg (run_legs) and the tripwire check are in the review. Both were read from the ops database
in read-only mode.

## Exact next step

None for this story. The coordinator acts on the review.
