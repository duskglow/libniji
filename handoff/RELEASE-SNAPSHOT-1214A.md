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

## Exact next step
1. `sh ~/w/.scratch/RELEASE-SNAPSHOT-1214A/vmid.sh` and classify the NEW lines. Open: startup-zen1, kstart-zen1,
   rstart-zen1 libniji rows +200..+300 instr (pie0 114569 -> 114770, pie3 174951 -> 175210 faults 60 -> 59, time
   122520 -> 122724, res0 173747 -> 174051); glibc rows +-1. Check the previous set's (p131) values in the same run
   (st141/evidence/<step>/log KCOUNT lines; KNOWLEDGE "Start-up move pattern"): if p131 is unchanged, it is the
   libraries (crates/ld lazy-binding code from DL-LAZY-UNRESOLVED-2; check `git diff --stat 451aaee3d 40f3a29e1 -- crates`).
   One A-entry per class, own commit. Skylake-SP rows will follow.
2. Staging check (keke ~/release-staging/snapshot-20261214.1, 12 names vs shiki role kit debs and the debs log).
3. Wait for gate/plants/heapnode/hc/cdiff (cdiff ~1.6 h on skylake-sp); final `validate.py verdict` -> verdict-final.txt.
4. Branch gate on shiki sh3 after gate/plants/heapnode end (sync_role.sh --story RELEASE-SNAPSHOT-1214A --base origin/next).
5. Report json, handback-check, hand-back (brief format; walls vs 1213B: driver 3 h 03 min).
