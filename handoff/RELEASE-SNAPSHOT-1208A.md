# RELEASE-SNAPSHOT-1208A: snapshot 2026-12-08.1 of eb631ebb9 (Yohane's 12-06/12-08 blockers) - WORKING STATE

Branch `task/release-snapshot-1208a`. Snapshot head `eb631ebb95a7791be12475cb50175eae9aebb9e8` (origin/next at the
start; carries d50b54c59 HEADERS-ALWAYS-INLINE-BITS-POLL, 4ad1448ab HEADERS-STATX-KERNEL, 74f575d95
HEADERS-SYS-SYSCALL-UNCOND, a9da2c180 PTHREAD-STACK-RLIMIT-ONCE, 0f23fbb35 LDCONFIG-QUIET, ca6ed93a3
CDIFF-RERUN-ON-SIGNAL). Serial **2026-12-08.1**, previous 2026-12-03.2 (state
`~/w/.scratch/RELEASE-SNAPSHOT-1203B/st032`, final SNAPSHOT-READY). Role mei:~/w/s1 (Skylake-SP).
Scratch `~/w/.scratch/RELEASE-SNAPSHOT-1208A`: kit.sh, lint.sh, hosts.toml, start.sh, status.sh, waitstep.sh,
waitsteps.sh (1203B's with story, serial, head, previous and forbidden heads changed), state dir `st081`,
debs-summary.txt, probes/ (probes.sh + src), probes-prev.txt (12-03.2 debs), probes-new.txt (12-08.1 debs),
verdict-interim-1.txt. Kits: mei `~/work/snap-20261208.1-role`, mei `~/work/snap-20261208.1`, keke
`~/work/snap-20261208.1` from the 12-03.2 kits: mismatches 0, lint 0 (lint forbids c17149fb3 and 9ee980d0d).

## Decisions in force
* cdtool: the repo's handoff/configure-diff/ rsynced into the mei kit's cdtool/configure-diff/; run-cdiff2.sh points
  at cdiff.sh (was cdiff-z.sh; original in mei ~/work/RELEASE-SNAPSHOT-1208A/run-cdiff2.sh.orig). lint.sh does not
  scan test_rerun.py, testdata and signals.py: their only hits were docstring prose naming earlier stories.
* Release notes (1da18e4bb): 12-03.2's published notes added; 26 fragments that 12-03.2's commit held and a published
  section describes were removed (ef3daac16 precedent); 5 kept (no published section describes them):
  ICONV-LIST-ALIASES-2, NL-LOCALE-NAME-ABI, THREAD-CREATE-COST-2, UNWIND-EXIT-COST-2, XTASK-SO-PRODUCT-CACHE (report
  as informational). The 7 newer fragments are 12-08.1's. `~/work/release-notes-pending/` emptied (file in scratch).
* The role tree stays at eb631ebb9 until role steps end: they HAVE ended (gate, plants pass; heapnode rc 101, fp rc 1:
  the same rcs as 12-03.2). The role tree may now be synced to the branch for the branch gate.

## Results so far
* smoke 527 s, source 119 s, debs 2782 s, relay: rc 0. Debs: ROOT .dsc build debs=9, build.sh debs=9, identical=9;
  NMU rc 0 suffixed=7 plain-version=2; SRC 18 of 18 ok (plain: 7 system `Source: niji` / 2.39+niji20261208.1-1, niji6
  and niji6-dev `Source: niji (2.39+niji20261208.1-1)` / 0.0~snapshot20261208.1+eb631ebb95a7; binNMU: 5 amd64 system +
  niji6/-dev `Source: niji (2.39+niji20261208.1-1)` with +0yohane1, locales and libc-l10n `Source: niji` plain
  version); REPREPRO unstable rc=0 9 entries, excalibur rc=0 9 entries; WEB rustc 1.96.0, mmdebstrap rc 0, 9 of 9
  pass, layout `WINDOW-BIN-BYTES ok`, windows per mode as 12-03.2; check-system, check-symbols, check RC 0; DBG 25 of
  25; DEBS bad=0. Source sha256: .dsc d3fb0b672cd14be010717c3d5a31dc0fc9236041234598225390b85f0f8badc7, orig
  70d8c17fff2d2fa17dbe46995da88da7ff714e451a6b658ffe81cc5344ab08c9, debian
  994707e2e965cfa932334b4fe91efd7e29bac3295b382c06a0d77d7eb9cd324f.
* Probes (step 2), all on the 12-08.1 system debs, dynamic (extracted loader) + static + stock reference: all rc 0.
  p1 `__always_inline` -Wall -Werror ok; p2 <poll.h> then <bits/poll.h> ok (POLL* values = stock); p3 statx fields;
  p3b linux/stat.h first, p3c after, p3d a newer kernel member (stx_atomic_write_unit_min added to a copy of the host's
  6.8 linux/stat.h) ok; p4 `#define SYS_futex 999999` then <sys/syscall.h> prints 202; p5 pthread_create x4 under a
  seccomp filter killing prlimit64/getrlimit ok. On 12-03.2's debs p1 p2 p3b p3c p3d p4 failed and p5 dynamic was
  killed (rc 159): the probes catch the defects.
* Wall: admitted 09:13Z, driver 09:20Z. Tool calls so far about 85.

## Exact next step
1. Wait for the remaining steps: `sh ~/w/.scratch/RELEASE-SNAPSHOT-1208A/waitsteps.sh stage install ...` or poll
   `sh status.sh` (driver gone: `sh start.sh`, idempotent). cdiff may run on after the rest (owner #9083).
2. `python3 -I tools/snapshot/validate.py verdict --state ~/w/.scratch/RELEASE-SNAPSHOT-1208A/st081`; look only at
   FAIL and NEW lines; explain each NEW in tools/snapshot/allowed.toml (own commit, next free A-id, serial-scoped).
3. Sync the role (`bash ~/src/liella-ops/tools/sync_role.sh --story RELEASE-SNAPSHOT-1208A --base origin/next
   <worktree> mei s1`), branch gate `release-snapshot-1208a-gate` (affected --run) after precheck; no plants (no
   code).
4. Check staging on keke `~/release-staging/snapshot-20261208.1/` (sha256sum -c), report json, hand-back.

## Not to redo
Kits, cdtool copy, role steps (smoke, source, debs, gate, plants), probes, release notes.
