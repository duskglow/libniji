# PRECHECK-JOB-KIND-2: a baseline declares itself as its jobrun kind (ruling #10976, option B)

Branch `task/precheck-job-kind-2`, stacked on `task/precheck-job-kind` (0be031bc8). Code commit 8408e14e2, plants
db4c02288. Decision D-X.239 (updated for the ruling). Supersedes the "Baseline" bullet of `PRECHECK-JOB-KIND.md`.

## What is in force (`xtask/src/precheck.rs`, the jobs check)

- Label: still the opaque `JobLabel`; the plants rule reads only the `jobs.tsv` kind (unchanged from the parent).
- Baseline: only kind `baseline` (`~/bin/jobrun <label> baseline -- ...`, const `BASELINE_KIND`). `baseline_problem`
  reads its tested record: 40-hex `head`, a non-empty `merge_base` equal to it, tree `-clean`. All met: a NOTE
  (`a baseline on the merge base (<sha>, clean): its content not judged`). Otherwise red: `a baseline that did not
  run on the merge base (<why>): check the merge base out in a clean worktree, sync it with --base, rerun the job
  under a new label` (review note 2: a missing `merge_base` says "synced without --base").
- Every other kind is judged on its content, so a count/bench/check that tested the merge base is stale. Its stale
  line adds how a baseline declares itself (not for gate/plants, which must test the change).
- Story ids are out of the code comments (review note 4); D-X.239 holds them.

## Tests and plants

- `jobs_are_judged_by_their_recorded_kind_not_their_label` extended (no new file): a plants job with a
  `plants: copy` line passes (review note 3); a declared baseline passes as a NOTE; baselines that are dirty, on the
  branch head or without `merge_base` are red with their reason; a count on the merge base (an "after" job on the
  old tree) and a count labelled `-before` are stale; a gate on the merge base is stale without the hint.
- `handoff/PRECHECK-JOB-KIND-2-plants.txt`: 9 plants, one per behaviour (2 label rules, the inferred baseline that
  option A was, the plants rule's passing side, 3 tested-record conditions, both sides of the hint). Results are at
  the end of that file.

## Not done, and why

- Review note 5 (one `String` per `jobs.tsv` line in `jobs_rows`): left. A `Borrow<str>` impl would hand out the
  label's text, the opening `JobLabel` closes. Tooling only, jobs.tsv is small.
- Review note 6: `handoff/HANDBACK-INLOOP-CHECKS-plants.txt` plant `code-baseline-pre` targets code removed by the
  parent. Historical; do not rerun it.

## Must land together (coordinator note)

Held until HANDBACK-JOB-KIND (verifier `ops/handback.py` and dispatcher: drop `_BASELINE_LABEL`, same rule) and the
developer-flow rule (`-before` jobs run as kind `baseline`) merge in the ops window. Until then a `-before` count
run as kind `count` goes red at handback-check step c2. liella-ops is read-only here; nothing of that is in this branch.

## Next step

None once gate and plants are green: review, then land with HANDBACK-JOB-KIND.
