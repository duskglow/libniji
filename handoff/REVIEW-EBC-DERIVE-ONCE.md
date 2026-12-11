# Handoff: REVIEW-EBC-DERIVE-ONCE (planning, independent review)

- Branch: task/review-ebc-derive-once. Head: see the hand-back (one commit after ad645802e: the review and this note).
- Output: plan/reviews/REVIEW-EBC-DERIVE-ONCE.md. No code changes, no jobs (JOBS: none).

## Findings in force
- The "no measured gain" premise is false. strptime_iso went from 4179.1 to 1328.3 instr/call (glibc 475.6 and
  475.4). Before: keke:ebc-derive-once-base-counts. After: mei:ebc-derive-once-2-counts3. Both measure code on base
  1ff4cfa16, and the control rows are flat. The number never reached runs.impact. Flag #10995 (challenge).
- Verdict: continue with named changes. -5 runs merge-only, Size S, and adds a same-host counts job that restates
  the gain. memo-sites is frozen at the approved head. Its successor is clippy disallowed-types or a dylint
  (#475's family), not more lexer rules.
- Systemic items, for the ops batch and the coordinator: restate ancestor gains / verifier writes impact; brief
  generator idempotence; one-entry-per-line static_list() as an interim before XTASK-CHECK-REGISTRY; the
  test-locale skip under a mutant (#10821).

- Whole chain vs next (coordinator note 13:58Z): leg 1 was never code-reviewed (incremental bases). Read in
  review section 5: correct. The raw-item compile-time enforcement is not met (langinfo aliases; table/data
  routes); a follow-up story is recommended.

## Open questions (for the coordinator and owner)
- Adopt "compiler-resolved lint (clippy disallowed-types or dylint) before lexical scanner" for allow-list
  checks? One short spike decides whether disallowed-types covers memo-sites' once and static kinds.
- Should a false positive in a baselined scanner block a code review? Recommend a note, unless it hides a true
  positive.

## Not to redo
- The chain's evidence: counts logs keke:~/logs/ebc-derive-once-base-counts.log (line 366) and
  mei:~/logs/ebc-derive-once-2-counts3.log (lines 18247-18249).
- The sibling review on task/review-ebc-mode-types already covers the tripwire's counting of non-failure-red
  stories, and the review base for stacked continuations.

## Exact next step
The coordinator acts on section 4 of the review. No agent work is left on this branch.
