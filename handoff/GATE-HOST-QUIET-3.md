# GATE-HOST-QUIET-3 handoff (continues GATE-HOST-QUIET-2)

Branch `task/gate-host-quiet-3` (stacked on `task/gate-host-quiet-2`). The head is the hand-back line; the report
json's head is null because the report is in the head commit. Docs only.

## What this run found and did
* The inherited red, `verify: job gate-host-quiet-2-hbc-lint on keke rc=1`, was real and in this chain's own text.
  The job runs `~/bin/static-checks && cargo xtask clippy`. `static-checks` writes only to `target/static.log` in the
  role, so the job log was empty. That file (12:49:24, rc 1) and a fresh foreground run on the inherited head
  b3ed478af both say `static: old-name FAILED`: `docs/plans/GATE-HOST-QUIET.md:37` began a sentence with the
  capitalised former name in the ops checkout's name, and `xtask/src/oldname.rs` allows only the lower-case spelling.
  On the inherited head, clippy was clean (rc 0). The lint job never reached clippy because of the `&&`.
* Why GATE-HOST-QUIET-2 did not see it: its precheck (`gate-host-quiet-2-hbc-pre-b3ed478af-1`) was a partial run
  (`--only`, "not a hand-back precheck") without old-name. The hand-back check's own static then hit the cap, and
  the dispatcher reran it as the lint job, which went red. Its "static clean" was measured on 55cc8753a, before
  line 37 was written.
* Fix: 2dd7fee29 rewords that sentence. On the fixed head, `cargo xtask static` returns rc 0 on keke.

## Decisions in force
#9613 (full hold), #9619 (patch only; ops read-only), #9635 (coordinator deployed; ci_hold=1 on the CI gate host only;
infra change #5; the 10-train measurement is owe #364, the coordinator's).

## Open / not mine
* Flag #9728 (info): the briefs' premise cites `docs/plans/GATE-TREND-1209.md`, which is neither on next nor on this
  branch; the plan doc cites its tables at lines 5 and 84.
* The 10-train measurement (owe #364) and the N=2 cap or revert decision.

## Not to redo
The patch, its tests, the deploy verification and the old-name fix. Next step: none for a story run.
