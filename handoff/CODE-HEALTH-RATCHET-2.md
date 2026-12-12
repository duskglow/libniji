# CODE-HEALTH-RATCHET-2 handoff

Branch `task/code-health-ratchet-2` (continues `task/code-health-ratchet` d8165b162). Code head 493623954, the third
merge of origin/next (be930f5b2); this note and the report follow it. The spec and the record of the work are still
`handoff/CODE-HEALTH-RATCHET.md`. This run only resolved the CI merge conflicts, as the coordinator note asked.

## What this run did

next moved twice during the run, so origin/next was merged three times (merge commits, no rebase). Each conflict
came from two branches adding to the same table or doc entry, and both sides were kept every time:

1. b6263c55c (next 40740507d): `affected.rs` `XTASK_TOOLS` gets next's `waste` row and this branch's `health` row;
   `main.rs` `static_list` keeps `measure-sites` and `health-sites`; `precheck.rs` `check_names` keeps
   `waste-counts` and `health`.
2. 9f8780393 (next 949081c67): `static_list` keeps next's `safe-statics` and `health-sites`. The list now has 50
   entries.
3. 493623954 (next be930f5b2): the `precheck.rs` doc for step 4 (`train-owned`). It keeps next's wording (a changed
   view is a NOTE, and the dispatcher restores it) and this branch's `validation/code-health.tsv` in the file list.
   The code list (`train_owned_files`) merged without a conflict and still names the file.

XTASK-SPLIT had not landed, so no module moves were needed.

## Evidence (shiki, role sh4)

- 493623954: precheck GREEN (38 checks: static, clippy, msrv, `health ok: no gated signal worse than the merge base`).
  Gate `code-health-ratchet-2-gate3` and plants `code-health-ratchet-2-plants3` were started on this head; see the
  hand-back for their state.
- 9f8780393: gate `code-health-ratchet-2-gate2` `affected: ok`; plants `code-health-ratchet-2-plants2` 6 of 6 CAUGHT.
- b6263c55c: gate `code-health-ratchet-2-gate` `affected: ok`; plants `code-health-ratchet-2-plants` 6 of 6 CAUGHT.
- The plants are the inherited file `handoff/CODE-HEALTH-RATCHET-plants.txt`. Results are in
  `handoff/CODE-HEALTH-RATCHET-2-plants.txt`.

## Decisions in force / still owed

These are unchanged from `handoff/CODE-HEALTH-RATCHET.md`:

- Findings stay notes until D-X.233 (`ratchet::ENFORCED = false`).
- Ruling #10771: the liella-ops follow-up is owed in the ops window after landing (PRECHECK_NO_LINT += `health`;
  `validation/code-health.tsv` becomes train-owned and is regenerated).
- The switch to enforced comes 7 days or 20 landings after landing.

## Next step

Land through the train. next is busy in xtask's tables. If it conflicts again, merge next and keep both sides the same
way. Do not rebase.
