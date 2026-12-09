# HANDBACK-PENDING-TESTED (ops; change control #8152)

- Ops change: liella-ops branch `task/handback-pending-tested`, head 57976e2 (on main b4822e6).
  Paths: ops/handback.py (pending_only, new _NEUTRAL_PART, pending_labels), ops/dispatcher.py
  (_pending_jobs_gate rerun guard; handback_gate red message puts the reason first), tests/test_handback.py.
  Rollback: redeploy b4822e6's ops/handback.py and ops/dispatcher.py, then restart the dispatcher. No schema or
  settings change.
- Decisions in force (coordinator note on #9844): _PENDING_PART is unchanged. A "no tested-content record ...: not
  judged" note is neutral: the precheck prints it only for a jobs.tsv rc-0 row, and verify judges tested content. The
  "precheck: RED: jobs (...)" closing line is neutral too. A head gets one rerun per hand-back, and a second
  pending-only red after that rerun is red, with the reason "the jobs ended but the check still waits on <labels>".
- Premise (flag #9844, accepted): none of the 110 hbc reds since 12-01 was pending-only. 48 had head RED, 44 were red
  only on head RED (plus pending/neutral parts), and 42 of those (36 stories) differed from the role's head only in
  prose (handoff/ docs/ records/ results/ *.md); 2 could not be decided. 4 of those records turned 3 stories red at
  hand-back: exactly the three 12-09 ones. The fix belongs in PRECHECK-HEAD-PROSE (submitted).
- Not to redo: the classification of the three messages (tests pin them). Survey scripts: scratch q2.py and q3.py.
- Next step: the coordinator records `ops infra-change`, deploys 57976e2 and runs the canary.
