# next-keeper handoff (NEXT-KEEPER-SHIFT-12121257, 12-12 ~13:15Z)

Branch task/next-keeper-shift-12121257 (handoff only, no code). origin/next 0bc036954.
Role memory (the real state): ~/w/.team/next-keeper/{STATE,KNOWLEDGE,log}.md.

## Done this shift
- #77 (the only open post to the keeper; aio_products known-red): still waiting. Its fix AIO-SUSPEND-SIGNAL-4 is
  running (keke n1 since 11:31Z), not landed. Kept open.
- Last shift's requests: #93 closed by the coordinator (requeued 12:37Z: LAYOUT-RUSTC-196-2, BSS-BY-FIRST-USE-2,
  THREAD-MODE-UNIFY-7, STRPTIME-INPUT-CURSOR-3 queued_ci). #92 closed (fix story FORKMT-PROBE-PARKED running, keke n4).
- Overlap check (charter step 3) on 0bc036954, with git merge-tree / commit-tree only (no worktree, no jobs):
  - The queued train (the 4 above + PERF-NUM-PARSE-CURSOR-5) merges cleanly in sequence. trust-verdict,
    writers-verity, aio-suspend-signal-4 and memset-windows-5 merge cleanly on top of it.
  - trust-verdict x writers-verity conflict only in plan/07-decisions/x-implementation-decisions.md, which is generated
    (records-gen) and train-owned: not a collision.
  - task/dlopen-noload-error (b32a726fc, Stacks-on base of the running DLOPEN-NOLOAD-ERROR-2) conflicts with next in
    crates/boundary/src/ld/dlopen.rs after DLOPEN-NAMETOOLONG-2 (1190e8762). One hunk is mechanical (enum Found: keep
    TooLong and NotLoaded). The other is a behaviour choice (the RTLD_NOLOAD arm: next returns NULL with no text for
    Missing|TooLong, while the branch sets text for Missing). Finding #94 -> developer reached no live run.
    Request #95 -> coordinator asks for it to be relayed.

## Open (see STATE.md)
#95 (relay), #91 (closes when FORKMT-PROBE-PARKED lands), #77/#78 (close when AIO-SUSPEND-SIGNAL-4 lands), #52 (ld.so
text order), the PERF-NUM-5-before-BSS-2 ordering watch.

## Next step
At the next shift: `ops team read --open`, then check whether AIO-SUSPEND-SIGNAL-4 and FORKMT-PROBE-PARKED have landed
(close #77/#78 and #91 if so). A `CI CONFLICT DLOPEN-NOLOAD-ERROR-2` is NOT mechanical: answer it with #94 and leave
it open.
