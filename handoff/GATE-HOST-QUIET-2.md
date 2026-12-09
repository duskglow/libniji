# GATE-HOST-QUIET-2 handoff (continues GATE-HOST-QUIET)

Branch `task/gate-host-quiet-2`. The head is the hand-back line (the report json's head is null because the report is
in the head commit). Docs only: `docs/plans/GATE-HOST-QUIET.md` now records the deploy status, the install-by-rename
lesson and the canary.

## What this run found and did
* The inherited red (handback-check on 55cc8753a, clippy) was not a lint. Static and clippy are clean on keke
  (`cargo xtask static` rc 0, `cargo xtask clippy` rc 0; the MSRV warning has been on next since 11-30).
  The cause: `cargo` on build hosts runs through `~/bin/slots`, and the coordinator's slots deploy (bc4313b, 08:03)
  overwrote the script in place while the hand-back clippy's slots was running. Bash then read the new file from its
  old byte offset: old line 392 `fi` ends at byte 28414, and from there the new file reaches `pkill -P "$wpid"` at
  line 396, exactly the `line 396: wpid: unbound variable` that ended the clippy log, so the rc was non-zero.
  The fix belongs to ops: install with `tools/deploy_vm.sh` (temp name + mv). shiki's slots now has a different
  inode, mtime 08:11:58.
* Verified the deploy: job keke `gate-host-quiet-2-slots-deployed` checks that patch(f6ffb31) == bc4313b == the hosts'
  `~/bin/slots` (md5 c019e1d27a93, same on shiki, keke and mei), that the deployed script passes 16/16, that the base
  fails 4 (plant), that prio_reserve and wide are unchanged, and that the ops test copy is the same as the branch copy.
* Canary, from mei's `~/CLAIMS`: two CI gates since the deploy. During the gates no non-CI job started. Gate 1 held
  3 story jobs (regex-enomem-canary) for 3.4-3.6 min each, 10.6 story-min. Gate 2 had nothing to hold.

## Decisions in force
#9613 (full hold), #9619 (patch only; ops read-only), #9635 (coordinator deployed; ci_hold=1 on mei only;
infra change #5; the 10-train measurement is owe #364, the coordinator's).

## Open / not mine
* The 10-train measurement (owe #364), and the N=2 cap or revert decision by the rule in the plan doc.
* regex-enomem-canary-gate failed in 0.25 s on mei right after its hold ended (`no .changed list`, a role sync state).
  Nothing shows that the hold caused it. Worth a look only if it repeats after a hold.

## Not to redo
The patch, its tests and the deploy verification. Next step: none for a story run; the coordinator's owe #364.
