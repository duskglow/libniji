# REVIEW-STRING-KERNELS-ZEN1-MID: handoff

Branch: task/review-string-kernels-zen1-mid (planning; no code). Head: named in the hand-back's branch/head line.
The report json leaves `head` null on purpose: a committed json cannot name its own commit (finding 1 of the review).

## What was done

- Review written: `plan/reviews/REVIEW-STRING-KERNELS-ZEN1-MID.md`.
- Early flag #9792 (info): -4 needs only sync + precheck of `a5a092a8e`, then land.

## Findings in force (details and evidence in the review)

- All 3 reds of the chain are hand-back mechanics; code green (-2-gate-3, -3-gate rc 0 on keke; plants all CAUGHT).
- Report-json head overrides the message head (liella-ops ops/dispatcher.py:694): stale head by construction.
- Precheck head check is sha-exact while its jobs check tolerates prose drift; train-owned check read the role's
  stale tree on leg 3's tip.
- Leg 1's final gate `string-kernels-zen1-mid-gate-4` (keke) ended rc 1 on `cargo xtask static` at 08:48 after the
  leg was red; never recorded; later gates green; cause unexplained.
- `a5a092a8e` merges cleanly into origin/next (merge-tree rc 0) as of 2026-12-09T16:30Z.

## Open questions (owner)

- Does the 05:51Z ruling ("residual gaps to parity wait until the design series is in") cover this chain's rows?
- leg 3's pending ruling: memset 129-256 AVX2 to parity at +2 per call on SSE2-level rows.

## Not to redo

- The chain's logs on keke (~/logs/string-kernels-zen1-mid*) were read; verdict table is in the review.

## Next step

Coordinator: narrow -4 to sync/precheck/land `a5a092a8e`; route the tooling findings (1-4) to an ops story.
