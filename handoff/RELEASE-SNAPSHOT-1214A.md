# RELEASE-SNAPSHOT-1214A: snapshot 2026-12-14.1 of 40f3a29e1 (lazy binding, libniji#36): handoff after shift 1

Branch `task/release-snapshot-1214a`. Snapshot head `40f3a29e12eeef13c1ac7c2665db30eb6493e041` (origin/next at start;
has DL-LAZY-UNRESOLVED-2). Serial **2026-12-14.1**, previous 2026-12-13.1 (`~/w/.scratch/RELEASE-SNAPSHOT-1213B/st131`).
State `~/w/.scratch/RELEASE-SNAPSHOT-1214A/st141`; scripts in that scratch dir (status.sh, vmid.sh, waitsteps.sh,
waitstep1.sh, start.sh, layout6.py, libsha.sh, aside_step.py; 1213B's, adapted). Role memory:
~/w/.team/release-engineer/STATE.md (step-by-step results).

## Running
Driver started 10:58Z (`run-1.log`), alive at 12:36Z: 29 pass, 20 running (plants, hc, g14b, g14bstock, cdiff, ...).
Role class shiki ~/w/sh3 (jobs 1): gate and heapnode follow plants. Do not restart the driver while it is alive.

## Done (details in STATE.md)
- Kits mei/keke `~/work/snap-20261214.1`, shiki `~/work/snap-20261214.1-role`: mismatches 0, lint 0, no hc overlay.
- 7997973d4 release notes (12-13.1 published notes; 5 fragments dropped; DL-LAZY-UNRESOLVED, GATE-LONG-TESTS-3 kept).
- debs rc 0 3834 s: identical=9, SRC 18/18, NMU 7+2, REPREPRO 2x rc 0 9 entries, DBG 25/25; rustc-web 1.96 rc 0 9/9.
  Sources: orig ee8e82b348457fad.., debian.tar 9dfa2c236e72149c.., dsc 894addfc12f2d5e0.. (full sums in
  st141/evidence/debs/log).
- Step 00: six builds + web pair 55/55 layout lines identical; libc.so.6 b3d456375aecdb1b, libc.a 7ba5f6b110af0329.
- Steps 0/1/1b/1c/1d/1e on keke (h/ *-new.txt): all = stock. 1e lazy (h/lazy/lazy.sh): 0 of 8 rows differ (12-13.1
  debs: 4 of 8, catches #36). Team post #148: DT_RUNPATH = loader dir start-up failure (INFO only, not a row).
- 88616c39d A-88: hdrdiff rc 1 -> 0 (no removals). Next free A-id: A-89.

- Shift 2 (12:37Z): 9e50fe22a A-89 zen1 libniji start-up +201..+304 instr = libraries (p234 at its own 12-13.1 mins;
  DL-LAZY-UNRESOLVED-2 reloc.rs lazy-or path), 249bb49cb A-90 zen1 glibc median spread. Post #149 (finding to the
  coordinator: real per-start cost, the story read it as slack). Staging keke snapshot-20261214.1: 12/12 equal. Next free A-91.

- Shift 2 (13:14Z): 1a4ac3ea4 A-91 skl libniji start-up (= A-89 class; p234 and glibc exact), 9925b3ca1 A-92 y13 loader
  debug file 602856 -> 614944 (ld.so 2218d37f.. -> 21d1c14a..). Next free A-id: A-93.
- Role steps: plants rc 0 3070 s (6 CAUGHT), gate rc 0 135 s, heapnode rc 0 65 s; hc pass (system/coexist/tree 28884/28884,
  problems-FAIL=0); g14b/g14bstock rc 1 (standing); cdiff rc 0 6241 s (433 packages: cairo capnproto cdebconf pcre2 NODATA,
  INFO; differing 85 -> 83 = A-2 rwlock rows).
- Branch gate release-snapshot-1214a-gate-b1 (shiki sh3, 9925b3ca1): rc 0, 1 suite, 14 passed, 0 SKIPPED.
- FINAL 14:07Z: SNAPSHOT-READY 40f3a29e1 (113 pass, 1 fail = advisory hdrdiff A-88, 0 new, 49 recorded); scratch
  verdict-final.txt. Driver 10:58 -> 14:06Z (3 h 08 min; 1213B 3 h 03 min).

## Exact next step
None: handed back COMPLETE (report handoff/reports/RELEASE-SNAPSHOT-1214A.json). The coordinator publishes the tag.
