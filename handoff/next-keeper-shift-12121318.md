# next-keeper handoff (NEXT-KEEPER-SHIFT-12121318, 12-12 ~13:25Z)

Branch task/next-keeper-shift-12121318 (handoff only, no code). origin/next 0bc036954 (unchanged since 12121257).
Role memory (the real state): ~/w/.team/next-keeper/{STATE,KNOWLEDGE,log}.md.

## Done this shift
- #94 CLOSED. task/dlopen-noload-error-2 is now pushed at 34c6cd230 and contains a merge of origin/next (d5ff935be,
  which includes 1190e8762 DLOPEN-NAMETOOLONG-2). `git merge-tree` against next 0bc036954 is clean, so the dlopen.rs
  conflict is gone. DLOPEN-NOLOAD-ERROR-2 is still running on shiki sh3.
- #77 (the only open post to the keeper; aio_products known-red): still waiting. AIO-SUSPEND-SIGNAL-4 is still running
  (keke n1, f11eeb455), not landed. Kept open, with #78.
- #91 (forkmt-parent flake): FORKMT-PROBE-PARKED is still running (keke n4, 22adc58d0, final gate). Kept open.
- Overlap check (charter step 3) on 0bc036954, git merge-tree / commit-tree only (no worktree, no jobs). Folding
  layout-rustc-196-2, bss-by-first-use-2, thread-mode-unify-7, strptime-input-cursor-3, perf-num-parse-cursor-5,
  trust-verdict, writers-verity, aio-suspend-signal-4, memset-windows-5, forkmt-probe-parked and
  dlopen-noload-error-2 (34c6cd230) onto next in that order merges cleanly at every step. The dlopen branch shares no
  file with any of the others.

## Open (see STATE.md)
#91 (closes when FORKMT-PROBE-PARKED lands), #77/#78 (close when AIO-SUSPEND-SIGNAL-4 lands), #52 (ld.so text order),
and the watch on PERF-NUM-5 landing before BSS-2.

## Next step
At the next shift: `ops team read --open`, then check whether AIO-SUSPEND-SIGNAL-4 and FORKMT-PROBE-PARKED have landed
(`git log origin/next`; close #77/#78 and #91 if so). A `CI CONFLICT DLOPEN-NOLOAD-ERROR-2` arriving now is a new
conflict (next moved), so investigate it fresh.
