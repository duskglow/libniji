# GATE-HOST-QUIET handoff

Branch `task/gate-host-quiet`; the head is in handoff/reports/GATE-HOST-QUIET.json.

Delivered: `docs/plans/GATE-HOST-QUIET.md`, plus `ci_hold.patch` and `test_slots_ci_hold.sh` under
`docs/plans/GATE-HOST-QUIET/`. The patch is against liella-ops `vm/slots` f6ffb31 (md5 75600d30ecb7, the same as
shiki's `~/bin/slots`).

Decisions in force:
* Ruling #9613: a full hold.
* Coordinator note on #9619: liella-ops is read-only for story runs, so this run delivers a patch. The coordinator
  deploys it, records the infra change, runs the canary and owns the 10-train measurement.
* The switch is `~/slots/ci_hold`, set to `1` on mei only. Rollback: `echo 0 > ~/slots/ci_hold`.
* The hold is active while any `ci-gate*` line is queued or running. Exempt from it: `ci-`, `merge-`, `b4N-`,
  `baseline-`, `*-calib-` and class U.
* Dispatcher placement is unchanged. A rule that skips `ci_host` roles while a train gates is the next option if the
  measured waits call for it.

Evidence: job shiki `gate-host-quiet-slots-tests3` (rc 0) ran these checks:
* the patched script passes all 16 new checks;
* the unpatched script fails 4 of them (the plant);
* `test_slots_prio_reserve` (7 ok) and `test_slots_wide` (9 ok) give the same result before and after.

The first job, `gate-host-quiet-slots-tests`, hung in the BASE (unpatched) run of `test_slots_watch.sh` for more than
30 min, holding 12 cores, and was killed. Locally, `test_slots_watch` fails 8 checks identically before and after,
because this machine is below the 15 GB disk floor.

Not to redo: the patch and its tests. Next step: coordinator review, then the deploy steps in the plan doc.
