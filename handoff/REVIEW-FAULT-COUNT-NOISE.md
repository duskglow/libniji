# REVIEW-FAULT-COUNT-NOISE: handoff

Branch task/review-fault-count-noise. Head: see handoff/reports/REVIEW-FAULT-COUNT-NOISE.json. Planning only: no
code, no jobs (JOBS: none).

## What was done
- Independent review of the chain FAULT-COUNT-NOISE (-1 .. -5): plan/reviews/REVIEW-FAULT-COUNT-NOISE.md.
- Early flag #12185 (info) sent to the coordinator at ~02:35Z while FAULT-COUNT-NOISE-5 was running.

## Findings in short
- The premise has been false since leg 1. Train 1283 was the only fault-count noise event in the gate logs on
  mei, keke and shiki (leg 1's history table). WRITERS-VERITY-4 (28951a2d7) fixed it on next at 17:41Z, 12 min
  before the chain was submitted on base e7228f225, which does not have it. Trains 1271/1272 were the forkmt park
  race (FORKMT-PROBE-PARKED).
- Cost $19.27 for 4 ended legs, 4 reds, and 1 CI train (1294) that the chain caused. No landed measured gain. The
  measured entries are plants, or repairs of the chain's own regressions.
- Note #12174 to leg 5 asks for the fault_count.h product-cache key. Leg 4 already added it (3503f23eb). After the
  merge with next it may also belong in next's probe list in xtask/src/so_cache.rs.
- Processes: continuation briefs copy the premise unchanged; "conflicts with next" is only a NOTE; a refusal red
  on verified work starts a full leg; the fault probe is also a layout input; the per-gate cost of pinning is not
  measured.

## Decisions in force
- None taken: the reviewer recommends, the coordinator and the owner act.

## Open questions (the owner's)
- The chain's verdict: leg 5 as the last leg with a stop rule (recommended).
- Measure the pinning's gate cost before landing (recommended).
- The three process changes (see the review).

## Exact next step
- Coordinator: read the review and route the RULING NEEDED lines. Nothing more for this story.
