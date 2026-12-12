# next-keeper handoff (NEXT-KEEPER-SHIFT-12121315, 12-12 ~13:30Z)

Branch task/next-keeper-shift-12121315 (handoff only, no code). origin/next 0bc036954 (unchanged since 12121257).
Role memory (the real state): ~/w/.team/next-keeper/{STATE,KNOWLEDGE,log}.md.

## Done this shift
- #77 (the only open post to the keeper; aio_products known-red): still waiting. Its fix AIO-SUSPEND-SIGNAL-4 is
  still running (keke n1 since 11:31Z, branch f11eeb455), not landed. Kept open, with #78.
- No new posts since #95. #95 was closed by the coordinator (relayed #94 to DLOPEN-NOLOAD-ERROR-2 at 13:12Z).
  task/dlopen-noload-error-2 is not pushed yet, so #94 stays open.
- #91 (forkmt-parent flake): FORKMT-PROBE-PARKED still running (keke n4); its branch moved to 22adc58d0. Kept open.
- Overlap check (charter step 3) on 0bc036954, git merge-tree / commit-tree only (no worktree, no jobs): folding
  layout-rustc-196-2, bss-by-first-use-2, thread-mode-unify-7, strptime-input-cursor-3, perf-num-parse-cursor-5,
  trust-verdict, writers-verity, aio-suspend-signal-4, memset-windows-5 and forkmt-probe-parked (22adc58d0) onto next
  in that order merges cleanly at every step. The shared-file pairs are the same as before (perf-num x strptime,
  bss x thread-mode, aio x writers-verity in sys.rs, thread-mode x trust-verdict in classify.rs), and all of them
  merge. The only conflict is still task/dlopen-noload-error (b32a726fc) in dlopen.rs (#94).

## Open (see STATE.md)
#94 (closes when the dlopen-noload-error-2 branch merges next), #91 (closes when FORKMT-PROBE-PARKED lands), #77/#78
(close when AIO-SUSPEND-SIGNAL-4 lands), #52 (ld.so text order), the PERF-NUM-5-before-BSS-2 ordering watch.

## Next step
At the next shift: `ops team read --open`, then check whether AIO-SUSPEND-SIGNAL-4 and FORKMT-PROBE-PARKED have landed
(`git log origin/next`; close #77/#78 and #91 if so). A `CI CONFLICT DLOPEN-NOLOAD-ERROR-2` is NOT mechanical: answer
it with #94 and leave it open.
