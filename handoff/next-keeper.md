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
