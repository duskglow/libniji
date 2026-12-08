# RELEASE-SNAPSHOT-1208A: snapshot 2026-12-08.1 of eb631ebb9 (Yohane's 12-06/12-08 blockers) - DONE

Branch `task/release-snapshot-1208a`. Snapshot head `eb631ebb95a7791be12475cb50175eae9aebb9e8` (origin/next at the
start; carries d50b54c59 HEADERS-ALWAYS-INLINE-BITS-POLL, 4ad1448ab HEADERS-STATX-KERNEL, 74f575d95
HEADERS-SYS-SYSCALL-UNCOND, a9da2c180 PTHREAD-STACK-RLIMIT-ONCE, 0f23fbb35 LDCONFIG-QUIET, ca6ed93a3
CDIFF-RERUN-ON-SIGNAL). Serial **2026-12-08.1**, previous 2026-12-03.2 (state
`~/w/.scratch/RELEASE-SNAPSHOT-1203B/st032`). Role mei:~/w/s1 (Skylake-SP). Two legs (shift change at 10:40Z).
Scratch `~/w/.scratch/RELEASE-SNAPSHOT-1208A`: kit.sh, lint.sh, hosts.toml, start.sh, status.sh, waitsteps.sh,
state dir `st081` (report.txt, verdict.json), verdict-final.txt, debs-summary.txt, probes/ (probes.sh + src),
probes-prev.txt (12-03.2 debs), probes-new.txt (12-08.1 debs), allow/ (the entries as written). Kits: mei
`~/work/snap-20261208.1-role`, mei `~/work/snap-20261208.1`, keke `~/work/snap-20261208.1` (mismatches 0, lint 0).

## VERDICT
`python3 -I tools/snapshot/validate.py verdict --state ~/w/.scratch/RELEASE-SNAPSHOT-1208A/st081` (12:54Z, cdiff
ended): **SNAPSHOT-READY eb631ebb95a7791be12475cb50175eae9aebb9e8**; 113 pass, 1 fail, 0 not run; 0 new, 58 recorded.
* FAIL advisory hdrdiff: rc=1, wanted == 0 (previous): non-blocking. Its 12 REMOVED lines are libniji-internal
  `__NIJI_ASMNAME2`/`__NIJI_STR`/`__NIJI_D_struct_statx*` (A-4); the rc is A-39.
* NEW lines explained and recorded (one commit each, serial-scoped, ids A-39..A-44: `ops reserve` has no A series,
  next free after A-38 on origin/next and every release-snapshot branch): A-39 hdrdiff rc 0 -> 1; A-40 y13 loader debug
  file 555608 -> 555624 bytes (ld.so sha256 41ba445c... -> 5937220f...); A-41/A-42 start-up user instructions +22/+23
  (startup) and +36 (kstart/rstart) on Zen 1 and Skylake-SP, faults unchanged, kstart syscalls +1 (29 -> 30, 30 -> 31):
  the start-up prlimit64 of PTHREAD-STACK-RLIMIT-ONCE (D-22.31: +30 on EPYC 7551); the same runs measured 12-03.2's
  products unchanged; A-43 one-instruction median moves with unchanged minimum (reference pie0 startup-zen1,
  startup215-zen1 pie0/pie3); A-44 cdiffg14's new `cdiff: RESULT rerun=...` summary line (CDIFF-RERUN-ON-SIGNAL).
* cdiff rc 0, wall 9282 s: `RESULT rerun=1 rerun-kept=25 rerun-dropped=0` (readline 8.2-6 rerun once, a conftest
  ended by a signal; its 25 rows are the same as 12-03.2's); 101 rows, the only change against 12-03.2 the A-2 class
  (the timed rwlock wait-queue probe in gnutls28 instead of gettext), recorded A-2 x4.
* done-fail steps whose rc equals 12-03.2's count as pass (heapnode 101, hp4, yb9, yb10, gn, g14b, g14bstock,
  ystage2cmp, fp, dlcd, drp, drp-ref, y14r, yhc, y14).

## Results
* smoke 527 s, source 119 s, debs 2782 s, relay rc 0. Debs: the .dsc built in the clean offline trixie root 9 debs,
  build.sh 9, byte-identical 9 of 9; binNMU rc 0, 7 suffixed +0yohane1 and 2 plain (locales, libc-l10n); Source/Version
  18 of 18 ok (system `Source: niji` / 2.39+niji20261208.1-1; niji6, niji6-dev `Source: niji (2.39+niji20261208.1-1)` /
  0.0~snapshot20261208.1+eb631ebb95a7; binNMU amd64 debs `Source: niji (2.39+niji20261208.1-1)`); reprepro unstable rc 0
  and excalibur rc 0, 9 entries each; rustc-web 1.96.0 root: mmdebstrap rc 0, 9 of 9 pass, `WINDOW-BIN-BYTES ok`;
  check-system, check-symbols, check rc 0; DBG 25 of 25; DEBS bad=0.
* Staged on keke `~/release-staging/snapshot-20261208.1/`: .dsc, orig, debian, 9 debs, MANIFEST, SHA256SUMS;
  `sha256sum -c` 12 of 12 OK. Source sha256: .dsc d3fb0b672cd14be010717c3d5a31dc0fc9236041234598225390b85f0f8badc7,
  orig 70d8c17fff2d2fa17dbe46995da88da7ff714e451a6b658ffe81cc5344ab08c9, debian
  994707e2e965cfa932334b4fe91efd7e29bac3295b382c06a0d77d7eb9cd324f.
* Yohane's probes (12-08.1 system debs; dynamic with the extracted loader, static, and the stock reference): all rc 0.
  p1 `__always_inline` -Wall -Werror; p2 <poll.h> then <bits/poll.h> (POLL* values equal the reference's); p3 statx
  fields; p3b/p3c <linux/stat.h> before/after; p3d a newer kernel member; p4 `#define SYS_futex 999999` then
  <sys/syscall.h> prints 202; p5 four pthread_create under a seccomp filter killing prlimit64/getrlimit after start-up.
  On 12-03.2's debs p1 p2 p3b p3c p3d p4 failed and p5 dynamic was killed (rc 159).
* Release notes: 1da18e4bb (12-03.2's published notes in; 26 covered fragments dropped; 5 kept, no published section
  describes them: ICONV-LIST-ALIASES-2, NL-LOCALE-NAME-ABI, THREAD-CREATE-COST-2, UNWIND-EXIT-COST-2,
  XTASK-SO-PRODUCT-CACHE; the 7 newer fragments are 12-08.1's); ~/work/release-notes-pending emptied.
* Branch gate `release-snapshot-1208a-gate` (mei, 12:31-12:42Z, rc 0) on 0820ec497: direct tier, 9 suites, 786
  passed, 0 failed. No plants: no code changed (allowed.toml data, release notes, handoff).
* Wall: admitted 09:13Z, driver 09:20Z, all but cdiff 12:28Z (3h08m; 1203B 2h43m), cdiff 12:54Z. Tool calls about
  140 over two legs (1203B about 85).

## Not to redo
Everything above. Left running: nothing (driver ended with cdiff).
