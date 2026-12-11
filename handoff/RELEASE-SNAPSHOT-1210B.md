# RELEASE-SNAPSHOT-1210B: snapshot 2026-12-10.2 of 0f20730ba (Go TLS #30, powl on cores, start-up alignment) - COMPLETE

Branch `task/release-snapshot-1210b`. Snapshot head `0f20730baf07aaabaee74747bcf5ed0d4f0dabd1` (origin/next at start,
commit date 12-10 15:28Z), serial **2026-12-10.2**, previous 2026-12-10.1 (`~/w/.scratch/RELEASE-SNAPSHOT-1210A/st101`).
State `~/w/.scratch/RELEASE-SNAPSHOT-1210B/st102`; scripts in `~/w/.scratch/RELEASE-SNAPSHOT-1210B/`.

## Result
- Verdict **SNAPSHOT-READY 0f20730ba**: 114 pass, 0 fail, 0 not run; 0 new, 42 recorded (A-2 x6, A-67 x16, A-68 x2,
  A-69 x16, A-70 x2). report.txt: no FAIL or NEW line.
- Commits: release notes f52a32193 (12-10.1 notes; fragments dropped as held and described), A-67 Zen 1 start-up rows,
  A-68 y13 loader debug file 602752 -> 603360 bytes (ld.so changed), A-69 Skylake-SP start-up rows, A-70 mint
  changed_from_previous 5 -> 0. Start-up: every libniji row 2-8 instructions fewer, faults and system calls unchanged,
  the previous products measured at their own values in the same runs, reference rows unchanged.
- cdiff rc 0 (9594 s on skylake-sp): TOTAL differing 99 -> 101 (main), 4 -> 2 (rerun subset), RESULT rerun=1 kept=25
  dropped=0 as before; the moved rows are all the rwlock wait-queue timing probe (gettext out, gnutls28 and
  libunistring in), standing A-2.
- debs attempt 3 (mei): .dsc vs build.sh 9/9 identical, SRC 18 ok, reprepro dsc + nmu rc 0 with 9 entries each, binNMU
  7 +0yohane1 + 2 arch:all plain, rustc-web 9/9. Attempts 1-2 on keke failed at the trace guard under load (#57, #58,
  ruling #10381).
- Go TLS #30: real cgo programs (go1.24.4, PT_TLS filesz 0 memsz 8) dynamic rc 0 kernel-started and via ld.so, static
  rc 0 against the deb's libc.a (12-10.1: dynamic rc 127).
- Probes: p1-p6, ISO-2022-JP/UTF-7, float-parse 28/28 = stock; x87 hyperbolic 7 of 34 lines 1-2 ulp from stock,
  libniji within 0.42 ulp of the exact value on all 34 (stock tanhl 0.5L -1.58), errno/specials equal: pass per #9718.
- Staging keke ~/release-staging/snapshot-20261210.2: 12 files = the role kit's debs (SHA256SUMS joined, 12/12).
  dsc 547e6f7c..., orig.tar.xz 3033d3c3..., debian.tar.xz 561acf39....
- Gate (snapshot step) gate-3 rc 0 and heapnode-2 rc 0 on keke n4; plants-1 rc 0 (mei).

## Shift 3 events
- gate-2 sat QUEUED on mei 23:44Z -> 01:56Z: mei's CI HOLD (ci_hold=1, #9613) starts nothing but CI while a ci-gate is
  queued, and trains ran back to back (~10 snapshot steps in 2 h). Role class moved back to keke n4 (hosts.toml; the mei
  version is hosts-mei-role.toml), mei gate-2 ended with kill-label, gate and heapnode set aside, driver restarted.
  Request #61, flag #10525: ruled ci_hold=0 for ~3 h (infra change #19); all mei steps ended 03:02Z, posted #62 so
  the coordinator restores it.

## Branch gate
release-snapshot-1210b-gate on keke n4, synced to this branch's head after every snapshot step ended.

## Not to redo / clean-up
All snapshot steps are done. Clean up: `git worktree remove ~/w/.scratch/RELEASE-SNAPSHOT-1210B/wt-snap`; the mei tree
~/w/release-snapshot-1210b is unused now.
