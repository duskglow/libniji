# RELEASE-SNAPSHOT-1215C: snapshot 2026-12-15.3 of 9999e41c5 (statx after a kernel linux/stat.h copy, libniji#39): DONE (SNAPSHOT-READY)

Branch `task/release-snapshot-1215c`. Snapshot head `9999e41c5d6f7801f7a413b223e5be6d908faa36` (origin/next at start, commit
date 12-15 18:08Z; has HEADERS-STATX-KERNEL-COPY 715833ed5 and SECCOMP-MODE-SCAN 813130c8b). Serial **2026-12-15.3**, prev
2026-12-15.2 (`~/w/.scratch/RELEASE-SNAPSHOT-1215B/st152`). State `~/w/.scratch/RELEASE-SNAPSHOT-1215C/st153`; scripts in that
scratch dir. Build role shiki ~/w/sh3. Gated branch head b25417f6f (A-101, A-102 on top of the notes commit d13fb6a39).

## Verdict
`SNAPSHOT-READY 9999e41c5d6f7801f7a413b223e5be6d908faa36`: 114 pass, 0 fail, 0 not run; 0 new, 10 recorded (A-101 x2, A-102 x8).
No FAIL or NEW lines in report. Driver 18:26 -> 21:24Z (2 h 58 min; 12-15.2 3 h 03 min).

## Done
- Kits: role shiki ~/work/snap-20261215.3-role, mei/keke ~/work/snap-20261215.3: mismatches 0, lint 0, NO hc overlay. Driver 18:26Z.
- Release notes d13fb6a39: 12-15.2's published notes inserted; shipped fragments dropped; HEADERS-STATX-KERNEL-COPY kept pending
  (covers <sys/stat.h>, <sys/rseq.h>, <netinet/in.h>: commit dc90950ce). ~/work/release-notes-pending/ empty.
  SECCOMP-MODE-SCAN: nothing user-visible (one 2 KiB read of /proc/thread-self/status, line scan; same answers), no note.
- debs rc 0 3663 s (shiki role): 9/9 byte-identical to build.sh; SRC 18/18; NMU 7 suffixed +0yohane1 + 2 plain (_all); reprepro
  dsc (unstable) + nmu (excalibur) rc 0, 9 entries each; DBG 25/25; rustc-web 1.96.0+dfsg1-1~deb13u1+b1 checkbuilddeps rc 0,
  dpkg-buildpackage rc 0, 9/9 product check. Sources: orig 747fe2dcad89379c6dc5ce95ede639098b8db588476285feb0ea17cd64e5ee59,
  debian.tar 6ac8d810fb3209264eab7bf69a4c3aa4b70f6e20bc3567f44dad64f974c4bad5, dsc 56035b3c81d926469ab50fd9afce86fbae6085c55bc25eb847e322bd48f698e0.
- Step 00: six builds + rustc-web pair identical on 54/54 layout lines (bin 2 headroom 61 WARN, as 12-15.2); libc.so.6
  f90df06c68336889 and libc.a 861882bd608332b9 in .dsc, nmu and build.sh, system and coexist.
- Step 0/1/1b-1h (keke, debs153-system, tag new; scratch s1/new vs 1215B s1/new): every output = 12-15.2's except deb names, times
  and shas. New 1h statx (libniji#39): 10 rows (system linux/stat.h and an own _UAPI_LINUX_STAT_H copy x gcc default, c17 -Werror,
  gnu89, g++, c++17 -Werror) 0 differ, ok 1 in all 10 (12-15.2 debs: 5 of 10 differ, every copy row). mesa (h/m33/mesa-new.txt) rc 0.
- gaimass: attempt 1 rc 1 (par.test timed wait under load, both sides; load 1 -> 35 on 8 cpus), attempt 2 rc 0 (p235 + p234 2/2).
  Keeper: known-red #164 (flaky, 1 of 26 snapshot runs, 0 of 238 gates; not red on next). keke kit tree restored after each run.
- A-101 a58952e5b (y13 loader debug file 640584 -> 641512; ld.so 97580d6d -> 08d0c5b7), A-102 b25417f6f (zen1 kstart/rstart medians
  +-1 with minimums and faults unchanged: libniji start-up unchanged since 12-15.2). Next free A-103.
- Staging keke ~/release-staging/snapshot-20261215.3: SHA256SUMS 12/12 OK = role kit by sha256 (niji6 names use '.' for '~').
- plants rc 0 3153 s, gate rc 0 192 s, heapnode rc 0 96 s, hc pass. Branch gate release-snapshot-1215c-gate-b1 at b25417f6f rc 0
  (1 suite, 14 passed, 0 SKIPPED).
- Standing done-fail (rc 1 at 12-15.1/12-15.2 too): hp4 yb9 yb10 gn g14b g14bstock ystage2cmp fp dlcd drp drp-ref yhc y14.
- cdiff rc 0 5829 s (mei): 437 packages, 183029 probes, differing 85, rerun=1 kept 8 dropped 0, rerun subset differing 1: the
  same totals as 12-15.2, no NEW.

## Not to redo
Everything above. The coordinator publishes the tag and tells Yohane.

## Next step
None in this story: handed back COMPLETE. The coordinator publishes snapshot-2026-12-15.3 (staging keke
~/release-staging/snapshot-20261215.3) and lands this branch (A-101, A-102; next free A-103).
