# RELEASE-SNAPSHOT-1215B: snapshot 2026-12-15.2 of 39c94d117 (C++ namespace headers, libniji#38): handoff after shift 1

Branch `task/release-snapshot-1215b`. Snapshot head `39c94d11738d31bf50d2ef1de8feef76430706ca` (origin/next at start,
commit date 12-15 14:15Z; has HEADERS-FWD-STRUCT-CXX f62d995f1). Serial **2026-12-15.2**, prev 2026-12-15.1
(`~/w/.scratch/RELEASE-SNAPSHOT-1215A/st151`). State `~/w/.scratch/RELEASE-SNAPSHOT-1215B/st152`; scripts in that scratch
dir (status.sh, vmid.sh, waitsteps.sh, waitstep1.sh, waitjob.sh, layout6.py, layoutlines.py, libsha.sh, aside_step.py
(paths fixed to 1215B/st152), insert_notes.py). Role memory: ~/w/.team/release-engineer/STATE.md. Build role: SHIKI ~/w/sh3
(role jobs 1; synced at admission to 39c94d117 with --base origin/next; do not re-sync until gate, plants, heapnode end).

## Done (shift 1, 14:20-15:57Z)
- Kits: role shiki `~/work/snap-20261215.2-role` (moved keke -> scratch rk/ -> shiki), mei/keke `~/work/snap-20261215.2`:
  mismatches 0, lint 0, forbid 8d1577b29 40f3a29e1, NO hc overlay. Kit test targets exist at head. cdiff list mei 440 lines sha 605ac13c.
- Driver started 14:22Z (run-1.log), restarted 15:55Z (smoke-zen1 rerun).
- Release notes 4200bd143 (pushed): 12-15.1 published notes inserted; dropped EXECSTACK-AND-ZONE-REPORT-5, LD-RUNPATH-OWN-DIR,
  LOADER-FILES-TRUST-3, NAMESER-COMPAT-IDENTIFIERS; kept 6 newer. ~/work/release-notes-pending emptied (scratch notes-used/).
- smoke 801 s, source 199 s, debs rc 0 3626 s: ROOT identical=9, SRC 18/18, NMU 7 suffixed + 2 plain, REPREPRO dsc + nmu rc 0 9
  entries each, DBG 25/25 (26 .debug); rustc-web 1.96.0+dfsg1-1~deb13u1+b1 checkbuilddeps rc 0, dpkg-buildpackage rc 0, 9/9 (step 000).
  Sources: orig fcab72bc76e809a4a750d7fe382bb3ce219df224d3534801d2ec7af87f3098cf, debian.tar
  fdbb15c8ef3c80aa0bebdf90748203e822eed96830cb782e443823a3349f164d, dsc b214eff2a2840458f320d698f34135ed4bca94cfa657172a64e426793fb16c4f.
- Step 00: six builds + web pair identical on all 54 layout lines (scratch debs-logs/layout6.txt). 55 -> 54 = one fewer
  'WARN near the edge' line (bin 0 headroom 568 -> 824, bin 2 381 -> 61). libc.so.6 d533f473643fe8e2, libc.a d599195139854d9e in
  .dsc, nmu, system and coexist (shiki ~/work/RELEASE-SNAPSHOT-1215B/libsha.txt). .dsc debs = build.sh debs byte for byte (identical=9).
