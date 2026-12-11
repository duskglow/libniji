# CODE-HEALTH-RATCHET-2 handoff

Branch `task/code-health-ratchet-2` (continues `task/code-health-ratchet` d8165b162). Code head b6263c55c, a merge of
origin/next 40740507d (this note, the plants results and the report follow it). The spec and the record of the work
are still `handoff/CODE-HEALTH-RATCHET.md`; this run only resolved the CI merge conflict, as the coordinator note asked.

## What this run did

- Merged origin/next (merge commit, no rebase). The three conflicts in xtask were two additions to the same table;
  both sides were kept:
  - `xtask/src/affected.rs` `XTASK_TOOLS`: next's `waste` row, then this branch's `health` row.
  - `xtask/src/main.rs` `static_list`: next's list (with `measure-sites`) plus `health-sites` at the end; 48 -> 49.
  - `xtask/src/precheck.rs` `check_names`: `waste-counts` and `health` both.
- XTASK-SPLIT had not landed; no module moves were needed.

## Evidence (shiki, role sh4, head b6263c55c)

- precheck GREEN (38 checks; static 37 checks, clippy, msrv, `health ok: no gated signal worse than the merge base`).
- gate `code-health-ratchet-2-gate`: direct tier, `affected: ok`.
- plants `code-health-ratchet-2-plants`: the inherited plants file again, 6 of 6 CAUGHT
  (`handoff/CODE-HEALTH-RATCHET-2-plants.txt`).

## Decisions in force / still owed

Unchanged from `handoff/CODE-HEALTH-RATCHET.md`: notes until D-X.233 (`ratchet::ENFORCED = false`); ruling #10771:
the liella-ops follow-up (PRECHECK_NO_LINT += `health`, `validation/code-health.tsv` train-owned and regenerated)
is owed in the ops window after landing; the switch to enforced 7 days or 20 landings after landing.

## Next step

Land through the train. If next moves the same tables again before then, keep both sides the same way.
