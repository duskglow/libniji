# RELEASE-SNAPSHOT-1129A: snapshot validation of 545809dec (serial 2026-11-29.1: DLSYM-LONG-NAMES-2 #29, HEADERS-STAGE2-GAPS-Q)

PENDING JOBS (mei release-snapshot-1129a-cdiff-2, the configure diff; partial check below): every other blocking
step passes on 545809dec. #29: the long-name probe (4096, 5000, 20000, 1 MiB names) gives stock's answer on every
dlsym/dlvsym line and the same dlerror lengths; libgccjit test-long-names, test-threads and test-combination pass on
stock, under libniji's ld.so (ldpath) and with the system flavour installed in the root (the run DLSYM-LONG-NAMES left
open); the 28.2 controls fail both (names cut, tests abort rc 134). Header rows: whole header_check 26835/26835 on
system, coexist and tree (28.2: 26098), problems 0; GAPS-Q's own layout probe on the packaged headers 10/10 SAME.

## State
* Branch `task/release-snapshot-1129a` = origin/next 545809dec + handoff/ only (plants list, this note, the json).
* Head: `545809dec81833b561eab718d2f4c9a06e960237` "Merge task/release-snapshot-1128b into next", committed
  2026-11-29T00:39:40Z (epoch 1795912780). First-parent since 28.2 (1df640847): headers-stage2-gaps-q (caf892d79),
  regen c6629b1de, dlsym-long-names-2 (92ca47f0b), regen c6d2c5a03, release-snapshot-1128b (545809dec).
* Serial **1** (no 2026-11-29 snapshot). System `2.39+niji20261129.1-1`, coexist `0.0~snapshot20261129.1+545809dec818`;
  both sort above 28.2's (`dpkg --compare-versions`).
* **Staged** on keke `~/release-staging/snapshot-20261129.1/` (stage-2: 9 debs, SHA256SUMS, MANIFEST). Not published,
  nothing to GitHub, no tag.
* Role shiki `~/w/sh1` (Haswell) built products and debs (smoke-sh1-1, debs-1), ran gate-1, plants-1, heapnode-1.
  mei (Skylake-SP) and keke (Zen 1) ran their 1128B checks on those products, relayed (shiki and mei have no
  host-to-host ssh: relay.sh on the coordinator side, artefact first, .sha last; keke pull.sh from mei as 1128B).
* Job dirs `~/work/RELEASE-SNAPSHOT-1129A/` on mei, keke (copy3.sh from each host's 1128B dir: rsync -a, links mei
  88 = 88, 12 broken = 1128B's 12, 55 logs-* dirs) and shiki (1128B's mei scripts). Inputs `~/work/rs1129a-in/`
  (subst.sed, copy3.sh). New: run-role2.sh (shiki: smoke-sh1 label, tree.tgz), run-cdiff3/4/5.sh + cdiff-z.sh (results on disk,
  `/mnt/raid/claude/release-snapshot-1129a/cdiff/`, outside the private home so unshared roots read it), cdpart2.sh,
  dl29/ (DLSYM-LONG-NAMES' run.sh/gen.py/dlprog.c/useprog.c + jitsys.sh + hook6.sh), stq/ (GAPS-Q's stprobe.c on
  packaged headers), run-keke5.sh, kcmp2.sh/cmp132.sh/tails2.sh/cmp13-b2.list (masks widened to the 29th).

