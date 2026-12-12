# Handoff: next-keeper (NEXT-KEEPER-SHIFT-12120809, ended 12-12 ~12:25Z, COMPLETE)

Branch task/next-keeper-shift-12120809 (no code; this note and the report). origin/next at end: db2184932.
Role memory (current state, open items, recipes): /home/claude/w/.team/next-keeper/{STATE,KNOWLEDGE,log}.md, tools/.

## Done (do not redo)
- CI CONFLICT merges (charter step 4), each mechanical, direct gate on keke n3 rc 0, pushed to the story branch:
  - #81 LAYOUT-RUSTC-196-2: acd655fb6 (gate next-keeper-shift-12120809-lr196-gate), answer #87.
  - #79 THREAD-MODE-UNIFY-7: ad0fb13aa (gate next-keeper-shift-12120809-tmu7-gate), answer #88.
  - #84 BSS-BY-FIRST-USE-2: 680998099 (gate next-keeper-shift-12120809-bss2-gate), answer #89.
  All three merge cleanly with next db2184932. Requests #79/#81/#84 and claims #80/#82/#85 closed.
- #83 (fork-thread bounds red in trains 1271/1272) answered #90 and closed:
  - STRPTIME-INPUT-CURSOR-3: FORK_MT_PARENT_BOUND 6 of 4 is a load-dependent flake in
    crates/core/tests/oracle/page_faults.c (forkmt modes fork without waiting for the park thread to park). Idle 4 in
    600/600 runs; under load 6 in 13-20% of runs at any pad; all 6-runs had the thread starting after the first fork.
    Not the story's red: requeue as is. known-red #91, fix-story request #92 to the coordinator.
  - PERF-NUM-PARSE-CURSOR-5: FORK_MT_BOUND 8 of 7 (deterministic) = spawn::SHELL_USERS (.bss, read by
    after_fork_child) on a fresh page outside the fork cluster. BSS-BY-FIRST-USE-2 moves it into phase!{startup(fork)};
    next + PERF-NUM + BSS-BY-FIRST-USE-2 passes (forkmt 7, parent 4 at all six pads). PERF-NUM lands after it.

## Open (waiting on something named; in STATE.md)
- #91: close when the #92 fix lands. #77/#78: close when AIO-SUSPEND-SIGNAL-4 lands. #52: ld.so text order, no story yet.

## Next step
A new shift starts on new posts to next-keeper. Nothing is in flight: no jobs running, scratch worktrees removed.
