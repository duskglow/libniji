# RELEASE-SNAPSHOT-1128B: snapshot validation of 1df640847 (serial 2026-11-28.2: HEADERS-STAGE2-GAPS-O, -P)

PENDING JOBS (mei release-snapshot-1128b-cdiff-1, the configure diff: 346 of 438 packages done at 23:57Z, no new
class): snapshot-ready at 1df640847f9fb43231aa84e45a183b3f334fcd3a. Every other blocking step passes. Yohane's two
units compile with the package's own flags on both flavours' packaged headers. llvm-19's four
vfprintf_internal.h users: 12/12 ok (28.1: 8 FAIL). systemd 257's test-nss-hosts.c in a meson-configured tree: 3/3 ok
(28.1: 2 FAIL). GAPS-P's fnmacro sweep on the packaged headers: 0 in its class (20086 units per flavour). Go-dump sweep:
ORDER 0 (28.1: 5). The whole header_check: 26098/26098 on system, coexist and tree, problems 0. dupval 0, fixincludes
0 rewritten. Package jobs equal 28.1.

## State
* Branch `task/release-snapshot-1128b` = origin/next 1df640847 + handoff/ only (plants list, this note, the json).
* Head under validation: `1df640847f9fb43231aa84e45a183b3f334fcd3a` "Merge task/headers-stage2-gaps-p into next",
  committed 2026-11-28T20:06:07Z (epoch 1795896367). DLSYM-LONG-NAMES-2 had not landed: no dlsym proof. First-parent
  log since 28.1 (051f93be2): headers-stage2-gaps-o (1d2974a85), regen 1b1b11005, release-snapshot-1128a (f0c1efbf5),
  headers-stage2-gaps-p (1df640847).
* Serial **2** (28.1 exists). Versions: system `2.39+niji20261128.2-1`, coexist `0.0~snapshot20261128.2+1df640847f9f`;
  both sort above 28.1's (`dpkg --compare-versions`).
* **Staged** on keke `~/release-staging/snapshot-20261128.2/`: 9 debs, SHA256SUMS (9 OK), MANIFEST. Not published, nothing
  to GitHub, no tag.
* Role mei `~/w/s1` (Skylake-SP) built the products and debs and ran the mei checks; keke (Zen 1) pulled them
  (keke `pull.sh`, sha256-checked on arrival). Shiki unused.
* Job dirs `~/work/RELEASE-SNAPSHOT-1128B/` on mei and keke, made by `copy2.sh` (in `~/work/rs1128b-in/`) from 1128A's:
  rsync -a, so symlinks (mei 88 = 88) and all logs-* inputs are kept; 1128A's outputs and *.sha files are not copied;
  every *.sh outside logs-* rewritten by subst.sed (head, epoch, serial, -ref273 -> -ref281, labels, role w/sh1 -> w/s1).
  New this run: mei `yu/` (pkgsrc2.sh = tools/pkgsrc_root.sh + a NIJI_DEBS copy-in line; hook-llvm.sh, hook-sd.sh, yl.sh,
  fm.sh), run-yu.sh, cdg14-2.sh; keke pull.sh, run-keke4b.sh (g14b3/g14bs3, the s-tm-texi fix 1128A used for g14b-2).