## Steps (results; every compared job = 28.2 unless said)
* 4 header rows: [keke hc-2] above. [mei] hp-1 104, hp2-1 24, hp3-1 32, yb6/7/8/11 0 DIFF; yb10 738/6 (ftp
  order), yb9 diff 20 (2.41 sched_attr family), hp4 14 (syslog names): all = 28.2. dupval-1 6583/0, dupval-2 653/0.
  [stq-2] GAPS-Q stprobe stock vs system and coexist packaged headers, C gnu17 -O0/-O2, c11, C++ gnu++17/c++11: 10
  SAME (stq-1: my script missed the coexist multiarch dir; not a product finding). [fm-1] 20086 units, bad=0, COMPILE
  83 (sys/vm86.h). [gn-1] ORDER 0, GREPPED-MISSING 19 (GAPS-O ruling item), nameonly 727 -> 689; rc 1 as 28.2.
  [keke hdrdiff-1] 10 headers lose names: leaked <stdint.h>/<endian.h>/<sys/select.h> macros in netinet/ip.h,
  net/route.h, netpacket/packet.h, net/ppp_defs.h, utmpx.h (GAPS-Q leg 1's leak fixes); rmprobe.sh: stock defines
  none of the 10 sampled names in those headers (20/20 stock=no). [addstock-1] user-namespace-not-in-stock 0.
* 5 [gi-1] 0 rewritten (244, 335 scanned); units 89/3 as 28.2.
* 6 [yl-1] llvm-19 vfprintf_internal.h users 12/12 ok. [ysd-1] systemd test-nss-hosts.c stock/coexist/system ok.
  [dl29-1] + [jit-1] above; controls dl29-ref282-1, jit-ref282-1. Only dlopen of a 5000-byte name differs in text
  (stock `File name too long`, libniji `No such file or directory`: DLSYM-LONG-NAMES' open item, both refuse).
  1128B's step-6 units: keke units-1, units2-1, g14m-1 SAME; cdiffg14-1 1142 probes, differing 0.
* 7 [cdiff-2] running (438 packages, -j 20; results on disk in /mnt/raid/claude/release-snapshot-1129a/cdiff/cdiff-2,
  scratch in RAM via cdtool/configure-diff/cdiff-z.sh CDIFF_TMPDIR). cdiff-1 (whole run dir on the RAID) was stopped
  after 25 packages: disk-bound, 1.1 packages/min (disks 64-87% busy, CPU 88% idle; 22 G scratch, 37 M results).
  [cdpart-1] (cdpart3.sh, on disk) the first 29 finished packages: 4730 probes, differing 0, TWO-SIDE all 0.
  cdiffg14-1: 1142 probes, differing 0. run-cdiff5.sh's keep copy step did not survive (jobrun leftovers); the results
  are in the run dir on disk already.
* 8 ybuild-1 bad=0; cmp13a-1 18 jobs, differing 0 but roots (4 work-dir path lines); cmp13b-1 46 jobs differing 0;
  tails-1 21 SAME, DIFF yapt (seconds), startup/startup215-mei (glibc faults_max 51 -> 50), kstart/rstart-mei,
  sig32 (label). Every mei rc = 28.2's (rccmp.py: 86 same; new jobs only dl29/jit/stq).
* 9 [keke kcmp-1] smoke (download rate), startup pX pie0 156365 -> 156369 instructions (+4), faults 52 = 52, time
  median 167313 =; p215 equal; gaimass (load), units SAME, pkgdiff/install/stage (dates, paths). heapnode-1: only
  find_over_200000_entries_bounds_its_address_space (#21). lint-1 0. g14b-1/g14bstock-1 (gcc bootstrap, non-blocking): stopped at hand-back after 2 h (28.2: 1 h 42 min), not compared.
* Role: smoke-sh1-1 bad=0, debs-1 bad=0, gate-1 rc 0, plants-1 6 CAUGHT 0 SURVIVED.

## INFORMATIONAL
* jobrun ends its parent's other waiting subshells ("Terminated" in run-*.out, as 1128B): run-yu's fm-1/yl-1/ysd-1
  and run-dl29's dl29-1/jit-1 started by hand on the same inputs. keke's first chain-keke-pre had no tree.tgz
  (pull.sh never pulls it): smoke-keke-1, gaimass-1, hc-1, stage-1 failed on the missing file; -2 reruns.
* hc's unit count (26835) is not GAPS-Q's own header_check count (27285 in its handoff); not investigated.

## Exact next step
When cdiff-2 ends: `tail -3 ~/logs/release-snapshot-1129a-cdiff-2.log` on mei, then
`python3 -I ~/work/RELEASE-SNAPSHOT-1129A/cmprows.py /mnt/raid/claude/release-snapshot-1129a/cdiff/cdiff-2/diff.tsv
~/work/RELEASE-SNAPSHOT-1128B/keep/cdiff-1/diff.tsv /mnt/raid/claude/release-snapshot-1129a/cdiff/cdiff-2/pkgs`:
no NEW row outside R1/R4/the recorded classes -> cut snapshot 2026-11-29.1 from keke's staging dir; tell Yohane #29
is in it.
