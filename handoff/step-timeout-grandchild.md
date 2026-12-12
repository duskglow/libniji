# STEP-TIMEOUT-GRANDCHILD (handoff)

Branch `task/step-timeout-grandchild-2` (continues `task/step-timeout-grandchild`); head: see
`handoff/reports/STEP-TIMEOUT-GRANDCHILD-2.json`. Review CR-STEP-TIMEOUT-GRANDCHILD-R1 (2 blocking) is answered here.

## What the code does now (D-X.261)
- `clock::end_group(pgid)` = `end_group_in("/proc", pgid, KILLED)`: sends TERM to the group first, before any read
  (an empty group gets ESRCH), then KILL after 300 ms, sent again only until `kill(1)` reports it sent (no fork per
  poll for a D-state process). Returns once `/proc` shows no live member. 10 s after KILL it fails the run, naming
  the survivors or the read error. A group that cannot be read is never reported ended (review blocking 1).
- One group walk: `spectest::elapsed::group_members(proc, pgid) -> io::Result<Vec<Member{pid, state, live}>>`, used by
  `end_group_in` and by `group_tasks` (the clock's waits). The copy in clock.rs (`alive_in_group`) is gone (review
  blocking 2). Errors: listing `proc`, or reading a member's `stat`, with anything but ENOENT/ESRCH (process ended) is
  an `Err`. `group_tasks` still reads an unreadable group as "no threads" (the charge is then the wall time).
- Review note 1 (zombie leader): probed on mei: after `pthread_exit` from main, the leader's `/proc/<pid>/stat`
  shows `Z`, `Threads: 2`, with the other thread `S`. `live` is therefore true for a `Z` member while any thread in
  its `task/` directory is not `Z`/`X`.
- Review note 2 (pid reuse): the step test now records the step's pgid (from `/proc/$$/stat`) and checks
  `group_members(pgid)` for live members, not the grandchild's pid.
- Review note 3 (KILL churn): done as above.
- The step test's group also has four members that spin once TERM comes, so the group is ended while the CPUs are
  busy (load from inside the group, which does not change the limit charge: they sleep until TERM).

## Tests and plants
- `crates/spectest/src/elapsed.rs::a_group_is_read_with_each_members_liveness_and_an_unread_one_is_an_error`: a
  made-up proc tree (name with ") ", zombie, zombie leader with a live thread, other group, ended process, non-pid
  entry), a stat that is a directory (EISDIR -> Err), a missing root (-> Err), and this process in the real `/proc`.
- `xtask/src/plants/clock.rs::a_group_that_cannot_be_read_is_signalled_and_reported_not_ended`: an injected
  missing root; the `sleep` group must die by TERM (sent first), not by the later KILL, and the result is `Err`.
- Plants: `handoff/STEP-TIMEOUT-GRANDCHILD-2-plants.txt` (6: first TERM dropped, scan error as empty, stat error as
  ended, zombie leader as ended, KILL disabled, walk disabled).

## Cause of the original flake (still unknown)
- Not reproduced on the old code (first run: 0/200 single runs under 120 spinners, 0/40 module runs in the gate).
  Pid reuse in the old test is now ruled out by construction. If the cleanup ever leaves a process, the run fails
  naming it and the test prints its State/PPid/Threads/signal masks, stat and cgroup.

## Open
- Review note 4 (out of scope): on the process-group path (the gate's only one) a descendant that calls `setsid` or
  `setpgid` escapes the cleanup. A follow-up story: a child subreaper, or a delegated cgroup in `~/bin/gate`.

## Next step
- None if `step-timeout-grandchild-2-gate` and `step-timeout-grandchild-2-plants-2` (mei) are green on the head in the
  report.
