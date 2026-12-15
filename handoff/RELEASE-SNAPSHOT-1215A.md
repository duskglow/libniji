# RELEASE-SNAPSHOT-1215A: snapshot 2026-12-15.1 of 8d1577b29 (BIND compat names, libniji#37): final handoff

Branch `task/release-snapshot-1215a`. Snapshot head `8d1577b29689c078a36593dc4ad7c3b79bb233a5` (origin/next at start;
has NAMESER-COMPAT-IDENTIFIERS). Serial **2026-12-15.1**, previous 2026-12-14.1 (`~/w/.scratch/RELEASE-SNAPSHOT-1214A/st141`).
State `~/w/.scratch/RELEASE-SNAPSHOT-1215A/st151`; scripts in that scratch dir (status.sh, vmid.sh, waitsteps.sh,
waitjob.sh, layout6.py, libsha.sh, aside_step.py; 1214A's, adapted). Role memory: ~/w/.team/release-engineer/STATE.md.
Build role: keke ~/w/n3 (role jobs 1).

## Done
- Kits: mei/keke `~/work/snap-20261215.1`, keke `~/work/snap-20261215.1-role` (moved shiki -> scratch rk/ -> keke):
  mismatches 0, lint 0, no hc overlay. cdiff list mei 440 lines sha 605ac13c.
- bff9dd080 release notes (12-14.1 published notes; dropped DL-LAZY-UNRESOLVED, GATE-LONG-TESTS-3; 4 newer kept).
- debs rc 0 3593 s: ROOT identical=9, SRC 18/18, NMU 7 suffixed + 2 plain (arch: all), REPREPRO dsc + nmu rc 0 9 entries each,
  DBG 25/25 (26 .debug files); rustc-web 1.96.0+dfsg1-1~deb13u1+b1 checkbuilddeps rc 0, dpkg-buildpackage rc 0 9/9.
  Sources: orig 4ffa509ba12a217f263451d968a91143e177ca584a41e1154ba8891f3507c6d8, debian.tar
  f1c260ee3b2188a6633e565d64913d49eae2fac390f85fe4b83ec369c75f4ba0, dsc 0ac3747889ed532703ff20b160885ef1f749336100816c46f4abf3f0b22ca734.
- Step 00: six builds + web pair identical on all 55 layout lines; libc.so.6 11180f029c3d29e6, libc.a 60c0c0a4b2fd3959 (.dsc, nmu, both flavours).
- Steps 0/1/1b/1c/1d/1e/1f on keke (h/*-new.txt): every output = 12-14.1's but deb names. 1f nameser (h/nameser/):
  0 of 7 rows differ from stock ('ok 8'); 12-14.1 debs 4 of 7 (catches #37).
- Shift 2: A-93 529837d09 (zen1 libniji start-up), A-94 12bdc38b1 (zen1 reference median spread), A-95 081e57d34 (skl libniji
  start-up), A-96 51ed86491 (y13 loader debug 614944 -> 636704; ld.so 21d1c14a.. -> 123d5873..). Next free A-id: A-97.
  Team #150 (finding to the coordinator): -20..-181 instr but +1 user page fault (pie0, res0) and +2 (time) per dynamic start.
- Staging keke snapshot-20261215.1: 12/12 = role kit debs; SHA256SUMS sources = debs log.
- Role steps: plants rc 0 3871 s (6 of 6 CAUGHT), gate rc 0 185 s, heapnode rc 0 112 s; hc pass (system/coexist/tree
  28966/28966, problems-FAIL=0, 1701 s); g14b 3405 s / g14bstock 3335 s / ystage2cmp rc 1 (standing, rc 1 at 12-14.1);
  cdiff rc 0 7157 s (437 packages, differing 83, rerun kept 8 dropped 0; no NEW row).
- Branch gate release-snapshot-1215a-gate-b1 (keke n3, 51ed86491, --base origin/next): rc 0, 1 suite, 14 passed, 0 SKIPPED.
- FINAL 06:06Z: SNAPSHOT-READY 8d1577b29 (114 pass, 0 fail, 0 new, 40 recorded); scratch verdict-final.txt.
  Driver 02:40 -> 06:05Z (3 h 25 min; 1214A 3 h 08 min).

## Open
- Coordinator: team #150 (the per-start fault count on 8d1577b29) and #148 (DT_RUNPATH = loader dir; now refused with a clear
  'not libniji's C library ... set LD_LIBRARY_PATH' message, LD-RUNPATH-OWN-DIR-2).

## Exact next step
None: handed back COMPLETE (report handoff/reports/RELEASE-SNAPSHOT-1215A.json). The coordinator publishes the tag.
