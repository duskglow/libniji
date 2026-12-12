# Hand-off: REVIEW-XTASK-SPLIT (planning, no code)

Branch: task/review-xtask-split. Head: the commit that adds plan/reviews/REVIEW-XTASK-SPLIT.md and this note.

What it is: an independent review of chain XTASK-SPLIT (5 members, $19.09 for 4 ended runs, 10.8 agent-hours), triggered by the
rabbit-hole tripwire. The full findings are in plan/reviews/REVIEW-XTASK-SPLIT.md.

Verdict: the work is not a rabbit hole; the landing process does not converge. The split was sound by leg 1 and
reviewed sound at R1. About 30-50% of the spend is merge churn: next edits the five split files 11-15 times a day.
Recommendation: continue, with named changes. Land XTASK-SPLIT-5 under a freeze that also covers running trains.
If XTASK-SPLIT-5 goes red again for a merge reason, freeze the files and do no XTASK-SPLIT-6. Brief owe #509 now. A
freeze from approval, plus move by recipe, for later splits.

Done mid-run: flag #11048 (about 15:08Z). XTASK-SPLIT-5's head a90a19fef conflicts with next c2f4fa143 in
xtask/src/so.rs, because STATIC-ARCHIVE-NODEBUG-2 was already in a train when the 14:49Z hold was set and landed at 15:04:55Z.
The coordinator answered: XTASK-SPLIT-5 has been told to merge once more, and the hold-in-train gap is listed.

Open questions (for the owner or coordinator, in the hand-back): move by recipe plus a freeze at approval for hot-file moves;
#509 ungated from the split.

Do not redo: the cost table (ops.db runs 2833, 2889, 2920, 2934, 2985), the next churn counts (git log --first-parent
on the five files), the merge-tree check, the forward-cost scan (3 live branches touch a split file, all affected.rs).

Exact next step: none for this story. The coordinator and owner act on the report.