## Steps (mei unless "keke")
* 4 header rows: [keke hc-1] the whole header_check (GAPS-O's and -P's fragments and units included) on the packaged
  headers: system, coexist and tree 26098/26098 ok (28.1: 25760), problems FAIL 0. [hp-1] 104, [hp2-1] 24, [hp3-1] 32,
  [yb6-1], [yb7-1], [yb8-1], [yb11-1] 900: 0 DIFF; [yb10-1] 738/6 (ftp-tables order), [yb9-1] diff 20 (the recorded 2.41
  sched_attr family), [hp4-1] 14 (syslog names): all = 28.1. [dupval-1] 6583 same, diff 0; [dupval-2] 653 same, diff 0
  (headers/dup-listed.tsv is 687 lines now, 3794 at 28.1: GAPS-O ebb39f42c removed the dup-listed rows).
  * [fm-1] GAPS-P's fnmacro_sweep.py on the packaged headers (multiarch merged), class only: 20086 units per flavour,
    0 EXTRA/DROPPED, rc 0; the 83 COMPILE lines are all sys/vm86.h (stock refuses x86-64; GAPS-P's noted non-class line).
  * Go-dump sweep [gn-1], 1458 units per flavour (multiarch): ORDER 0 (28.1: 5, K1 OPEN_TREE_CLOEXEC, fixed by GAPS-O).
    libgo grepped names missing 19 (28.1: 36): sizeof_ of reserved or kernel-shared types only (`__FILE`, `__fpos_t`,
    `__fpos64_t`, `__once_flag`, `__pthread_*slist*`, 7 `__ptrace_*`, `_fpreg`, `_fpx_sw_bytes`, `_xsave_hdr`, `_xstate`,
    `_ymmh_state`, `prctl_mm_map`), GAPS-O's ruling item; the 12 net/route.h names and the 5 public sizes are there now.
    gn-1's rc is 1 by its strict GREPPED test, as at 28.1.
  * [keke hdrdiff-1] vs 28.1's libc6-dev: removals only the reserved identifier `__NIJI_D_anon_IPPORT_RESERVED` in 8
    netinet/ and resolv.h headers; no macro name removed. [keke addstock-1] user-namespace-not-in-stock 0.
* 5 fixincludes [gi-1]: 0 rewritten (244 and 335 headers scanned); units ok=89 fail=3, as 28.1; uuid_time64@@UUID_2.40.
* 6 Yohane's units, stock first, then the packaged system and coexist flavours; each with a 28.1 control:
  * [yl-1] llvm-toolchain-19 1:19.1.7-3's four users of printf_core/vfprintf_internal.h (stdio/generic fprintf, printf,
    vfprintf, vprintf.cpp), clang++-19 with the flags of printf.cpp's line in Yohane's log (overlay mode,
    LIBC_COPT_STDIO_USE_SYSTEM_FILE, -O3 -std=gnu++17 -Werror): 12/12 ok. Control [yl-ref281-1] on 28.1's debs: stock
    4 ok, libniji 8 FAIL with Yohane's `vfprintf_internal.h:50: error: expected ')'`.
  * [ysd-1] systemd 257.13-1~deb13u1 configured with meson in a trixie root holding its build dependencies, object of
    src/test/test-nss-hosts.c from compile_commands.json: stock ok, coexist (niji-gcc) ok, system (debs swapped in) ok.
    Control [ysd-ref281-2]: stock ok, coexist and system FAIL, `invalid use of undefined type 'const struct
    gaih_addrtuple'`.
  * 1128A's step-6 units: [gn-1] 12/12 (tsan_platform_linux.cpp clang++-19 and g++, quota-util.c, test-sizeof.c),
    libgo `_AF_INET _AF_PACKET _ENOTSUP` both flavours; [keke units-1] 15/15, [keke units2-1] 4/4, [keke g14m-1] same
    10 diff 0; [cdiffg14-2] gcc-14 1142 probes, differing 0 (= 28.1).
