# RELEASE-SNAPSHOT-1202A: snapshot 2026-12-02.1 of 10d81ffb2, its .dsc also built with Debian's own rustc-web

Branch `task/release-snapshot-1202a`. Snapshot head `10d81ffb254194c9520149fad32d24553a0120f4` (origin/next at the
start: DSC-DEBIAN-RUSTC-BUILTINS's fix D-X.186, SYSINFO-NULL-EFAULT, MQ-OPEN-CLOEXEC), serial **2026-12-02.1**,
previous 1201.3 (`~/w/.scratch/RELEASE-SNAPSHOT-1201C/st013`; A-28/A-29 are in next's allowed.toml). Role mei:~/w/s1
(Skylake-SP). State dir `~/w/.scratch/RELEASE-SNAPSHOT-1202A/st021`; scripts there (kit.sh, lint.sh, hosts.toml,
start.sh, status.sh, the role kit's debs.sh, debs-web-in.sh and debs-web-user.sh as installed, debs-attempt1-stamp.json).
Kits: mei `~/work/snap-20261202.1-role`, mei `~/work/snap-20261202.1`, keke `~/work/snap-20261202.1`, copied from the
1201.3 kits (mismatches 0, lint 0 each; lint forbids faad8ee91 and 915c1dde6).

## Decisions in force
* Coordinator note 03:00Z (owner ruling #9083): for this snapshot (Yohane blocker fix, item 3b) cdiff does not hold
  publication. Hand back `COMPLETE: snapshot-ready at <sha> (cdiff pending)` once every other step passed, no FAIL or
  unexplained NEW, staged; cdiff left running detached.
* Step 3 (blocking) lives in the role kit's `debs.sh` (kit only, not in the repo; no steps.toml change): a second
  clean, offline (`unshare -n`, uid 1000, no home) trixie buildd root with `rustc-web`/`cargo-web` from the LAN mirror,
  started in the background beside the rustup root, so it adds no wall time to the step. dpkg-buildpackage -b from
  the same .dsc must give rc 0 and 9 .debs, and per .deb no ELF file or archive may hold `__cpu_model`,
  `__cpu_features2` or `__cpu_indicator_init` (symtab or dynsym), an `x86.c.o` archive member, or an `.init_array`
  size other than the rustup .dsc build's same file (libc6-dbg's build-id-named files: as a multiset), else `bad=1`.
  Its lines are `WEB: ...`, not result lines, so they add no compared lines. Those .debs are a proof only: not
  staged, not compared byte for byte.
* debs attempt 1 (`snap-20261202-1-debs-1`, rc 1) failed on my check, not the build: libc6-dbg's `.debug` files are
  named by build-id, which differs between toolchains, so a by-path comparison paired different files (16 lines).
  The value multisets were equal (25 none, 1 x 8 bytes on both sides). Fixed to compare build-id files as a multiset,
  tested on attempt 1's tables (0 differences in all 9), stamp moved aside, rerun as attempt 2 (rc 0).

## Results
* Step 2 (`snap-20261202-1-debs-2`, mei, root 02:47:59-03:14Z): rustup 1.95.0 root (gcc 14.2.0, binutils 2.44),
  dpkg-buildpackage rc 0, build.sh system/coexist rc 0, **9 of 9 .debs byte-identical** (`ROOT: identical=9`); the
  same 18 sha256 as attempt 1 (two independent root builds agree). check-system, check-symbols, check: PASS; DBG 25 of
  25. These are the staged .debs (libc6 `444ef21ca49059fe...`).
* Step 3 (same job, second root): rustc-web/cargo-web **1.96.0+dfsg1-1~deb13u1+b1** (`rustc 1.96.0 (ac68faa20
  2026-05-25)`), its compiler_builtins' C object with start-up code: `x86.c.o`; interfaces `lo` only;
  dpkg-buildpackage **rc 0, 9 .debs**; each `xtask so` logged `x86.c.o left out: it holds .init_array.90` for libc,
  libresolv, libm (both flavours). `WEB: 9 of 9 rustc-web .debs pass the product check`: per deb cpu-model=0,
  x86.c.o=0, init_array-differs=0 (products: libc-bin 11, libc-dev-bin 1, libc-l10n 0, libc6-dbg 26, libc6-dev 22,
  libc6 14, locales 0, niji6-dev 23, niji6 14). The per-file tables are in the role kit `debs/web/*.txt`.
* Source files (sha256): `niji_2.39+niji20261202.1-1.dsc` 6f4a1abc94dacad9a2374cd46e690beba26ea202e14996b8fb71c8b0d49d5b07,
  `niji_2.39+niji20261202.1.orig.tar.xz` 4708dd7665c11874f186f9e83b5c7088313447571c9050127eab7d05208f73c1,
  `niji_2.39+niji20261202.1-1.debian.tar.xz` 8b25840af1509c40b6ec92c8e036142a9cc6d1ed5ba5ec9375972f8bc14c80bc.
* Staged (step stage, 03:37Z) on keke `~/release-staging/snapshot-20261202.1/`: 14 files (9 .debs, 3 source files,
  MANIFEST, SHA256SUMS), `sha256sum -c` 12 OK.
* allowed.toml A-30 (own commit): startup215-zen1/rstart-zen1 median spread, 16 lines.
* Verdict at 05:06Z (state st021, with A-30): `NOT-READY: cdiff, g14b, g14bstock`; steps 111 pass, 0 fail, 3 not
  run; differences 3 new (the three gone-step lines of the steps still running), 20 recorded (A-24 x4, A-30 x16).
  Done-fail steps with rc equal to 1201.3's count as pass (heapnode, fp, yhc, y14, ... as in 1201C).
* Final verdict 05:18Z: `NOT-READY: cdiff`; 113 pass, 0 fail, 1 not run; 1 new (cdiff gone-step: not run yet), 20
  recorded. g14b and g14bstock ended rc 1 as at 1201.3 (pass: rc == prev). Handed back `COMPLETE: snapshot-ready at 10d81ffb2 (cdiff pending)` (ruling #9083); cdiff (mei) and the local driver left running.

## Exact next step
Once `~/bin/jobwait snap-20261202-1-g14b-1 snap-20261202-1-g14bstock-1` (keke) has ended, and the driver has
fetched them (`sh ~/w/.scratch/RELEASE-SNAPSHOT-1202A/status.sh`; if the driver is gone, `sh start.sh` again; it is
idempotent), run from this worktree:
`python3 -I tools/snapshot/validate.py verdict --state ~/w/.scratch/RELEASE-SNAPSHOT-1202A/st021`.
Under ruling #9083, a first line of `NOT-READY: cdiff` with no FAIL and no NEW line except cdiff's means
`COMPLETE: snapshot-ready at 10d81ffb2 (cdiff pending)`. Look only at g14b/g14bstock FAIL or NEW lines (1201C: both
rc 1 there, equal to prev). Run the same command again after cdiff ends for its NEW lines.

## Open (optional, for later stories)
* Making step 3 its own steps.toml step (it is a kit change today; the next snapshot copies this kit and keeps it).
* As 1201C noted: start-up counts, gate and plants measure the role host's build of the head, not the staged debs.

## Not to redo
Kits, both root builds (step 2 and step 3), staging.
