# RELEASE-SNAPSHOT-1216A: snapshot 2026-12-16.1 of 9238849f6 (TID at offset 720, libniji#41; program __USE_* macros, libniji#40): SNAPSHOT-READY (final records pending gate b2 + nodata rerun)

Branch `task/release-snapshot-1216a`. Snapshot head `9238849f61518f15645431f3035e1f1f19f7d571` (origin/next at start, commit
date 12-16 09:11Z; has TB-TID-AT-720, HEADERS-USE-MACROS-2, LIBM-LD-HEAD-SLIM, LIBM-LD-DD-CORE-3, the -m32 header stories,
RELRO-STRPOOL-ERRNO, LOCALE-START-FOOTPRINT-2). Serial **2026-12-16.1**, prev 2026-12-15.3 (`~/w/.scratch/RELEASE-SNAPSHOT-1215C/st153`).
State `~/w/.scratch/RELEASE-SNAPSHOT-1216A/st161`; scripts in that scratch dir. Build role keke ~/w/n3. Gated branch head 520f89964
(A-103..A-107 on top of the notes commit 1a6d6c258).

## Verdict
`SNAPSHOT-READY 9238849f61518f15645431f3035e1f1f19f7d571`: 114 pass, 0 fail, 0 not run; 0 new, 43 recorded (A-103..A-107).
No FAIL or NEW lines in report.txt. Driver 09:39 -> 12:56Z (3 h 17 min; 12-15.3 2 h 58 min; cdiff 6568 s at mei load 60-87).

## Done
- Kits: role keke ~/work/snap-20261216.1-role, mei/keke ~/work/snap-20261216.1: mismatches 0, lint 0, NO hc overlay.
- Release notes 1a6d6c258: 12-15.3's published notes inserted; HEADERS-STATX-KERNEL-COPY dropped (shipped); 5 newer fragments kept.
  ~/work/release-notes-pending/ empty. No fragment: LIBM-LD-HEAD-SLIM, RELRO-STRPOOL-ERRNO, LOCALE-START-FOOTPRINT-2, HEADERS-M32-SPELLINGS-RULE.
- debs rc 0 3796 s (keke role): 9/9 byte-identical to build.sh; SRC 18/18; NMU 7 suffixed +0yohane1 + 2 plain (_all); reprepro dsc
  (unstable) + nmu (excalibur) rc 0, 9 entries each; DBG 25/25; rustc-web 1.96.0+dfsg1-1~deb13u1+b1 checkbuilddeps rc 0,
  dpkg-buildpackage rc 0, 9/9. Sources: orig b84633057365ab366a0131adb0f803ec1be2042434bac51e08f76a3260c83d6f, debian.tar
  a5f386262481c2f2878c699b2e4e01ac378c037fd42c3e2f344c65090d5889eb, dsc 0f247aa6cfbad77e3e02dd24830de288fd3aa71901f032c88d8e265874945168.
- Step 00: six builds identical on 54/54 layout lines; libc.so.6 18d82e48e2e395a0 and libc.a eae9030617625859 in .dsc, nmu and
  build.sh, system and coexist. INFO: the rustc-web pair differs on 2 lines (rustc 1.96: .rodata1 window bin 512 B smaller).
- Step 0/1/1b-1j (keke, debs161-system, tag new): every output = 12-15.3's but deb names, times and header shas (gotls static TLS
  offset 0x330000 -> 0x340000: bigger libc.a). New rows: kcopy 20 (1h widened: rseq, in6) 0 differ; usem 7 (1i) 0 differ; tid 3
  (1j a+b) 0 differ (12-15.3 debs: tid 3/3, usem 7/7 differ). hyper niji 0.42 ulp max (stock 1.58); aom 22 rows 0 differ; h2ph
  2234 .ph 0 fail, DEB 9/9; mesa rc 0; lazy 0/8; nameser 0/7; nsx 33 rows 0 differ (6 BETTER), C 243/0/3; statx 10/0.
  1j(c): no Yohane root and no firefox-esr on the build hosts (not run). 1d(b): bindgen not installed (aux-info table is the bar).
- gaimass rc 0 694 s; smoke-zen1 attempt 1 = gaimass shared-tree race (libm.a missing), tree restored, attempt 2 rc 0 37 s.
- A-103 c58fcd333 / A-105 1869429ac (zen1 / skl start-up -4008 instr and -3 faults per start, syscalls same, p234 and reference exact),
  A-104 74f419a5a (zen1 reference median +1), A-106 a5f9f880a (y13 641512 -> 641552, ld.so 08d0c5b7 -> 3e2fb950), A-107 520f89964 (readline
  -m32 stdio.h row removed: libniji = both references). Team post #167 (start-up finding). Next free A-108.
- Staging keke ~/release-staging/snapshot-20261216.1: SHA256SUMS 12/12 OK = role kit by sha256 (niji6 names use '.' for '~').
- plants rc 0 4109 s, gate rc 0 206 s, heapnode rc 0 134 s, hc rc 0 2245 s. Branch gate b1 at a5f9f880a rc 0 (1 suite, 14 passed,
  0 SKIPPED); gate b2 at 520f89964 (after A-107): GATEB2.
- Standing done-fail (rc 1 at 12-15.3 too): hp4 yb9 yb10 gn g14b g14bstock ystage2cmp fp dlcd drp drp-ref yhc y14.
- cdiff rc 0 6568 s (mei): 433 packages, 182322 probes, differing 82 (12-15.3: 437, 85), rerun kept 7 dropped 0, subset 3.
  4 packages NODATA (binutils, botan, ding-libs, rtmpdump): `chroot: failed to run command 'sh': Permission denied` in the
  customize hook on both tries, before any libniji deb is installed (13 other packages hit it once and passed on try 2).
  Rerun of the 4 on mei (release-snapshot-1216a-cdiff-nodata, /mnt/zram/claude/snap-20261216.1/cdiff-nodata): NODATARESULT.

## Not to redo
Everything above. The coordinator publishes the tag and tells Yohane.

## Next step
IF THIS IS READ BY A NEW SHIFT: wait for keke ~/logs/release-snapshot-1216a-gate-b2.log (rc line) and mei ~/logs/release-snapshot-1216a-cdiff-nodata.log (diff.py tail: TWO-SIDE line), fill GATEB2 and NODATARESULT above, write handoff/reports/RELEASE-SNAPSHOT-1216A.json (template: 1215C's on origin/next), ops handback-check, hand back COMPLETE. Otherwise: none in this story: handed back COMPLETE. The coordinator publishes snapshot-2026-12-16.1 (staging keke
~/release-staging/snapshot-20261216.1) and lands this branch (A-103..A-107; next free A-108).
