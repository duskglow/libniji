# PRECHECK-JOB-KIND: precheck judges a job by its recorded kind, never by its label

Branch `task/precheck-job-kind`, code commit a39f90f90 (on next be930f5b2). Decision D-X.239.

## What was there (the label-text tests in `xtask/src/precheck.rs`, all removed)

1. The plants rule: the current story id was stripped from the label (lower case), and any `plants` left in the
   rest made it a plants job (`kind == "plants" || rest.contains("plants")`). This made the 12-11 #10731 red: a
   continuation naming its parent's gate `plants-timeout-pressure-gate3` was judged a plants job.
2. The baseline rule `is_baseline_label` (a copy of the dispatcher's `_BASELINE_LABEL`, `before|base|baseline|pre`
   as a word): such a label skipped the tested-content check. It also exempted every `<story>-hbc-pre-<sha>` job.

The `host:label` split of a `--jobs` item stays. It is the JOBS: list's syntax (which host ran the job), and it
does not read any meaning from the label.

## What is in force

- `JobLabel`, an opaque type in a private module with no text methods (only `Display`, ordering and `file_in`). New
  code cannot read meaning from a label without going through `to_string()`, which a reviewer can see.
- Plants rule: `kind == "plants"` (jobs.tsv column 2) and no `plants: copy` line in the log: red.
- (Superseded by ruling #10976, see `PRECHECK-JOB-KIND-2.md`: only kind `baseline` is exempt.) Baseline, told by the job's tested record (`~/logs/.tested/<label>`, the role's `.synced` copied when the job
  started): `head` is 40-hex and equals `merge_base`, `tree` ends `-clean`, and the kind is neither `gate` nor
  `plants`. Such a job gets a NOTE (`a baseline, its content not judged`) and no content check. A gate or plants
  job on the merge base is judged as before and is stale. jobs.tsv needed no new column: the tested record already
  holds what the baseline judgement needs, and jobrun writes it.

## Tests and plants

- `jobs_are_judged_by_their_recorded_kind_not_their_label` (new, a temporary role and logs): the parent-gate
  continuation passes as a gate; a `check` job with `plants` in its label passes; a `plants` job without the tool
  is red; a count on the merge base (clean) is a baseline; a count named `-before` on a branch head, a count on the
  merge base from a dirty tree, and a gate on the merge base are stale.
- `handoff/PRECHECK-JOB-KIND-plants.txt`: 6 plants. Two put a label rule back (`plants`, `before`), the others break
  the kind and tested-record rules.
- The old plant `code-baseline-pre` in `handoff/HANDBACK-INLOOP-CHECKS-plants.txt` points at the removed helper and
  is historical. Do not rerun it.

## Open (not mine: liella-ops is read-only here)

- The dispatcher and `ops handback-check` still use `_BASELINE_LABEL` (`ops/dispatcher.py` around line 1051, used
  near 3455; `ops/handback.py` around 248). So precheck and the verifier now disagree in two cases. A baseline whose
  label lacks the words gets a precheck NOTE but a verifier red. A job whose label has the words but which tested a
  branch head gets a precheck red but a verifier pass. Recommended: give the verifier the same tested-record rule.

## Next step

None for this story once gate and plants are green: review and land.
