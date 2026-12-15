# RELEASE-SNAPSHOT-1215C: snapshot 2026-12-15.3 of 9999e41c5 (statx after a kernel linux/stat.h copy, libniji#39): IN PROGRESS

Branch `task/release-snapshot-1215c`. Snapshot head `9999e41c5d6f7801f7a413b223e5be6d908faa36` (origin/next at start, commit
date 12-15 18:08Z; has HEADERS-STATX-KERNEL-COPY 715833ed5 and SECCOMP-MODE-SCAN 813130c8b). Serial **2026-12-15.3**, prev
2026-12-15.2 (`~/w/.scratch/RELEASE-SNAPSHOT-1215B/st152`). State `~/w/.scratch/RELEASE-SNAPSHOT-1215C/st153`; scripts in that
scratch dir (1215B's, repointed: start.sh status.sh vmid.sh waitsteps.sh waitstep1.sh aside_step.py layout6.py libsha.sh).
Build role shiki ~/w/sh3 (synced 9999e41c5, base origin/next); role jobs 1. Role memory STATE.md has the step list.

## Done (shift 1, 18:24-19:55Z)
- Kits: role shiki ~/work/snap-20261215.3-role, mei/keke ~/work/snap-20261215.3: mismatches 0, lint 0 (forbid 39c94d117 8d1577b29),
  NO hc overlay. cdiff list mei 440 lines sha 605ac13c. Driver started 18:26Z (run-1.log).
- Release notes d13fb6a39 (pushed): 12-15.2 published notes inserted; fragments dropped HEADERS-FWD-STRUCT-CXX, LOADER-CACHE-SONAME-2,
  LOCALE-FILES-TRUST, LOCALE-FILES-TRUST-4, SEGMENT-GAPS-CLOSED, START-WRITABLE-LAYOUT; kept HEADERS-STATX-KERNEL-COPY. Pending dir empty.
  INFO: LOCALE-FILES-TRUST-4 also named time-zone files; the published 12-15.2 section mentions locale files only.
- SECCOMP-MODE-SCAN (for the notes): nothing user-visible. The seccomp check reads /proc/thread-self/status in one 2 KiB read
  (was 512-byte chunks) and scans it a line at a time; same answers, fewer instructions. No release note.
- smoke 703 s, source 197 s, debs rc 0 3663 s: identical=9, SRC 18/18, NMU 7 suffixed + 2 plain, REPREPRO dsc + nmu rc 0 9 entries,
  DBG 25/25, rustc-web 1.96.0+dfsg1-1~deb13u1+b1 checkbuilddeps rc 0, dpkg-buildpackage rc 0, 9/9 (step 000 pass).
  Sources: orig 747fe2dcad89379c6dc5ce95ede639098b8db588476285feb0ea17cd64e5ee59, debian.tar
  6ac8d810fb3209264eab7bf69a4c3aa4b70f6e20bc3567f44dad64f974c4bad5, dsc 56035b3c81d926469ab50fd9afce86fbae6085c55bc25eb847e322bd48f698e0.
- Step 00: six builds + rustc-web pair 54/54 layout lines identical (scratch debs-logs/layout6.txt; bin 2 headroom 61 WARN as 12-15.2).
  libc.so.6 f90df06c68336889, libc.a 861882bd608332b9 in .dsc + nmu, system + coexist (shiki ~/work/RELEASE-SNAPSHOT-1215C/libsha.txt).
- New 1h harness (libniji#39): keke ~/work/RELEASE-SNAPSHOT-1215C/h/statx/{statx.sh,probe.c,copy/linux/stat.h} (scratch h-new/statx),
  in step1.sh (statx-<tag>.txt). 10 rows: sys/copy x gcc default, -std=c17 -Wall -Wextra -Werror, -std=gnu89 -Wall -Werror, g++,
  g++ -std=c++17 -Wall -Wextra -Werror (g++ rows -U_GNU_SOURCE). Baseline 12-15.2 debs (statx-base152.txt): 5 of 10 differ (every copy
  row: redefinition of struct statx; stock ok 1), sys rows SAME: the probe catches #39.
- step1.sh started ~19:50Z on keke ~/work/RELEASE-SNAPSHOT-1215C/debs153-system (libc6 c585d073, -dev f3e8a5e7, libc-bin d58563a0),
  tag new; done marker h/step1-new.done.

## OPEN: gaimass rc 1 (passed at 12-15.2) - classify before anything is called ready
- st153/evidence/gaimass/log; full log keke ~/work/snap-20261215.3/gai-p235.log. p235: dns_products::resolv_equals_the_reference FAILED
  after 3 runs ("resolv_diff.c, name-service cache on: 1 lines differ"); p234 (12-15.2 products, same test binary, load 35) passed.
- The only unrecorded difference in runs 1/2 is scenario `par.test` (parallel A/AAAA, resolv_diff.c:441/1367/1399), and it flips
  sides: run 1 reference -3 (timeout) vs niji both answers; run 2 reference both answers vs niji AAAA only. Looks like a timed wait
  under load (keke zen1 kit runs 10 jobs; load rose from 1 to 35 during p235). No change to the test or the resolver since 39c94d117;
  the one core change is system.rs seccomp_mode (SECCOMP-MODE-SCAN), read by trust_report and the aio engine choice - check whether
  getaddrinfo_a's worker path reads it (git grep seccomp_mode / aio_engine in crates/core/src) before calling it load.
- smoke-zen1 ran concurrently with gaimass (1215B race) but passed in 46 s on p235 (printed sha 97d07b03 = products-so.sha, before the
  p234 swap). The keke kit tree now holds p234 products.

## Exact next steps
1. Read wait-step1.txt / ssh keke `ls ~/work/RELEASE-SNAPSHOT-1215C/h/step1-new.done`; then compare every h/*-new.txt with
   ~/work/RELEASE-SNAPSHOT-1215B/h/*-new.txt (1215B's s1/ method) and read h/statx-new.txt (all 10 SAME, ok 1 on both copy rows = 1h pass).
2. gaimass: restore the keke tree (cd ~/work/snap-20261215.3; rm -rf tree/target/niji; tar xzf products.tgz -C tree target/niji;
   sha256sum -c products-so.sha from tree/), stop the driver (ps -eo pid,args | grep "[v]alidate.py run --state"), python3
   aside_step.py gaimass load-rerun, start.sh. If attempt 2 passes at low load and the seccomp_mode check is clean: a flake under load,
   post a finding to next-keeper with the diff. If it fails again: BLOCKED (or a request for a ruling) with the par.test lines.
3. Wait (waitsteps.sh, timeout 7200000); vmid.sh mid verdict; classify NEW lines (start-up rows: KNOWLEDGE.md; next free A-101, one
   commit each); staging keke ~/release-staging/snapshot-20261215.3 vs role kit; after role steps (gate, plants, heapnode) end: sync
   shiki sh3 to the branch head (bash ~/src/liella-ops/tools/sync_role.sh --story RELEASE-SNAPSHOT-1215C --base origin/next ...) and
   branch gate b1; cdiff (mei, ~100 min) ends last; final verdict; report json + hand-back per the brief.
