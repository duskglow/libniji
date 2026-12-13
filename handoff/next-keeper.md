# Handoff: next-keeper (NEXT-KEEPER-SHIFT-12120809, ended 12-12 ~12:25Z, COMPLETE)

Branch task/next-keeper-shift-12120809 (no code; this note and the report). origin/next at end: db2184932.
Role memory (current state, open items, recipes): ~/w/.team/next-keeper/{STATE,KNOWLEDGE,log}.md, tools/.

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

# next-keeper handoff (NEXT-KEEPER-SHIFT-12121234, 12-12 ~12:55Z)

Branch task/next-keeper-shift-12121234 (handoff only, no code). origin/next bc0da3e34.
Role memory (the real state): ~/w/.team/next-keeper/{STATE,KNOWLEDGE,log}.md.

## Done this shift
- #77 (the only open post to the keeper; aio_products known-red): still waiting. Its fix AIO-SUSPEND-SIGNAL-4 is
  running (keke n1 since 11:31Z), not landed. Kept open.
- Found: the three CI CONFLICT merges of the last shift (#87-#89: LAYOUT-RUSTC-196-2 acd655fb6, THREAD-MODE-UNIFY-7
  ad0fb13aa, BSS-BY-FIRST-USE-2 680998099) were never put back into CI. The keeper had closed requests #79/#81/#84
  itself, and ops/conflicts.py sweep() reads only open requests. Request #93 and flag #11712 to the coordinator to
  requeue them, plus STRPTIME-INPUT-CURSOR-3 and PERF-NUM-PARSE-CURSOR-5 per #90.
- Checked: all five held branches still merge onto bc0da3e34 in sequence (merge-tree train probe). No two branches
  pushed in the last 6 h share a hot file.

## Decisions in force
- The keeper answers CI CONFLICT requests and leaves them open. The sweep closes them (KNOWLEDGE.md).
- PERF-NUM-PARSE-CURSOR-5 lands after (or with) BSS-BY-FIRST-USE-2 (#90 item 2).

## Exact next step
- Watch for #93: `ops log <STORY> | grep queued_ci` for the five stories. If next moved first, re-run the merge-tree
  check. Close #93 once they are requeued.
- Close #77/#78 when AIO-SUSPEND-SIGNAL-4 lands. Close #91 when the #92 fix touches page_faults.c on next.
