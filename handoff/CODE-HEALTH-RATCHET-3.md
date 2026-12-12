# CODE-HEALTH-RATCHET-3 handoff

Branch `task/code-health-ratchet-3` (continues `task/code-health-ratchet-2` d53dddd7f). The code head is e497e18cd. This
note and the report follow it. The spec and the record of the work are still `handoff/CODE-HEALTH-RATCHET.md`. The merge
history is in `handoff/CODE-HEALTH-RATCHET-2.md`.

## What this run did

This run fixes review CR-CODE-HEALTH-RATCHET-2-R1 blocking 1 and nothing else, as the coordinator note asked:

- `xtask/src/precheck.rs` `train_owned_source` has an arm for `validation/code-health.tsv`. The train-owned note now
  says to edit "the code it measures (`cargo xtask health --tsv <file>` renders it; the train regenerates it at each
  landing)". Before this, the note fell through to the records fallback.
- The doc comment says "the other three are rendered from code", and the module doc (step 4) says what the note names.
- `train_owned_view_change_is_a_note_with_the_restore_command` adds the file to its changed list. It asserts that file's
  restore command and its hint.
- New plant `health-tsv-source` (appended to `handoff/CODE-HEALTH-RATCHET-plants.txt`) removes the arm, and the test
  must fail.

## Evidence (shiki, role sh4, head e497e18cd)

- precheck GREEN: 38 checks, plus `health ok (3.0s)`.
- Gate `code-health-ratchet-3-gate` and plants `code-health-ratchet-3-plants` (7 plants: 6 inherited and the new one).
  The hand-back gives their results.

## Still open (not blocking; this run was limited to blocking 1)

- Review note 1: the note still says "the dispatcher restores it at hand-back" for `validation/code-health.tsv`. That
  is only true once the liella-ops follow-up of ruling #10771 lands (in the ops window after this lands).
- Review note 2: round-1 notes 1-9 (the story id in the module doc and in health/tests.rs, base tip vs merge base in
  `health --base`, the per-file allow fingerprint, the untested `ok.contains` path).
- Review note 3: precheck's `health` takes 3.0 s on shiki. `health-sites` inside `static` has no timing of its own;
  static as a whole takes 55.4 s.

## Decisions in force

Unchanged: findings stay notes until D-X.233 (`ratchet::ENFORCED = false`). The ops follow-up of ruling #10771 comes
after landing.

## Next step

Land through the train. If next conflicts again, merge it and keep both sides. Do not rebase.
