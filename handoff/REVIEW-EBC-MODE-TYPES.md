# REVIEW-EBC-MODE-TYPES: handoff

Branch `task/review-ebc-mode-types` (from next 949081c67). One file of substance:
`plan/reviews/REVIEW-EBC-MODE-TYPES.md`. No code, no jobs (`JOBS: none`).

## Verdict

Not a rabbit hole. Continue with named changes. The chain converged (R3 APPROVE); what remains is a merge with
next for a conflict other stories caused.

## Findings in force

- Premise false: leg 1 (run 2823) has 5 measured perf gains in runs.impact (locked ops 4 -> 0 and 21 -> 0;
  256 KiB pair 125.0 -> 103.5 ns, glibc 72.9). The tripwire drops them by #10281 (stacked-on member), but leg 1's
  commits are ancestors of task/ebc-mode-types-4 and land with it.
- The trigger "5 stories" counts EBC-MODE-TYPES-5, a merge-only story for a CI CONFLICT (a red the tripwire
  itself does not count as a failure). $19.76 < $20 and 4 legs < 8.
- Leg 1's +905/-234 (heap large path under Alone, Alloc token, mode primitive) was never code-reviewed: every
  review diffed against the parent branch (ops/code_review.py `_base`), and leg 1 went red before review.
- -2 grew scope because the template's step 2 ("do the handoff's next steps") overrode the coordinator note
  ("only red is mechanical"); -5 has the same contradiction.
- Enforcement is a token-matching lint with open holes (alias import, spacing variants); proposal: compile
  `Alone::assume` out of the library build (feature-resolution behaviour not checked).
- Unrouted: #10559 (realloc growth about 190x slower than the reference), the remaining 1.42x gap on large pairs,
  and the `Alloc<'_>` token on TryVec/TryBox (#10561).

## Flags

- #10874 (challenge): premise false (1a, 1b), raised at the start of the run.

## Exact next step

Coordinator and owner: decide the RULING NEEDED items in the hand-back; release EBC-MODE-TYPES-5 merge-only with
the changes in section 4 of the review.
