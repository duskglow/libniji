# RELEASE-SNAPSHOT-1216A: snapshot 2026-12-16.1 of 9238849f6 (TID at offset 720, libniji#41; program __USE_* macros, libniji#40): IN PROGRESS (shift 1 -> 2)

Branch `task/release-snapshot-1216a`. Snapshot head `9238849f61518f15645431f3035e1f1f19f7d571` (origin/next at start, commit
date 12-16 09:11Z; has TB-TID-AT-720, HEADERS-USE-MACROS-2, LIBM-LD-HEAD-SLIM, LIBM-LD-DD-CORE-3, the -m32 header stories,
RELRO-STRPOOL-ERRNO, LOCALE-START-FOOTPRINT-2). Serial **2026-12-16.1**, prev 2026-12-15.3 (`~/w/.scratch/RELEASE-SNAPSHOT-1215C/st153`).
State `~/w/.scratch/RELEASE-SNAPSHOT-1216A/st161`; scripts in that scratch dir (1215C's, repointed). Build role **keke ~/w/n3**
(synced at 9238849f6 with --base origin/next; keep it there until plants, gate and heapnode have ended). Next free A-id: **A-103**.

## Done (shift 1, 09:35-11:10Z)
- Kits: role keke ~/work/snap-20261216.1-role (moved shiki -> scratch rk/ -> keke), mei/keke ~/work/snap-20261216.1:
  mismatches 0, lint 0 (forbid 9999e41c5 39c94d117), NO hc overlay. cdiff list mei 440 lines sha 605ac13c. Driver started 09:39Z (run-1.log).
- Release notes 1a6d6c258 (pushed): 12-15.3 published notes inserted; HEADERS-STATX-KERNEL-COPY dropped (shipped, described);
  5 newer fragments kept. ~/work/release-notes-pending/ empty (used file in scratch notes-used/). INFO for the report: LIBM-LD-HEAD-SLIM,
  RELRO-STRPOOL-ERRNO, LOCALE-START-FOOTPRINT-2 and HEADERS-M32-SPELLINGS-RULE have no fragment in docs/release-notes.d/.
- smoke rc 0 981 s, source rc 0 292 s, debs rc 0 3796 s: ROOT identical=9; SRC 18/18; NMU suffixed 7 + plain 2; REPREPRO dsc
  (unstable) + nmu (excalibur) rc 0, 9 entries each; DBG 25/25; rustc-web 1.96.0+dfsg1-1~deb13u1+b1 checkbuilddeps rc 0,
  dpkg-buildpackage rc 0, 9/9 product check. Sources: orig b84633057365ab366a0131adb0f803ec1be2042434bac51e08f76a3260c83d6f,
  debian.tar a5f386262481c2f2878c699b2e4e01ac378c037fd42c3e2f344c65090d5889eb, dsc 0f247aa6cfbad77e3e02dd24830de288fd3aa71901f032c88d8e265874945168.
- Step 00 (scratch debs-logs/layout6.txt): the six builds identical on 54/54 layout lines. NEW, INFO (not one of the six):
  the rustc-web pair differs on 2 lines: rustc 1.96 puts 182 B less start-up read-only data in the same 189 .rodata1
  sections (37276 vs 37458), so the .rodata1 bin is 512 B smaller (headroom 32232 vs 31720). 12-15.3's web pair was identical.
  Same-compiler builds agree, so this is a compiler-version difference, not reproducibility. libsha (keke ~/work/RELEASE-SNAPSHOT-1216A/libsha.txt):
  libc.so.6 18d82e48e2e395a0, libc.a eae9030617625859 in .dsc + nmu, system + coexist.
- Harness keke ~/work/RELEASE-SNAPSHOT-1216A/h (1215C h + mesa-dl). NEW h/rows/ (scratch h-new/rows/): rows.sh (generic
  niji-vs-stock-trixie compile+run rows; SAME/BETTER/DIFFER), new3.sh (in step1.sh after statx), tables kcopy-rows.txt
  (1h widened: rseq.c, in6.c x sys/copy x 5 modes = 20 rows; copies copy/linux/{rseq,in6}.h generated from the repo's
  41-kernel-copy-guard.py stand-ins), usem-rows.txt (1i: use_xopen.c x4 modes, use_xopen2k.c x3), tid-rows.txt (1j a+b:
  tid720.c -O0, -O2, g++). Baselines: base152 kcopy 10/20 differ (every copy row), usem 7/7, tid 3/3; base153 kcopy 0/20,
  usem 7/7, tid 3/3 (niji: +720 != gettid, child exit 2). in6.c avoids IN6_IS_ADDR_* (stock's do not compile after the kernel struct).
  1j(c): no Yohane root and no firefox-esr on the build hosts: report "not available" (information only).
- Step 1: step1.sh started ~11:07Z on keke debs161-system (libc6 03513d45, -dev 3ae882a6, libc-bin 742b3bc7), tag new,
  log ~/work/RELEASE-SNAPSHOT-1216A/step1-new.log. Go for gotls was extracted to /dev/shm/claude/rs1216a-go only AFTER
  run-probes had started: check gotls-new.txt; if it failed for a missing Go, rerun just that row (see run-probes.sh line 26).

## Running at shift change (~11:10Z)
- Driver (status.sh). zen1: gaimass, smoke-zen1, kstart-zen1, rstart-zen1 started together: the gaimass shared-tree race
  (KNOWLEDGE 1215B). A background waiter (waitgai.sh -> wait-gai.txt) restores the zen1 kit tree after gaimass
  (keke ~/work/RELEASE-SNAPSHOT-1216A/restore-tree.sh; expect `target/niji/libc.so.6: OK`, `ld-linux...: OK`). If the waiter
  died with the shift, run restore-tree.sh by hand once gaimass has ended. If smoke-zen1 failed ('selftest failed' / loader missing):
  stop the driver, `python3 aside_step.py smoke-zen1 race-rerun`, restart (start.sh). gaimass rc 1 with par.test = known-red #164: rerun.
- Step 1 on keke (waitstep1.sh -> wait-step1.txt).

## Next steps (shift 2)
1. Step 1 results: compare every h/*-new.txt with 1215C's (keke ~/work/RELEASE-SNAPSHOT-1215C/h/*-new.txt; scratch 1215C s1/).
   New rows: `grep ^TOTAL h/{kcopy,usem,tid}-new.txt` must be differ 0 (kcopy may show BETTER = info). Also float/ulp.py and
   truth.py on the hyper outputs (niji <= 0.5 ulp), aomcmp.py (agent scratch 1212B harness/aom), m33/mesa-new.txt rc 0,
   h2ph/new/out/summary.txt (9 DEB PASS), nsx/statx/nameser/lazy/auxinfo = 0 differ.
2. Mid verdict (vmid.sh) once the start-up rows are in. Expected NEW: start-up moves (TB-TID-AT-720 rt tls.rs and RELRO-STRPOOL-ERRNO
   (RELRO 8 -> 6 pages: fault counts) reach ld.so and libc), y13 loader debug size (ld.so sha changes). Classify as before (p234 =
   its own 12-15.3 values, reference mins exact, syscalls same); one allowed.toml commit per entry from A-103; post the start-up
   finding (faults) to the coordinator.
3. Staging (stage step / keke ~/release-staging/snapshot-20261216.1): stagecmp.py vs the role kit by sha256.
4. After plants/gate/heapnode end: branch gate b1 on keke n3 (`bash ~/src/liella-ops/tools/sync_role.sh --story RELEASE-SNAPSHOT-1216A
   --base origin/next <wt> keke n3`, then setsid nohup `~/bin/jobrun release-snapshot-1216a-gate-b1 gate -- ~/bin/gate 16G cargo xtask affected --run`).
5. cdiff (mei, ~1.7 h) ends last: then the final verdict, handoff, report json, handback-check, hand-back.
