# ROLE-JOB-GUARDS: story jobs never touch CI role paths, and CI priority comes from who submits the job, not its label

Id: ROLE-JOB-GUARDS
Kind: ops
Priority: 72
Size: S
Host: -
Model: opus
Effort: medium
BUDGET: 60 tool calls / 100k
Premise: backlog #131 is still true on liella-ops main 1127979 (BACKLOG-G1-TRIAGE, 12-10). (a) `vm/jobrun` has no check for a story job whose command names or enters a CI role path (ci-z, ci-z-rel, ci-instr, ci-instr-b, ci). On 11-22 CI-INSTR-REBUILDS bind-mounted its copy over ~/w/ci-instr and blocked the instr check. (b) `promo()` in `vm/slots:59` and the case at `:211` promote any label starting `ci-` to class P, so a story label like ci-instr-rebuilds-exp2 jumped the queue. (#139(b), grouped with this on 12-08, is done: sync_role.sh writes dirty=.)

## The change

1. jobrun refuses (rc 2, with a one-line reason) a job from a story role whose command text or cwd names a CI role path. CI's own submissions are unaffected. Add one line to developer-flow: CI role paths are off limits, also inside a namespace.
2. CI priority comes from the submitter (an explicit marker the CI service sets, such as SLOT_PRIO), not from the label text. A story label starting `ci-` is either refused or not promoted. Keep the merge-/b4N-/baseline-/calib promotion unchanged unless its submitters can be marked the same way.
Add tests in vm/test_jobrun.sh and vm/test_slots_*.sh that fail on the old scripts. Deploy per the infra-change procedure (`ops infra-change`, then a canary).

**Deliverable:** a liella-ops commit, the vm tests green, the infra change recorded.

**JOBS:** none (Kind: ops: name the ops test command and its result).
First line of the hand-back: COMPLETE:, INCOMPLETE: or DO NOT LAND:.