- Harness keke ~/work/RELEASE-SNAPSHOT-1215B/h (1215A's h + mesa-dl; Go re-extracted /dev/shm/claude/rs1215b-go).
  NEW 1g (libniji#38): h/nsx/{nsx.sh,mkpairs.sh,one.sh,probe.cc} (scratch h-new/nsx/), in step1.sh (nsx-<tag>.txt).
  Part A g++ -fsyntax-only niji vs stock trixie: owner probe x 6 standards + 9 struct pairs x 3 standards = 33 rows. RESULT SAME /
  DIFFER (niji fails where stock compiles: BLOCKING) / BETTER (niji compiles, stock fails: info). Stock trixie FAILS tm_wchar
  (<wchar.h> bare struct tm) and termios_pty (<pty.h> bare struct termios), so the fix check's wchar.h/pty.h pairs are not
  stock-comparable; stock-compiling variants tm (time.h) and termios (termios.h, sys/ioctl.h) were added. Part B: all 246 niji
  headers alone in C, gcc -Wall -Werror, default and -std=c11, vs stock.
  Baseline base151 (12-15.1 debs, h/nsx-base151.txt): 18 of 33 differ (probe x6, timespec, iovec, timeval, stat), so the probe
  catches #38. C: 243 pass, 0 bad, 3 both-fail (#error by design: regexp.h, bits/poll.h, sys/elf.h).
- smoke-zen1 attempt 1 FAIL = harness race, not libc: gaimass.sh (zen1, needs pull) does `rm -rf target/niji` in the SHARED
  kit tree and unpacks p235 then p234 there; smoke-zen1 started 1 s later and found no ld.so ('selftest failed', wall 0.28 s).
  gaimass also leaves p234 (12-15.1) products in the tree. Fixed by hand: keke tree target/niji re-extracted from products.tgz
  (products-so.sha 2/2 OK), attempt 1 set aside (scratch smoke-zen1-attempt1), attempt 2 rc 0 49 s. 1215A had the same order
  but smoke ran inside gaimass's p235 phase (its hash = its own products). The FAIL is gone from the verdict once rerun.
  Slip, repaired: the copied aside_step.py still pointed at 1213B/st131 and first moved 1213B's smoke-zen1 stamp; restored
  byte for byte from the aside copy (inputs back to the original), aside dir removed.

## Next steps (in order)
1. step1.sh on keke ended ~15:52Z (started 15:45Z; 1215A's took 13 min, so check it ran fully): `ssh keke 'ls ~/work/RELEASE-SNAPSHOT-1215B/h/*-new*'`,
   tail h/step1-new.log and h/run-probes-new.log. Compare every output with keke ~/work/RELEASE-SNAPSHOT-1215A/h/*-new.txt (expect equal
   but deb names). Rows: p1-p6, iconv, float, text (the brief's wcschr/wcsspn/wcscmp/wcstol/wcstod/strtok_r/strsep/strptime short +
   4000-char rows are in the text smoke since 1211A; confirm), hyper (float/ulp.py + truth.py on /dev/shm/claude/rs1215b-probes-new/h/out.*,
   niji <= 0.5 ulp), gotls, aom (aomcmp.py from agent scratch RELEASE-SNAPSHOT-1212B/harness/aom/), auxinfo, m33/m33cmp, mesa, h2ph
   (h2ph/new/out/summary.txt: .ph 0 fail, DEB 9/9), lazy (0/8 differ), nameser (0/7), nsx (expect probe+pairs SAME, tm_wchar and
   termios_pty BETTER, C bad 0). Any DIFFER or CBAD = BLOCKED.
2. Start-up NEW lines (mid verdict 15:52Z): zen1 p235 FEWER instr and faults (startup pie0 114779 -> 114404, faults 45 -> 44; time 49 -> 47;
   kstart pie3 175135 -> 174586; rstart res0 173870 -> 173484, faults 49 -> 48); glibc rows 1-instr median spread. Check p234 and glibc
   mins = 12-15.1's (libraries: START-WRITABLE-LAYOUT / SEGMENT-GAPS-CLOSED), then A-97.. one commit each (zen1 libniji, zen1 spread,
   skl libniji, y13 if ld.so sha moved), as A-93..A-96 in tools/snapshot/allowed.toml. Next free A-id: A-97.
3. Staging: the stage step stages keke ~/release-staging/snapshot-20261215.2; cross-check its SHA256SUMS (12 names) with the role kit debs.
4. Wait for plants/gate/heapnode/hc/g14b/cdiff (cdiff on mei is longest, ~2 h). vmid.sh for mid verdicts. Then the branch gate
   (sync_role.sh --story RELEASE-SNAPSHOT-1215B --base origin/next <wt> shiki sh3; ~/bin/jobrun release-snapshot-1215b-gate-b1 gate --
   ~/bin/gate 16G cargo xtask affected --run in ~/w/sh3) after the role steps end.
5. Final verdict, report json (jobs: snap-20261215-2-* steps incl. plants/gate, the branch gate), hand-back in the brief's format.

## Open / informational
- Team #159 known-red (empty-main bound): EMPTY-MAIN-BOUND-DRIFT landed on next before this head; check the gate step.
- Report: smoke-zen1 vs gaimass shared-tree race (a kit fix candidate: gaimass in its own copy of the tree, or smoke-zen1 needs gaimass).
- Report: window bin 2 headroom 61 bytes (near the edge).
