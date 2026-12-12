# CODE-HEALTH-RATCHET-4 handoff

Branch `task/code-health-ratchet-4`, which continues `task/code-health-ratchet-3` (2d7b37a05). The spec and the record of
the work are still `handoff/CODE-HEALTH-RATCHET.md`. Earlier legs are in `handoff/CODE-HEALTH-RATCHET-2.md` and `-3.md`.

## What this run did

The coordinator limited this leg to the merge conflict with XTASK-SPLIT-6, so it did nothing else:

- Step 0 on the inherited head 2d7b37a05 (mei, role s3): clippy rc 0, static rc 0.
- Merged origin/next (be930f5b2..., one merge commit, no rebase). Both conflicts were resolved on next's layout:
  - `xtask/src/affected.rs`: took next's version. The branch's single edit, the `("health", ...)` row of
    `XTASK_TOOLS`, now lives in `xtask/src/affected/classify.rs` after the `waste` row.
  - `xtask/src/main.rs`: took next's one-per-line sorted `static_list() -> Vec`. Added
    `("health-sites", |r| health::sites_check(r, &health_tools()))` between `harness-contain` and `hottext`. The branch's
    `health_gate` and the `health` row in the module doc merged cleanly.
- `git diff origin/next` on xtask now shows only the branch's own edits.
- tools/mergefix_xtask_main.py's UNEXPECTED SHAPE (owe #534) was not touched. main.rs was resolved by hand, as the
  note asked.

## Evidence (mei, role s3, merge head)

- clippy rc 0. static rc 0 (`health-sites` silent: no findings at the merged head). The xtask unit tests for health,
  static_list (`static_list_is_sorted_one_per_line`) and train_owned: 26 passed.
- precheck GREEN: 38 checks, including `health ok (2.2s): no gated signal worse than the merge base`.
- Gate `code-health-ratchet-4-gate` (direct tier) passed with rc 0. It ran on the merge head ea9043a25 and took 79.5 min.
  `affected --list` names the xtask files as "FULL: the train's" without escalating, so the train runs the full gate.
- Plants `code-health-ratchet-4-plants`: all 7 plants in `handoff/CODE-HEALTH-RATCHET-plants.txt` were CAUGHT. The
  results are in `handoff/CODE-HEALTH-RATCHET-4-plants.txt`.

## Still open (unchanged from -3, not in this leg's scope)

- Review notes 1-3 of CR-CODE-HEALTH-RATCHET-2-R1. See `handoff/CODE-HEALTH-RATCHET-3.md` "Still open".
- The liella-ops follow-up of ruling #10771 (health in PRECHECK_NO_LINT; validation/code-health.tsv train-owned) comes
  after landing.

## Decisions in force

Unchanged: findings stay notes until D-X.233 (`ratchet::ENFORCED = false`).

## Next step

Land through the train. If next conflicts again, merge it and put the branch's edits into next's layout. Do not rebase
and do not restore old layouts. Rows added to `static_list` go one per line, in sorted order.
