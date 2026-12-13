# STEP-TIMEOUT-GRANDCHILD (handoff)

Branch `task/step-timeout-grandchild-3` (continues `task/step-timeout-grandchild-2`); head: see
`handoff/reports/STEP-TIMEOUT-GRANDCHILD-3.json`. Review CR-STEP-TIMEOUT-GRANDCHILD-2-R2 (1 blocking, coordinator
ruling at the round cap) is answered here; its notes 1-5 were out of the ruled scope and are not addressed.

## What the code does now (D-X.261)
- `clock::end_group(pgid)` = `end_group_in("/proc", pgid, KILLED)`: sends TERM to the group first, before any read
  (an empty group gets ESRCH), then KILL after 300 ms, sent again only until `kill(1)` reports it sent. Returns once
  `/proc` shows no live member. 10 s after KILL it fails the run, naming the survivors or the read error. A group that
  cannot be read is never reported ended.
- One group walk: `spectest::elapsed::group_members(proc, pgid)`, used by `end_group_in` and by `group_tasks`.
- A failing run of the step test leaves nothing running (this run, review R2 blocking 1):
  - `step_spinners(n, turns)`: each spinner loops a counted `turns` times once TERM comes (1,000,000 in the step
    test, about 1.4 s of CPU on mei's dash), so one left behind ends by itself. A count, not a time limit.
  - `KillGroupOnPanic(pgidfile)`: on drop during a panic it KILLs the group named in the file, unless it sees the
    group empty (its number is then free for another group). Both phases of the step test hold one from before the
    step runs. `clock::signal_group` is `pub(super)` for it.
  - `a_failing_step_test_leaves_no_process_of_its_group`: TERMs a lone spinner and requires it to end by itself, then
    fails `check_step_group` on a step never ended (inside `catch_unwind`) and requires its group to end. 0.15 s.

## Tests and plants
- Plants: `handoff/STEP-TIMEOUT-GRANDCHILD-3-plants.txt` (4: the guard disabled, the turn budget removed, and -2's
  no-group-kill and no-group-walk, which make the real step test fail and show the guard ending its group).
  -2's other 4 plants (clock.rs/elapsed.rs code, unchanged here) are in `handoff/STEP-TIMEOUT-GRANDCHILD-2-plants.txt`.

## Cause of the original flake (still unknown)
- Not reproduced. If the cleanup ever leaves a process, the run fails naming it with its State/PPid/Threads/signal
  masks, stat and cgroup, and now ends the group as the test unwinds.

## Open (not done; not in the ruled scope)
- Review R2 notes: (1) `stop()` and `end_group_in` repeat one TERM/grace/KILL loop, and the Limit path TERMs twice;
  (2) `Member.state` is not in the "still alive" error; (3) `group_tasks` pays for liveness it drops; (4) on the
  read-failure path with the group gone, `kill(1)` ESRCH keeps `kill_sent` false and forks KILL every 20 ms for 10 s;
  (5) comment readability in `end_group_in`'s doc.
- Review R1 note 4: on the process-group path a descendant that calls `setsid`/`setpgid` escapes the cleanup.

## Next step
- None if `step-timeout-grandchild-3-gate` and `step-timeout-grandchild-3-plants` (mei) are green on the head in the
  report. A follow-up for note (1)+(4) (one escalation loop, ESRCH as "nothing to kill") is the cheapest next gain.

## STEP-TIMEOUT-GRANDCHILD-4 (no code change)
- Same code as -3 (head b666294e7 plus this note); only returned to CI. Branch task/step-timeout-grandchild-4.
- Jobs on the synced head (mei): step-timeout-grandchild-4-gate-2 green; step-timeout-grandchild-4-plants 4/4 CAUGHT.
- step-timeout-grandchild-4-gate failed once on xtask plants test every_build_of_a_run_gets_one_build_tag ("copy 2 is free"): not this story; my plants job ran on the same role at the same time. Passes alone 5/5 and in gate-2. Do not run gate and plants at once on one role.
- Next: none; land.
