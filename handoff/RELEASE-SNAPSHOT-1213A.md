# RELEASE-SNAPSHOT-1213A: snapshot 2026-12-12.4 of a9905c0ed (memstream read-back, libniji#34): final handoff

Branch `task/release-snapshot-1213a`. Snapshot head `a9905c0ed86b486bbcccaca590e2de7d5fd48f23` (origin/next at start;
has fbe82fb7b MEMSTREAM-READ-BACK-2), serial **2026-12-12.4**, previous 2026-12-12.3
(`~/w/.scratch/RELEASE-SNAPSHOT-1212C/st123`). State `~/w/.scratch/RELEASE-SNAPSHOT-1213A/st124`; scripts there.
Role memory ~/w/.team/release-engineer/STATE.md has the same checklist.

## Setup
- Build role mei ~/w/s3 (synced a9905c0ed, base origin/next), hosts.toml role class on mei with jobs = 1 (brief: no two
  product builds at once). Kits mismatches 0, lint 0, no hc overlay: mei snap-20261212.4 (skylake-sp), keke
  snap-20261212.4 (zen1), mei snap-20261212.4-role. cdiff list mei ~/work/CONFIGURE-DIFF/stage2.list, 440 lines, sha 605ac13c.

## Commits
- acaa1b04d: 1212C's 12-12.2 notes commit (5a7787302) picked. c51e6b301: 12-12.3 published notes inserted,
  DLOPEN-NOLOAD-ERROR and HEADERS-MAP-ANON dropped (the published notes describe them); kept BENCH-COMPARE-LIBC,
  HEADERS-ALIAS-KERNEL-SPELLING, MEMSTREAM-READ-BACK, WRITERS-VERITY-2 (this snapshot's). ~/work/release-notes-pending empty.
- 6c31305db: 1212C's allowed.toml (A-81..A-83), = next's file after 1212C landed. No new A-entry (0 NEW). Next free: A-84.

## Results
- debs rc 0 2214 s: ROOT identical=9, SRC 18/18, NMU suffixed 7 + plain 2, REPREPRO dsc (unstable) + nmu (excalibur)
  rc 0, 9 entries each, DEBS bad=0, DBG 25/25. Sources: orig 691d9213..., debian.tar.xz 3ca19a7e..., dsc 91114a3e...
- 000 rustc-web 1.96.0+dfsg1-1~deb13u1+b1: rc 0, 9/9 WEB ok.
- 00 six builds identical on 54/54 layout lines; rustc-web pair differs only in 2 WINDOW-BIN-BYTES .rodata1 lines (as at
  12-12.3). libc.so.6 dc53e124791407bc, libc.a 0c461bf86d0d7184 in .dsc + nmu, system + coexist (keke h/libsha.txt).
  12-12.3 had 55 lines: its extra one was a 'WARN near the edge' line for window bin 0 (headroom 184); at a9905c0ed bin 0
  has headroom 824 (> 1% = 655), so no WARN. INFO.
- 0: h2ph 2234 .ph, 0 fail perl -c, DEB 9/9 (h2ph -a rc 1 standing); hc system/coexist/tree 28884/28884, problems-FAIL 0;
  Go TLS 8/8 rc 0.
- 1: p1-p6 (9 probes) dyn/static = stock; ISO-2022-JP, UTF-7 round trips = stock; float, text smoke = trixie all lines;
  x87 hyper niji max 0.407 ulp vs exact (stock 1.58). 1b aom 22 rows 0 differ. 1c scipy issue sequence prints 31 = stock;
  read-back table = trixie all lines (both differed at 12-12.3). mesa rc 0 0 warnings mmap64 $0x22 = stock; m33 matrix
  146 cells blocking 0 (info 28, 12-12.3 56: 4849574ab sys/mman.h alias pairs).
- Staging keke ~/release-staging/snapshot-20261212.4: 9 debs = role kit sha, 3 sources = debs log.
- cdiff rc 0 6485 s: 437 packages, differing 102 (12-12.3: 101), rerun=1 kept 25, no NEW row.
- FINAL verdict 03:05Z (scratch verdict-final.txt): SNAPSHOT-READY a9905c0ed (114 pass, 0 fail, 0 new, 7 recorded).
  13 steps rc 1 standing (= 12-12.3). No A-entry added; next free A-84.
- Branch gate release-snapshot-1213a-gate-b1 on mei s3 at 987959682 (base origin/next): rc 0, 1 suite, 14 passed, 0 SKIPPED.
- Walls: driver 00:23Z -> 03:05Z (2 h 42 min; 1212C 18:35Z -> 00:02Z, 5 h 27 min); debs 2214 s (1212C 7483 s).

## Open
- Branch conflicts with next (1212C landed d4d851b3b) in docs/RELEASE-NOTES.md only; next's file = acaa1b04d, so take the
  branch side (next's file + the 12-12.3 section). Request #133 to coordinator, no ruling at hand-back; the commits
  after 987959682 touch handoff/ only.

## Exact next step
None for this story: handed back COMPLETE. If #133 is ruled yes: merge origin/next, take the branch side of
docs/RELEASE-NOTES.md, gate b2 on mei s3.
