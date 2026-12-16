# RELEASE-SNAPSHOT-1216B: snapshot 2026-12-16.2 of 73f10066a (package builds with Yohane's rustc 1.95, libniji#43): COMPLETE (snapshot-ready 73f10066a)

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

## Done (shift 2, 18:52Z-)
- Step 00 PASS: layout6 (scratch debs-logs/layout6.txt): dsc, nmu, build.sh x system, coexist, and the rustc-web pair: 54/54 layout
  lines identical in all eight. libsha (shiki ~/work/RELEASE-SNAPSHOT-1216B-libsha.txt): libc.so.6 11b5845a4ca746ec and libc.a
  7b2ecaa087c2000e in every .dsc and binNMU deb, system and coexist (build.sh = .dsc: debs identical=9).
- Step 0/1/1b-1l PASS: step1.sh on keke 18:53-19:06Z over debs162-system (libc6 abdb27bc, -dev a55b788e, libc-bin d3a0e334), tag new;
  outputs in scratch s1/new, compared with 1216A's (s1/prev). Every output equals 12-16.1's except deb names, times and header sha;
  kcopy/usem/tid src sha lines differ only by the story-id comment in the probe sources plus the new getattr.c.
  h2ph 2234 .ph, 0 perl -c failures; Debian check 9/9. mesa rc 0, 0 errors, 0 warnings; m33 146 cells, 0 blocking. aomcmp: 22 rows,
  0 differ from trixie. Rows that differ from stock: lazy 0/8, nameser 0/7, nsx 0/33 (6 BETTER), statx 0/10, kcopy 0/20, usem 0/7,
  tid 0/3. hyper: truth max 0.42 ulp niji dyn+static (stock 1.58). p1-p6 dyn = static = stock. ISO-2022-JP / UTF-7 round trips =
  stock. Text/float/scipy/mtable = trixie. Go TLS (cgoc dyn/static) 5/5.
  1l gattr 5/5 SAME (full .out cmp, main thread + second thread): with ENOSYS from a seccomp filter, rc 0, stack fields right,
  attr_getaffinity_np all-cpus 1; with EPERM, rc EPERM; control row without a filter SAME. (12-16.1 baseline: 3/5 differ.)
  1j(c) not run: firefox-esr is not in the Yohane stage 4 root (0 entries in stage4-niji-20261216.1.tar.zst) and not on the build hosts.
- Driver: smoke-zen1 rc 0 (it waited for a keke slot and ran during gaimass's p235 pass: no race). gaimass rc 0 1505 s (p235 2/2,
  p234 2/2 at load ~110). keke tree restored 19:18Z (products-so.sha 2/2). plants rc 0 2831 s, gate rc 0 155 s, heapnode rc 0 91 s,
  hc rc 0 2916 s, ybuild rc 0 2331 s. 11 done-fail steps = 1216A's standing set (hp4 yb9 yb10 gn ystage2cmp fp dlcd drp drp-ref
  yhc y14; newfails.py none). g14b/g14bstock: standing rc 1.
- NEW classified (one commit each, pushed): A-108 cf59adcfb Zen 1 start-up -1776 instr / -2 faults per program (res0 -5563 / -3),
  12-16.1 products and reference unchanged, syscalls unchanged; A-109 153d47ba2 reference kstart time median spread; A-110 75341258d
  y13 loader debug file 641552 -> 644904 (ld.so 3e2fb950 -> 4a9e3761); A-111 fbb4208b1 Skylake-SP start-up, same move; A-112
  0795ee7a9 reference kstart pie0 median spread on Skylake-SP. Next free A-113. Team post #168 (start-up finding to coordinator).
- Staging keke ~/release-staging/snapshot-20261216.2: sha256sum -c 12/12 OK, = role kit 12/12 (niji6 '.' vs '~', same sha).
- Gate b1: shiki sh3 synced at 0795ee7a9 (--base origin/next; sync_role.sh lacks the exec bit, run with bash), job
  release-snapshot-1216b-gate-b1 started 19:47Z: rc 0, 1 suite, 14 passed, 0 SKIPPED.
- Driver ended 20:32Z (17:25 -> 20:32Z = 3 h 07 min; 1216A 3 h 17 min). cdiff rc 0 5956 s: 437 packages, 85 differing (all recorded),
  rerun kept 11, no NODATA. g14b / g14bstock rc 1 (standing).
- FINAL verdict: `SNAPSHOT-READY 73f10066a62cbb814667f542f66ece2d5dcbd8aa`; 114 pass, 0 fail, 0 not run; 0 new, 45 recorded.
  report.txt: 0 FAIL, 0 NEW lines. Gated head 0795ee7a9 (A-112); records commits on top touch handoff/ only.

## Decisions in force / not to redo
- Next free A-id: A-113. 1k(b) evidence: agent scratch evidence-1k/. Release notes d04298642 (4 fragments kept for this snapshot).
- Nothing left in this run. The coordinator publishes the tag and tells Yohane.