* 7 configure diff [cdiff-1]: two sides as 1128A (stock 2.41 and Ubuntu's 2.39-0ubuntu8.12), 438 packages, started ~21:55Z
  behind the slot queue; **still running at hand-back** (346 done at 23:57Z, ~3 a minute, so it should end near
  00:25Z). It keeps its result on disk (run-cdiff2.sh): mei `~/work/RELEASE-SNAPSHOT-1128B/keep/cdiff-1/` and
  `keep/cdiff-1-out.tgz`.
  * [cdpart-1] 60 packages, 0 differing. [cdpart-2] 346 packages, 137356 probes: noisy 5, differing 46,
    `TWO-SIDE 2.41-only=1 libniji-vs-both=45 no-s239=0 as241=1`; control (stockA vs stockB) differing 5.
  * Row by row against 28.1's complete result (1128A keep/cdiff-1/diff.tsv, 100 rows; `cmprows.py`, same packages):
    44 of the 46 (package, probe) rows are 28.1's. The other 2 are recorded class R4
    (`gl_cv_func_pthread_rwlock_good_waitqueue` / PTHREAD_RWLOCK_BAD_WAITQUEUE): in libunistring this run, in
    gnutls28 at 28.1 (that probe times threads, so which package hits it varies). **No new class.**
  * 28.1's whole run: `TWO-SIDE 2.41-only=3 libniji-vs-both=97 no-s239=0 as241=11`.
  * Next reader: `tail -3 ~/logs/release-snapshot-1128b-cdiff-1.log` on mei for the TWO-SIDE line, then
    `python3 -I ~/work/RELEASE-SNAPSHOT-1128B/cmprows.py ~/work/RELEASE-SNAPSHOT-1128B/keep/cdiff-1/diff.tsv
    ~/work/RELEASE-SNAPSHOT-1128A/keep/cdiff-1/diff.tsv /mnt/zram/claude/release-snapshot-1128b/cdiff-1/pkgs`: a NEW
    row outside R1/R4/the recorded classes stops the snapshot.
* 8 [ybuild-1] bad=0, = 28.1 (util-linux, inetutils, npth, gnupg2, libev, keyutils). [cmp13a-1] 19 jobs, 0 differing
  but roots (4 lines: the work-dir path the mask spells differently). [cmp13b-2] 46 jobs, 0 differing. [tails-1] 20 SAME;
  DIFF only yapt (seconds), ystage2cmp (bad=1 = 28.1's final ystage2cmp-2; 28.1's -1 had bad=4), startup-mei /
  startup215-mei (glibc's faults_max 50 -> 51 only), kstart/rstart-mei (kernel side only), sig32 (product label).
* 9 [keke kcmp-2] vs 28.1: start-up user side equal (Zen 1 pX pie0 156,365 instructions, 52 faults; max +1), smoke
  (download rate), gaimass (load), hc (unit count), pkgdiff (no package missing), install fails=0. [heapnode-1] only
  find_over_200000_entries_bounds_its_address_space fails (#21, as 28.1). Every mei job's rc equals 28.1's (lint-1 0).
  Non-blocking gcc-14 bootstrap: keke [g14b-1] and its stock control [g14bstock-1] (g14b3/g14bs3, the s-tm-texi fix) both built stage 1 and stopped identically in stage 2 (`bootstrap stopped rc=2`, the -dfsg documentation gap), as 28.1 g14b-2: no libniji-only stop.
* Role: [smoke-s1-1] SMOKE bad=0, [debs-1] DEBS bad=0, [gate-1] clippy, xtask clippy, static, records check, affected:
  all rc 0; [plants-1] 6 CAUGHT, 0 SURVIVED.

## INFORMATIONAL
* run-yu.sh's waiting subshells ended when its first job ended (the "Terminated" lines seen in 1128A's .out files
  too: jobrun ends its leftovers); fm-1, yl-1 and ysd-1 were then started by hand on the same inputs.
* cdiffg14-1 NODATA: its root's first try failed (`chroot: failed to run command 'sh': Permission denied` in
  mmdebstrap.log), the retry produced no probes; cdiffg14-2 (same command) gave 1142 probes, differing 0.
* kcmp-1 rc 2: kcmp.sh needs bash (process substitution); kcmp-2 ran it with bash. cmp13b-1 compared -ref273 labels
  (cmp13-b.list is not a .sh, so subst.sed did not rewrite it); cmp13b-2 used -ref281.
* hook-sd.sh's coexist side first failed on `selinux/selinux.h` (niji-gcc searches only the coexist tree):
  `-idirafter` the stock dirs added for the package's other libraries (ysd-ref281-1 superseded by -2).

## Exact next step
Coordinator: once cdiff-1 has ended with no NEW row outside the recorded classes (the cmprows command above):
1. Cut snapshot 2026-11-28.2 from keke `~/release-staging/snapshot-20261128.2/`.
2. Tell Yohane to retry llvm-19 and systemd 257 (stage 2).
3. Rule GAPS-O's open item (the 19 reserved/kernel-shared `sizeof_*` names libgo's grep pattern still misses).
