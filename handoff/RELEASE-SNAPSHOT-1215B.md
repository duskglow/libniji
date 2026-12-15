# RELEASE-SNAPSHOT-1215B: snapshot 2026-12-15.2 of 39c94d117 (C++ namespace headers, libniji#38): SNAPSHOT-READY

Branch `task/release-snapshot-1215b`. Snapshot head `39c94d11738d31bf50d2ef1de8feef76430706ca` (origin/next at start, commit
date 12-15 14:15Z; has HEADERS-FWD-STRUCT-CXX f62d995f1). Serial **2026-12-15.2**, prev 2026-12-15.1
(`~/w/.scratch/RELEASE-SNAPSHOT-1215A/st151`). State `~/w/.scratch/RELEASE-SNAPSHOT-1215B/st152`; the scripts are in that scratch
dir. Gated head 10588ca69 (branch gate b1); this records commit (handoff/ only) goes on top of it.

## Result
`SNAPSHOT-READY 39c94d11738d31bf50d2ef1de8feef76430706ca`: 114 pass, 0 fail, 0 not run, 0 new, 44 recorded (A-2 x6, A-97 x16,
A-98 x4, A-99 x16, A-100 x2). Driver 14:22 -> 17:25Z (3 h 03 min; 1215A 3 h 25 min).

- Debs (shiki role, rc 0 3626 s): .dsc debs = build.sh debs 9/9 byte-identical, SRC 18/18, binNMU 7 suffixed + 2 plain, reprepro
  .dsc + nmu rc 0 with 9 entries each, DBG 25/25. rustc-web 1.96.0+dfsg1-1~deb13u1+b1: checkbuilddeps rc 0, dpkg-buildpackage rc 0, 9/9.
- Sources: orig fcab72bc76e809a4a750d7fe382bb3ce219df224d3534801d2ec7af87f3098cf, debian.tar
  fdbb15c8ef3c80aa0bebdf90748203e822eed96830cb782e443823a3349f164d, dsc b214eff2a2840458f320d698f34135ed4bca94cfa657172a64e426793fb16c4f.
- Step 00: six builds + the rustc-web pair identical on all 54 layout lines (55 -> 54 = one fewer 'WARN near the edge' line: bin 0
  headroom 568 -> 824; bin 2 at 61 bytes still WARN). libc.so.6 d533f473643fe8e2 and libc.a d599195139854d9e equal in .dsc, nmu,
  system and coexist.
- Step 0: hc done-pass from the tree, no overlay; h2ph 2234 .ph 0 fail perl -c, Debian check 9/9; Go TLS cgo dyn + static rc 0.
- Step 1 (keke, debs ~/work/RELEASE-SNAPSHOT-1215B/debs152-system): every output = 12-15.1's except times, paths, deb sha and
  nameser.h's sha. p1-p6 9/9 dyn = static = stock; ISO-2022-JP and UTF-7 = stock; float, text (wcschr, wcsspn, wcscmp, wcstol, wcstod,
  strtok_r, strsep, strptime short + 4000-char tail), scipy and mtable niji = trixie; x87 hyperbolic niji 0.420 ulp max vs the exact
  value (stock 1.580). 1b aom 22 rows 0 differ; 1c scipy = stock; 1d aux-info blocking 0 (bindgen not installed: aux-info is the bar);
  mesa compile rc 0, 0 warnings; m33 146 cells blocking 0; 1e lazy 0/8 differ; 1f nameser 0/7 differ.
- Step 1g (NEW, libniji#38): h/nsx/: C++ -fsyntax-only, the owner's probe x 6 standards + 9 struct pairs x 3 = 33 rows: 27 SAME,
  6 BETTER (stock trixie itself fails <wchar.h>'s struct tm and <pty.h>'s struct termios inside a namespace), 0 differ. C: 246 headers
  alone, -Wall -Werror, default and -std=c11: 243 pass, 0 bad, 3 fail on both sides (#error by design). Baseline 12-15.1 debs: 18 of
  33 differ, so the probe catches #38.
- Staging keke ~/release-staging/snapshot-20261215.2: 12 names = role kit.
- Role steps: plants rc 0 2803 s, gate rc 0 144 s, heapnode rc 0 89 s; hc pass; g14b/g14bstock 3872 s rc 1 (standing, rc 1 at
  12-15.1). Branch gate b1 (shiki sh3, 10588ca69): 1 suite, 14 passed, 0 SKIPPED. cdiff rc 0 6064 s: 437 packages, 85 differing
  (12-15.1 83), rerun kept 8, no NEW.
- Done-fail standing (rc 1 at 12-15.1 as well): hp4 yb9 yb10 gn ystage2cmp fp dlcd drp drp-ref yhc y14 g14b g14bstock.

## Recorded (allowed.toml, one commit each)
- A-97 c9d6d15cb, A-99 69fd21026: libniji start-up 329-550 instr fewer and 1-2 user page faults fewer on both CPU classes. Syscalls
  are unchanged, and in the same runs p234 and the reference measured exactly their 12-15.1 values, so the libraries changed. Team #162.
- A-98 4be64e966: zen1 reference median spread. A-100 10588ca69: y13 debug file 636704 -> 640584 (ld.so 123d5873 -> 97580d6d).
- Next free A-id: A-101.

## Informational (for the report)
- Shift 1's step1 run had an empty debs dir (run-probes.sh wipes debs-<tag> before copying from its argument); rerun with a separate
  source dir. Lesson in KNOWLEDGE.md.
- smoke-zen1 vs gaimass shared-tree race (attempt 1 FAIL, harness): a kit fix candidate (gaimass in its own copy of the tree).
- Window bin 2 headroom 61 bytes (near the edge).
- Team #159 known red (empty-main bound): not hit; the snapshot gate step and gate b1 passed.

## Next step
None: handed back COMPLETE. The coordinator publishes the tag and tells Yohane.
