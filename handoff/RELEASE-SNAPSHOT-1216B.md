# RELEASE-SNAPSHOT-1216B: snapshot 2026-12-16.2 of 73f10066a (package builds with Yohane's rustc 1.95, libniji#43): IN PROGRESS (shift 1 -> 2)

Branch `task/release-snapshot-1216b`. Snapshot head `73f10066a62cbb814667f542f66ece2d5dcbd8aa` (origin/next at start, commit date
12-16 17:01Z). Serial **2026-12-16.2**, prev 2026-12-16.1 (`~/w/.scratch/RELEASE-SNAPSHOT-1216A/st161`). HEAP-PARK-RELEASE-2 NOT in.
State `~/w/.scratch/RELEASE-SNAPSHOT-1216B/st162`; scripts in that scratch dir (1216A's, repointed: start.sh status.sh waitsteps.sh
vmid.sh aside_step.py restore-tree.sh waitgai.sh waitstep1.sh layout6.py libsha.sh newfails.py stagecmp.py). Build role **shiki ~/w/sh3**
(synced 73f10066a, base origin/next). Role memory: ~/w/.team/release-engineer/STATE.md has the same checklist.

## Done (shift 1)
- Kits: role shiki ~/work/snap-20261216.2-role (moved keke -> scratch rk/ -> shiki), mei/keke ~/work/snap-20261216.2: mismatches 0, lint 0
  (forbid 9238849f6 9999e41c5), NO hc overlay. cdiff list mei 440 lines sha 605ac13c. Driver started 17:25Z (run-1.log).
- Release notes d04298642 (pushed): 12-16.1 published notes inserted; dropped TB-TID-AT-720, HEADERS-USE-MACROS, LIBM-LD-DD-CORE-3,
  HEADERS-M32-DATA-MODEL, HEADERS-SIZE-TYPE-M32 (described there); kept the 4 newer fragments. Pending dir emptied.
- smoke rc 0 886 s, source rc 0 212 s, debs rc 0 3915 s: ROOT identical=9; SRC 18/18; NMU 7 suffixed +0yohane1 + 2 plain (_all);
  REPREPRO dsc (unstable) + nmu (excalibur) rc 0, 9 entries each; DBG 25/25; WEB 9 of 9 rustc-web debs pass.
  Sources: orig bbc909fa414d7bc14bf5268a28277a6557087196f0194996fdd4061eadaa2265, debian.tar
  0d1488e8a554449dee3c30c58df9a5dc8292a327822c0190b828d24eb1f40df5, dsc ac23d5b42805e35e6367cde6325e34cc740f363bc3ce4846099fbdfc9b9d4507.
- 1k(a) PASS: build.sh in the trixie root (pinned rustc 1.95.0): role kit debs/root/ref-{system,coexist}.log
  `so: string tables in RELRO hold 262 relocated words, bound 262 (D-X.1002)` and `RELRO spans 4 pages ... bound 5`: no guard fired
  (0 WARNING lines), rc 0. The .dsc and nmu dpkg-buildpackage logs: 2 count lines each, 0 warnings.
- 1k(b) PASS (ruling #13154: Yohane's archive used as the build-deps source for this proof only, because the stage 4 root is a bare
  sbuild chroot whose only apt sources are Yohane's archive and rustc 1.95.0+dfsg1 exists nowhere else on the LAN; output deleted,
  never staged or compared). Root kanon $YOHANE_CHROOT_STAGE4 = stage4-niji-20261216.1.tar.zst sha 46e6fa9c.. (libc 12-16.1), copied to
  keke y4/. keke job `release-snapshot-1216b-ybuild`: sbuild --chroot-mode=unshare --profiles=nobiarch,nodoc rc 0, Status successful,
  Build-Time 3011 s, 9 debs. Toolchain rustc/cargo/libstd-rust 1.95.0+dfsg1-2~ystage0yohane1+0yohane1, libllvm21 21.1.8-15yohane1,
  gcc-14 14.2.0-19yohane1+0yohane1, binutils 2.44-3+0yohane1. Guards: string tables 274 words over bound 262 -> 2
  `so: WARNING: layout ratchet not enforced (NIJI_LAYOUT_RATCHETS=report, D-X.1002)` lines (system, coexist), build went on; RELRO 4 pages
  bound 5. Evidence agent scratch evidence-1k/ (sbuild-full.build, 1kb-guard-lines.txt, inputs.sha256).
- 1l probe written: keke ~/work/RELEASE-SNAPSHOT-1216B/h/rows/{getattr.c,gattr-rows.txt} (copy in scratch h-new/rows/), run by
  rows/new3.sh as gattr-<tag>.txt. Baseline 12-16.1 debs (h/gattr-base161.txt): 3/5 rows differ (ENOSYS: niji rc ENOSYS, stock rc 0
  all-cpus 1) = catches #44 item 1; none + eperm SAME (stock EPERM too).
- Refused (report it): a python3 heredoc edit of role STATE.md (auto-mode classifier); used the Edit tool instead (KNOWLEDGE 1216A).

## Next steps (shift 2)
1. Step 00: layout6.py over role kit debs/root/{dpkg-buildpackage.log,dpkg-buildpackage-nmu.log,ref-system.log,ref-coexist.log}
   (+ debs/web/dpkg-buildpackage.log, fetched into a DIFFERENT dir) and libsha.sh: six builds identical, libc.so.6/libc.a equal.
2. Step 0/1/1b-1l: copy the 3 system debs (role kit debs/system: libc6, libc6-dev, libc-bin) to keke
   ~/work/RELEASE-SNAPSHOT-1216B/debs162-system (NOT h/debs-new), then on keke `cd ~/work/RELEASE-SNAPSHOT-1216B/h; setsid nohup sh step1.sh
   ~/work/RELEASE-SNAPSHOT-1216B/debs162-system new > step1-new.log 2>&1 < /dev/null &` (Go already in /dev/shm/claude/rs1216b-go; check it
   still exists). Compare with 1216A's outputs (~/work/RELEASE-SNAPSHOT-1216A/h/*-new.txt); gattr-new.txt must be 0 differ.
   Run truth.py/ulp.py on hyper; aomcmp.py locally (1212B scratch). 1j(c): firefox-esr not on build hosts (say so).
3. Watch the driver (waitsteps.sh); smoke-zen1/gaimass race: restore-tree.sh on keke. Classify NEW lines (A-108 is next free), one commit each.
4. Staging check (stagecmp.py), branch gate b1 on shiki sh3 after role steps end, records commit, handback-check, hand back.
