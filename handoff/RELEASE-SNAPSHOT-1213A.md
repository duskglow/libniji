# RELEASE-SNAPSHOT-1213A: snapshot 2026-12-12.4 of a9905c0ed (memstream read-back, libniji#34): shift 1 handoff

Branch `task/release-snapshot-1213a`. Snapshot head `a9905c0ed86b486bbcccaca590e2de7d5fd48f23` (origin/next at start;
has fbe82fb7b MEMSTREAM-READ-BACK-2), serial **2026-12-12.4** (head commit date 12-12; .1-.3 taken), previous
2026-12-12.3 (`~/w/.scratch/RELEASE-SNAPSHOT-1212C/st123`). State `~/w/.scratch/RELEASE-SNAPSHOT-1213A/st124`;
scripts there (status.sh, waitsteps.sh, start.sh, aside_step.py, layout6.py, hosts.toml). Role memory
~/w/.team/release-engineer/STATE.md has the same checklist.

## Setup (done)
- Build role mei ~/w/s3 (synced a9905c0ed, base origin/next). hosts.toml: role class on mei, **jobs = 1** (brief: no
  two product builds at once). Kits mismatches 0, lint 0, no hc overlay: mei snap-20261212.4 (skylake-sp), keke
  snap-20261212.4 (zen1), mei snap-20261212.4-role (from keke's 12-12.3 role kit via the agent host).
  lint.sh also excludes ref/u2-1127b/pkgs (package sources, real files since 1212C's #111 repair: 47 autotools hits).
- cdiff list mei ~/work/CONFIGURE-DIFF/stage2.list: 440 lines, sha 605ac13c (= 1212C's rebuilt list).
- Driver started 00:23Z (run-1.log).

## Commits (pushed)
- acaa1b04d: 1212C's 12-12.2 notes commit (5a7787302) picked; 1212C has not landed. c51e6b301: 12-12.3 published notes
  inserted, DLOPEN-NOLOAD-ERROR and HEADERS-MAP-ANON dropped; kept BENCH-COMPARE-LIBC, HEADERS-ALIAS-KERNEL-SPELLING,
  MEMSTREAM-READ-BACK, WRITERS-VERITY-2. Pending dir emptied (files in scratch notes-used/).
- 6c31305db: 1212C's allowed.toml (next + A-81..A-83 appended, 0 lines removed) so both branches append the same
  text. **Next free A-id: A-84.**

## Results so far
- smoke rc 0 585 s; source rc 0 121 s; debs rc 0 2214 s (1212C 7483 s on keke).
- debs: ROOT identical=9; SRC 18/18 ok; NMU suffixed 7 (`+0yohane1`) + plain 2 (arch all); REPREPRO dsc (unstable)
  and nmu (excalibur) rc 0, 9 entries each; DEBS bad=0; DBG 25/25. Sources: orig
  691d9213b910d6d4b8bc7f24c96bd0b2e6a96ac1c0b12b5a1680e23db283ee23, debian.tar.xz
  3ca19a7e4b564d28cd2b140a2c74e0c1e9c133237e68c4490cf525ebf25cc2af, dsc
  91114a3e261d54af916924dab1e6c9f38ae123d6227e2055319f8b8e807f1d1b.
- Step 000: rustc-web 1.96.0+dfsg1-1~deb13u1+b1, dpkg-buildpackage rc 0, 9/9 WEB ok.
- Step 00: layout6 (scratch debs-logs/layout6.txt): .dsc/binNMU/build.sh system and coexist identical on 54/54 lines;
  rustc-web pair differs only in the 2 WINDOW-BIN-BYTES lines (as 12-12.3, other toolchain, INFO). **1212C had 55
  lines**: find which layout line is gone (diff the line names against 1212C scratch debs-logs/layout6.txt or its root
  log) and say why. libsha not yet run (h/libsha.sh needs the role kit debs on keke).
- 1c probes baselined on 12-12.3 debs (keke h/*-base123.txt): p10 scipy issue sequence stock prints 31, 12-12.3
  prints 0 (err=1); p11 table (148 lines) 147 differ: both catch #34. p1-p6/iconv/float/text on 12-12.3 = stock.

## Exact next steps
1. Copy the role kit debs mei ~/work/snap-20261212.4-role/debs/{system,coexist,nmu} -> agent scratch debs-in/ ->
   keke ~/work/snap-20261212.4-role-debs/ (rsync; no root/web dirs).
2. libsha: keke `sh ~/work/RELEASE-SNAPSHOT-1213A/h/libsha.sh <that dir> /dev/shm/claude/rs1213a-libsha` -> libc.so.6
   and libc.a sha equal across .dsc + nmu, system + coexist.
3. Step 1 on keke, detached (setsid nohup alone): `sh ~/work/RELEASE-SNAPSHOT-1213A/h/step1.sh <dir>/system new`
   (writes h/*-new.txt, h/step1-new.done; ~40 min incl mesa root and h2ph). Then: probes/iconv/float/text/scipy/
   mtable RESULT lines (= trixie), hyper: float/ulp.py + truth.py on /dev/shm/claude/rs1213a-probes-new/h/out.* (niji
   <= 0.5 ulp), gotls 8 RESULT rc 0, aom: aomcmp.py from agent scratch RELEASE-SNAPSHOT-1212B/harness/aom on
   aom-new.txt (22 rows, 0 differ), m33cmp-new (blocking 0), m33/mesa-new.txt RESULT rc 0, h2ph-new (0 fail, DEB 9/9).
4. hc (iquote coexistence, from the tree) is a driver step; Go TLS is in run-probes.
5. Wait for the driver (gate/plants/heapnode run one at a time on mei), `validate.py verdict`, triage only FAIL/NEW
   (A-84 onward, one commit each), cdiff (rerun on a signal), staging keke ~/release-staging/snapshot-20261212.4 vs
   role kit sha, branch gate on mei s3 after all role steps end (sync_role --base origin/next), hand-back.
- Walls for the report: 1212C 18:35Z -> 00:02Z (driver), this run started 00:23Z.
