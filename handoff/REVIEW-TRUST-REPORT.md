# REVIEW-TRUST-REPORT handoff

Branch: task/review-trust-report. Kind: planning (no code). The review is at plan/reviews/REVIEW-TRUST-REPORT.md.

What was done: an independent review of chain TRUST-REPORT (TRUST-REPORT to TRUST-REPORT-5) after the rabbit-hole
tripwire fired. Sources: GOALS.md, LOG.md tail, ops status/owes/digest, `ops log` for each member, the briefs of the
first and latest member, each member's handoff report, the runs table (read-only), ops/tripwire.py, design section 5
and R5, and TRUST-REPORT-5's trust_report.rs at a77077b11.

Verdict: continue with a named change. TRUST-REPORT-5 lands after its round-4 review, judged against a written threat
list and stake. Decision rule, set in advance: another blocker in the class "another user can name or link this
user's markers" means moving to a per-user 0700 marker directory, not another patch.

Findings in force:
- Tripwire numbers are right on cost. 1 of the 4 reds is the s03 flake. "No measured gain" is structural: the
  tripwire never counts correctness entries and drops superseded runs' entries.
- Residual in TRUST-REPORT-5 (needs protected_hardlinks=0 plus an outside removal of the victim's marker names): the
  hand-back gives the detail; the repo gives only the class.

Open questions (owner/coordinator): the stake and residual ruling; whether R5's "size bound and cleanup" is met by
boot-time clearing.

Not to redo: the premise arithmetic (section 1 of the review).

Next step: the coordinator reads the hand-back's RULING NEEDED lines before deciding round 4 of TRUST-REPORT-5.
