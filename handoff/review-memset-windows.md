# REVIEW-MEMSET-WINDOWS hand-off

Branch `task/review-memset-windows`. Review: `plan/reviews/REVIEW-MEMSET-WINDOWS.md`. No code changes, no jobs.

## Verdict
Not a rabbit hole. Continue with one named change. The code is done: gate and plants are green on task/memset-windows-4
(1224d881f), and the Ivy Bridge final-build A/B is done. Only the Skylake-SP final-build A/B is left: about 3 min on
mei, the only Skylake-SP host and the CI host. The kit is staged at mei:~/work/MEMSET-WINDOWS-4/kit, with run.sh one
level up.

## Decisions in force (not mine; quoted for the next reader)
- #10601: a bound moves only where it is not slower at any placement, hot or cold.
- #11537: no mei window during CI load; the Skylake-SP half runs in a window the coordinator arranges.
- Owe #464: the Skylake-SP A/B after the snapshots, due 12-14.

## Findings (details in the review)
- Tripwire numbers verified against ops.db runs 2849/2881/2888/3136: $11.74, 4.32 h, 6 legs.
- Run 2849 recorded measured probe-kernel gains: 0.92 and 0.76 worst placement. The tripwire dropped them as
  superseded, and runs 2-4 did not carry them forward.
- All 4 reds were mechanics or by-design stops: a train-owned view, verify-incomplete x2, and JOBS: none.
- Brief generator: `mark_numbers` in tools/draft_continuation.py is not idempotent. MEMSET-WINDOWS-5 has 4 markers per
  number.
- MEMSET-WINDOWS-3 was submitted by actor `dispatcher` after the chain was closed by design. I did not trace which
  code path did it.
- No `timing_class:` settings exist. A mei booking at priority 48 can wait indefinitely under BOOKING-PRIORITY-3.

## Open questions
- Does `Park: 1` (§7) cover waiting on a timing booking? If it does, MEMSET-WINDOWS-5 can park instead of idling.

## Not to redo
The chain history read: ops log for every member, briefs 1 and 5, all four reports, the -4 handoff, and the ops.db
runs and timing_bookings rows.

## Exact next step (coordinator/owner)
1. Rule on the recommendation: run the staged kit in an existing quiet mei window with no agent waiting, then admit
   MEMSET-WINDOWS-5 rescoped to read, gate and land.
2. Stop rule: close unlanded if the A/B fails, or if no window comes by 12-14.
