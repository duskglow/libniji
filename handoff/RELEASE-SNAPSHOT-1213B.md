# RELEASE-SNAPSHOT-1213B: snapshot 2026-12-13.1 of 451aaee3d (typedef spelling, libniji#35): final handoff

Branch `task/release-snapshot-1213b`. Snapshot head `451aaee3dc31dc2c8fd4494f0928ea069343df09` (origin/next at start;
it has 87c2617c8 HEADERS-TYPEDEF-SPELLING-2). Serial **2026-12-13.1**, previous 2026-12-12.4
(`~/w/.scratch/RELEASE-SNAPSHOT-1213A/st124`). State is in `~/w/.scratch/RELEASE-SNAPSHOT-1213B/st131`, final verdict in
`verdict-final.txt` there. Role memory: ~/w/.team/release-engineer/STATE.md.

## Verdict
SNAPSHOT-READY 451aaee3d: 113 pass, 1 fail (the advisory hdrdiff, A-84), 0 new, 32 recorded (A-4 x2, A-84, A-85 x10,
A-86 x2, A-87 x17). 14 done-fail steps: hdrdiff plus the 13 that end rc 1 at every snapshot (g14b g14bstock gn hp4 dlcd
y14 ystage2cmp drp drp-ref fp yb9 yb10 yhc). The verdict passes those 13 (previous rc 1).

## Commits (all pushed)
- d67fece4c: 12-12.4 published notes added to docs/RELEASE-NOTES.md. Dropped the fragments those notes describe; kept 5.
- 9f0328485 A-84: hdrdiff rc 0 -> 1. The only removal is the internal guard __NIJI_D_struct_sysinfo (39c78d858).
- 953a97471 A-85: kstart/rstart-zen1 medians moved by 1 to 3 instructions on the glibc rows and on the unchanged p234
  set alike; libniji's minimums did not move. This is run-to-run spread.
- fe785bd41 A-86: y13 loader debug file 603048 -> 602856 bytes. ld.so changed (sha 72bb0771 -> 2218d37f, 0add13273).
- 6398e74c6 A-87: cdiff lost 17 readline build32 (gcc -m32) libniji-vs-both rows. Cause: the libc change
  HEADERS-TYPEDEF-SPELLING-2 made stdlib.h's size_t spelling consistent. Team post #139: stdio.h still fails under -m32.
- Next free A-id: A-88.

## Results
- debs (shiki, 3781 s): ROOT identical=9, SRC 18/18, NMU 7 suffixed + 2 plain, REPREPRO dsc (unstable) and nmu
  (excalibur) rc 0 with 9 entries each, DBG 25/25. rustc-web 1.96.0+dfsg1-1~deb13u1+b1 rc 0, 9/9 debs.
- 00: all six builds agree on all 55 layout lines; the rustc-web pair is identical too. libc.so.6 c272cbdf6a19581c and
  libc.a bc52b2c937b3cef1 match across .dsc and nmu, in both flavours.
- 0/1/1b/1c/1d: all pass (details in STATE.md). 1d(a) aux-info: 11/11 rows match stock. 1d(b) bindgen is not on any
  build host; running a downloaded copy was REFUSED (step stopped).
- hc rc 0: 28884/28884 ok in system, coexist and tree; problems-FAIL=0.
- Gate, plants and heapnode: done-pass.
- cdiff rc 0, 5860 s: 437 pkgs, differing 85 (was 102), rerun-kept 8.
- Staging keke ~/release-staging/snapshot-20261213.1: 12/12 match (9 debs = the role kit, 3 sources = the debs log).
- Branch gates on shiki sh3: b1 at fe785bd41 rc 0 (14 passed, 0 SKIPPED); b2 at 6398e74c6 rc 0 (14 passed, 0 SKIPPED).

## Open
Nothing blocks. The coordinator publishes. #139 is information only. Do not redo anything above.
