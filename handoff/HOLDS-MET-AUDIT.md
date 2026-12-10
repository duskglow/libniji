# HOLDS-MET-AUDIT: premise gone (no change made)

Branch: task/holds-met-audit (libniji worktree; this note and the report only). No liella-ops branch was pushed:
the premise check came out negative before any change.

## Premise (Backlog #35, 11-20, #6849)
LAYOUT-BYTE-BUDGETS-2 was held 11-14 with free text "after all three LAYOUT-WINDOW-BINS slices land ...;
coordinator unholds" and waited until 11-20 02:43. That was a free-text hold: nothing could read it.

## Evidence (read-only queries on ~/state/ops.db, 2026-12-10T02:1xZ; scripts in the scratch dir)
1. Machine-readable holds are acted on already, not just listed: `store.apply_landing_holds` runs every
   dispatcher cycle (ops/dispatcher.py, the "--until-landed (11-05)" call). It unholds or closes a story once
   its `hold_until` story lands, moves multi-story holds on (`hold_then = next:B,C:...`, which covers "all three
   slices"), and raises a normal alert (`hold-until:<id>`) when the awaited story was closed without landing or
   does not exist.
2. Held tonight: 21 stories. 20 have `hold_until`, and none of those conditions is met (each awaited story is
   still open). The one free-text hold, SL-HEADERS-2 ("PARKED with the header series (review #6838)"), names
   no story.
3. History since 11-20: 406 holds were placed with `--until-landed` and 130 with free text. The free-text ones
   are mostly CI's automatic holds (unassigned id, train collateral, ruling pending, which has its own
   auto-release in `apply_ruling_holds`). Free-text holds that named a story which landed while the hold
   stayed: only on 11-23 (train-952/953 collateral). The longest lag was SPEC-ABI-ADDITIONS-2, about 5 h; the
   rest were released 5 min to 2 h after. None after 11-24, which is 16 days.

Decision rule (set before the queries): the premise holds if some current hold has a met condition, or if
free-text holds naming a landed story happened again after 11-24. Neither did.

## Open question (recommendation, not done)
The remaining gap: a free-text hold that names a story is still not machine-checked. It would be cheaper to
stop it when the hold is placed than to audit it afterwards. `ops hold` without `--until-landed` could warn
when its reason contains an existing story id ("did you mean --until-landed X?"). I recommend this only if
free-text holds that name stories come back.

## Do not redo
The premise check (queries above). The `hold_until` path needs no audit list: it already acts.

## Next step
None.
