# RELEASE-SNAPSHOT-1128A: snapshot validation of 051f93be2 (serial 2026-11-28.1: HEADERS-STAGE2-GAPS-M, -N)

PENDING JOBS (mei cdiff-1, the configure diff: 375 of 438 packages done, no new row): snapshot-ready at
051f93be210345e5462bca75432433cdf0457fff. Blocking steps pass, with the two known items
the coordinator ruled on (#8874, 11:46Z: "cut 28.1 ... both items go to HEADERS-STAGE2-GAPS-O, report COMPLETE with
both listed as known"). The four units of Yohane's R-H7 report compile on both flavours' packaged headers (12/12).
libgo's sysinfo dump has `_AF_INET`, `_AF_PACKET` and `_ENOTSUP`. Whole header_check: 25760/25760 units ok and 0
problems on system, coexist and tree. dupval 0, fixincludes 0 rewritten, gcc-14's libstdc++ configure 0 differing
rows (27.3: 2). Package jobs equal 27.3.

## Known (ruled, for HEADERS-STAGE2-GAPS-O)
* **K1 Go-dump sweep on the packaged headers:** 1 order-only name. `OPEN_TREE_CLOEXEC` in `<sys/mount.h>` alone,
  5 of the 6 feature sets. libniji's dump has `// unknowndefine OPEN_TREE_CLOEXEC O_CLOEXEC`; stock's has
  `const _OPEN_TREE_CLOEXEC = _O_CLOEXEC`. GAPS-N's sweep could not see it: godiff.py takes only headers stock has
  at the top of /usr/include, and stock keeps `sys/*.h` under `x86_64-linux-gnu/`. This run's sweep covers those
  headers through the merged multiarch dir: 1458 units vs GAPS-N's 918. libgo's sysinfo.c dump has the name on both
  sides, because fcntl.h is included first there.
* **K2 libgo grepped names:** stock's sysinfo dump has 2771 names that a mksysinfo.sh `^const _` pattern takes;
  libniji's has 2735 of them. The 36 missing are `<net/route.h>` RTCF_*/RTMSG_*/RT_CLASS_* (12) and `sizeof_*` of
  reserved or kernel-shared types (24: `__FILE`, `__fpos_t`, `__ptrace_*`, `_xstate`, `group_filter`, `ip_opts`,
  `prctl_mm_map`, ...). Both classes are on GAPS-N's "not fixed" list. None is named in libgo's Go sources
  (3169 files of gcc 14.2.0's libgo/go and runtime).

## State
* Branch `task/release-snapshot-1128a` = origin/next 051f93be2 + handoff/ only (the plants list with results, this
  note, the json).
* Head under validation: `051f93be210345e5462bca75432433cdf0457fff` "Regenerate train-owned views", committed
  2026-11-28T08:22:24Z (epoch 1795854144). It contains GAPS-N's merge (25cd434b6, regen 3923a0c86). First-parent
  log since 27.3 (af6f8acaf):
  * release-snapshot-1127c (bf0bc7631)
  * pipeline-test-time-1127 (75dbb1e3c)
  * headers-stage2-gaps-m (d7d3d87db), regen 2a5cf6ab1
  * xtask-precheck-skip-asm-affected (6d0c3e0b6)
  * headers-stage2-gaps-n (25cd434b6), regen 3923a0c86
  * xtask-so-product-cache (3bd786ae2), regen ce13f9c3c
  * plants-warm-copy-2 (19748d241), regen 051f93be2
* Serial **1**. The head's commit date is 11-28 and no 28.x snapshot exists. Versions: system `2.39+niji20261128.1-1`,
  coexist `0.0~snapshot20261128.1+051f93be2103`; both sort above 27.3's (`dpkg --compare-versions`). libc.so.6 sha256
  `1ffddf569ccc8fd7...` and ld.so `c8cb2b5dbfbf7fe8...` differ from 27.3's (GAPS-M's abort and libresolv change).
* **Staged** on keke `~/release-staging/snapshot-20261128.1/`: 9 debs, SHA256SUMS (9 OK), MANIFEST. Not published,
  nothing sent to GitHub, no tag.
* Role shiki `~/w/sh1` (Haswell-EP) did the builds only, as 1127A did: smoke, products, debs, gate, plants,
  heapnode. Keke (Zen 1) and mei (Skylake-SP) ran their checks on the products and debs, relayed through the agent
  session (shiki cannot ssh to mei) and sha256-checked on each host. Job dirs are `~/work/RELEASE-SNAPSHOT-1128A/` on
  all three hosts. They are 1127C's copies via 1127A's copy.sh and this run's subst.sed, which changes head, epoch,
  serial and labels and renames no file. New scripts:
  * keke: hc.sh (whole header_check), run-keke4.sh, g14bs2.sh, g14b3.sh and g14bs3.sh with g14b-tm/, chkgo.sh;
  * mei: gn.sh, run-gn.sh, gn/grepped.py, chk36.sh;
  * mei and keke: cmp13.sh, tails.sh and kcmp.sh masks widened to dates 2[0-8] and ids 112[0-8].

## Steps (jobs in brackets; mei unless "keke"/"shiki")
* 4 header rows:
  * [keke hc-1]: the whole header_check on the PACKAGED headers. That is every unit, including GAPS-K 142, -L 76,
    -M 214 and -N 195, plus every fragment's problems(): GAPS-M's L2/L13/L15 checks and GAPS-N's macro-order sweep,
    -fdump-go-spec repro and C++ -fno-exceptions checks. Results: system 25760 ok, coexist 25760 ok, tree 25760 ok,
    problems FAIL 0, per-unit lists equal.
  * [yb11-2] 900 SAME, diff 0, = 27.3. [yb10-2] 738/6 = 27.3 (ftp-tables order). [yb9-1] diff 20 = the recorded
    2.41 sched_attr family.
  * [hp-2] 104, [hp2-2] 24, [hp3-2] 32: 0 DIFF. [yb6-1], [yb8-1] 0 DIFF. [hp4-1] 14 = syslog names, as 27.3.
  * [dupval-1] 6583 same, diff 0. [dupval-2] 6517 same, diff 0.
  * [keke addstock-1] added 727, not in stock 224, user-namespace-not-in-stock 0.
  * [keke hdrdiff-1] removals vs 27.3's libc6-dev: only the identifiers `__warn_unused_result__` / `__attribute__`
    in 15 headers (GAPS-M L2's fortify-only form), no macro name.
  * Go-dump sweep [gn-1]: K1 above. gn-1's rc is 1 by its own strict test (K1 and K2).
* 5 fixincludes [gi-1]: 0 rewritten (335 headers scanned). Units ok=89 fail=3, as 27.3. `uuid_time64@@UUID_2.40`
  yes.
* 6 Yohane's four units [gn-1], packaged system and coexist headers, stock first. Units 12/12 ok:
  * tsan_platform_linux.cpp with clang++-19 (llvm-19's flags) and with g++;
  * systemd 257 quota-util.c;
  * elogind 255 test-sizeof.c.
  libgo sysinfo.c with Yohane's flags: `_AF_INET _AF_PACKET _ENOTSUP` present on both flavours; grepped names: K2.
  Also as 1127C: [cdiffg14-1] gcc-14 1142 probes, differing 0 (27.3: 2, the L2 strerror_r row, gone with GAPS-M).
  [keke g14m-1] same 10, diff 0. [g14-1] rc 0.
  Non-blocking bootstrap (keke, system flavour, Debian's configure line and dpkg-buildflags,
  DEB_BUILD_MAINT_OPTIONS=hardening=-format; the stock control is the same job without the libc swap, stock 2.41):
  * [g14b-1] and [g14bstock-1] both stopped after 80 s in stage-1 gcc `s-tm-texi`: "genhooks: No place specified
    to document hook TARGET_ASM_OPEN_PAREN". The -dfsg orig ships an 82-byte doc/tm.texi.in stub. Harness.
  * Harness fix g14b-tm/b.sh (tmfix.sed): a later stamp-only `s-tm-texi` recipe appended to gcc/Makefile.in, the
    same on both sides.
  * [g14b-2] and [g14bstock-2] then both built all of stage 1 (prev-gcc, prev-libcpp, prev-libiberty, ...) and
    stopped identically in stage 2 after ~5900 s at `gcc/m2/Make-lang.in:204: doc/m2.info` (Error 1, the same
    -dfsg documentation gap).
  * So there is **no libniji-only stop** up to stage-2 gcc. libstdc++'s configure in that log says yes to both C99
    `<math.h>` checks. Next harness step: also stub the m2 info target, or build with Debian's packaging.
* 7 configure diff [cdiff-1], two sides as 1127C (stock 2.41 and Ubuntu's 2.39-0ubuntu8.12): **still running at
  hand-back** (438 packages, -j 20, started ~11:20Z; 375 done at 13:33Z, ~3.5 packages a minute, so it should end
  near 13:55Z). PENDING JOBS: mei release-snapshot-1128a-cdiff-1. It keeps its result on disk:
  mei `~/work/RELEASE-SNAPSHOT-1128A/keep/cdiff-1/` and run-cdiff2.out.
  * Partial looks on copies of the finished packages' out/ dirs, the live run untouched:
    * [cdpart-1] 112 packages: 9 rows, all libniji-vs-both, all recorded.
    * [cdpart-2] 375 packages, 147659 probes: noisy 5, differing 46, `TWO-SIDE 2.41-only=3 libniji-vs-both=43
      no-s239=0 as241=1`. Control (stockA vs stockB): differing 5.
  * Every differing (package, probe) is in a recorded class:
    * R1: `gl_cv_func_fflush_stdin` / `fclose_stdin`, FUNC_FFLUSH_STDIN, and the derived `ac_cv_func__fseeki64` /
      HAVE_FSEEKO, in coreutils, diffutils, findutils, gettext, gnutls28, grep, gzip, inetutils, libtasn1-6, m4;
    * R4: gnutls28 `gl_cv_func_pthread_rwlock_good_waitqueue` / PTHREAD_RWLOCK_BAD_WAITQUEUE;
    * coreutils `gl_cv_clean_version_stddef`; fakechroot `dlmopen`; L14: p11-kit `HAVE___LIBC_ENABLE_SECURE`;
    * 2.41-only: libsigsegv `sv_cv_host`.
  * **No new row**, and none of GAPS-M's L2-L13/L15/B1 rows appear.
  * 27.3's whole run had libniji-vs-both=209, 2.41-only=2, as241=11 (its log's TWO-SIDE line; its row files are
    gone, see INFORMATIONAL).
  * Next reader: `tail -3 ~/logs/release-snapshot-1128a-cdiff-1.log` on mei for the TWO-SIDE line, and
    `keep/cdiff-1/diff.tsv`. Expected: only the classes above plus those in packages not done at 13:33 (GAPS-M's
    kept list: perl Gconvert D-8.10 / sig_name D-20.1, texinfo EUC-CN, readline build32, diffutils timestamp
    resolution).
* 8 package units:
  * [ybuild-1]: util-linux 43 debs, inetutils 24, npth, gnupg2, libev, keyutils: every line = 27.3.
  * [keke units-1] 15/15; [keke units2-1] 4/4.
  * [cmp13a-1] 19 jobs, 0 differing.
  * [cmp13b-1] 46 jobs, 0 differing but yhc (3 lines): `nijicc C FAIL bits/types.h`. That row fails for all 239
    headers in 27.3 too; bits/types.h is newly shipped (GAPS-M) and joins that known class.
  * [tails-1] 21 SAME. DIFF only yapt (seconds), kstart/rstart-mei (kernel side), sig32 (product label), yhc
    (above) and ystage2cmp-1 (harness, below). [ystage2cmp-2] bad=1, perl failing tests 8 = 8, = 27.3.
* 9 [keke kcmp-1] vs 27.3:
  * start-up user side equal (Zen 1 pX pie0 156,269 instructions, 52 faults; glibc 101,307). Only max and
    kernel-side jitter differ.
  * gaimass: load lines only. pkgdiff: size deltas only, no package missing. install fails=0.
  * [shiki heapnode-1] only #21 fails (as 27.3). [lint-1] rc 0.
* Product and role (shiki):
  * [smoke-sh1-1] SMOKE bad=0. [debs-1] DEBS bad=0.
  * [gate-1] clippy -D warnings all-features, xtask clippy, static, records check, affected: all rc 0.
  * [plants-1] 6 CAUGHT, 0 SURVIVED.

## INFORMATIONAL
* **Copy harness defects found and fixed this run** (1127A's copy.sh copies regular files only and skips logs-*):
  * mei `x/r241` lost its 66 symlinks (stock 2.41's UAPI asm). yb10-1/yb11-1 showed 27/33 false DIFFs, rows
    `asm/types.h: No such file`. Links restored from 1127C's dir; yb10-2, yb11-2, hp-2, hp2-2, hp3-2 rerun = 27.3.
  * ystage2cmp's stock-side input `logs-ystage2-stock` was not copied, so ystage2cmp-1 gave bad=4. Copied from
    1127C; ystage2cmp-2 bad=1 = 27.3.
  * Next copier: copy symlinks (`find -type l`) and the logs-* inputs a job reads.
* 27.3's configure-diff result files (mei `/mnt/zram/claude/release-snapshot-1127c/cdiff-1`) were swept from RAM
  before this run. Only their summary line survives in its job log: `TWO-SIDE 2.41-only=2 libniji-vs-both=209
  no-s239=0 as241=11`. So the comparison is by class and count. This run keeps its own files on disk: mei
  `~/work/RELEASE-SNAPSHOT-1128A/keep/` (summary.txt, diff.tsv, per-package out/ tsv), plus keep-hc/ on keke and
  keep-gn/ on mei.
* Evidence jobs with rc != 0 by design, not in JOBS: gn-1 (K1, K2), yb9-1, yb10-1/-2, yb11-1, hp4-1, hdrdiff-1,
  ystage2cmp-1, keke g14b-1, keke g14bstock-1, shiki heapnode-1, and the mei jobs whose rc 1 equals 27.3's
  (dlcd, drp, drp-ref273, fp, y14, y14r, yhc).

## Exact next step
Coordinator:
1. Cut snapshot 2026-11-28.1 from keke `~/release-staging/snapshot-20261128.1/`.
2. Tell Yohane to retry gcc-14 (libgo's AF_*/ENOTSUP), llvm-19, systemd and elogind.
3. Brief HEADERS-STAGE2-GAPS-O with K1 and K2, and with the sweep widened to the multiarch headers.
