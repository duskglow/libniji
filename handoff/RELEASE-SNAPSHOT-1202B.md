# RELEASE-SNAPSHOT-1202B: snapshot 2026-12-02.2 of 12bd93dce, the foreign-compiler layout fix for Yohane's .dsc build

Branch `task/release-snapshot-1202b`. Snapshot head `12bd93dcea43ab2034ff3d0ab5fc464108691a91` (origin/next at the
start: DSC-LAYOUT-FOREIGN-COMPILER's fix D-X.188), serial **2026-12-02.2**, previous 2026-12-02.1
(`~/w/.scratch/RELEASE-SNAPSHOT-1202A/st021`, cdiff fetched; A-31/A-32 are in next's allowed.toml). Role mei:~/w/s1
(Skylake-SP). State dir `~/w/.scratch/RELEASE-SNAPSHOT-1202B/st022`; scripts there (kit.sh, lint.sh, hosts.toml,
start.sh, status.sh), interim verdicts `verdict-interim-*.txt`. Kits: mei `~/work/snap-20261202.2-role`, mei
`~/work/snap-20261202.2`, keke `~/work/snap-20261202.2`, copied from the 12-02.1 kits as 1202A left them (role kit
with step 3 in `debs.sh`); mismatches 0 and lint 0 on each (lint forbids 10d81ffb2 and faad8ee91). Tools copied
to `~/work/RELEASE-SNAPSHOT-1202B/tools` on mei and keke. No kit or repo change was needed.

## Decisions in force
* Owner ruling #9083: cdiff runs after publication for a Yohane-blocker snapshot. Handed back
  `COMPLETE: snapshot-ready at 12bd93dce (cdiff pending)` once every other step passed with no FAIL and no NEW line
  other than cdiff's gone-step line; cdiff (mei) and the local driver were left running.

## Results
* Step 2 (`snap-20261202-2-debs-1`, mei): rustup 1.95.0 root, dpkg-buildpackage and build.sh (both flavours):
  `ROOT: .dsc build debs=9, build.sh debs=9`, **`ROOT: identical=9`**. check-system, check-symbols (4499 symbol lines,
  14 libraries), check (coexist): PASS; DBG 25 of 25. These are the staged debs (libc6 `4a91889c7c918d34...`).
* Step 3 (same job, second root): rustc-web/cargo-web **1.96.0+dfsg1-1~deb13u1+b1** (`rustc 1.96.0 (ac68faa20
  2026-05-25)`); mmdebstrap rc 0; dpkg-buildpackage **rc 0, 9 debs**; `WEB: 9 of 9 rustc-web .debs pass the product
  check` (each cpu-model=0, x86.c.o=0, init_array-differs=0; products libc-bin 11, libc-dev-bin 1, libc-l10n 0,
  libc6-dbg 26, libc6-dev 22, libc6 14, locales 0, niji6-dev 23, niji6 14). Layout (both flavours):
  `layout: WINDOW-BIN-BYTES ok: 9 window bins, 4 start-up data bins and the start-up data clusters within their
  budgets`, `windows per mode (release, count/budget): float 1/1 fork 2/2 locale 2/2 localtime 2/2 localtime_mktime
  2/2 mktime 0/0 rebind 0/0 strings 0/0 tool 2/2 true 1/1`; no WINDOW-COUNT REPORT line (the count is within budget
  with this compiler) and no BROKEN line. Log: mei `/mnt/zram/claude/snap-20261202.2-role/debs-web/out/`.
* Source files (sha256): `niji_2.39+niji20261202.2-1.dsc` 21f94a7c93c1882566436af7ab30631df949e5f6ec200bbbd6f7d45576ed9623,
  `niji_2.39+niji20261202.2.orig.tar.xz` 81e44cf44af5102ada70e8b177bfc159dd4e21042cdbed0f1e3075837365dd1f,
  `niji_2.39+niji20261202.2-1.debian.tar.xz` c0835c863ab468c0816c0f6814582054b17851a178eb38d2a6d61f9a3016aaf4.
* Staged (step stage) on keke `~/release-staging/snapshot-20261202.2/`: 14 files (9 debs, 3 source files, MANIFEST,
  SHA256SUMS); `sha256sum -c` 12 OK; the 12 hashes equal step 2's `debs.sha`.
* Release notes: chisato `~/work/release-notes-pending/` does not exist, so there was nothing to add.
* Verdict at 22:32Z (state st022): `NOT-READY: cdiff`; `steps: 113 pass, 0 fail, 1 not run; differences: 1 new, 0
  recorded`; the only lines are `NOT-RUN BLOCKING cdiff: no evidence` and `NEW cdiff gone-step` (cdiff not ended
  yet). No FAIL line, no other NEW line, so nothing was added to allowed.toml. The done-fail steps whose rc equals
  12-02.1's count as pass, as before (heapnode, hp4, yb9, yb10, gn, yl-ref, g14b, g14bstock, ystage2cmp, fp, dlcd, drp,
  drp-ref, y14r, yhc, y14). g14b and g14bstock (keke) ended rc 1 at 22:28/22:30Z, the same rc as at 12-02.1.
  No recorded difference was needed either (12-02.1 needed 20: A-24 and A-30).
* Wall time: kits 19:55Z, driver started 19:56:47Z, all steps but cdiff done 22:30Z (2h34m; 12-02.1: about 3h18m,
  02:00 to 05:18Z, with one debs rerun).

## Exact next step
After `~/bin/jobwait snap-20261202-2-cdiff-1` (mei) ends and the driver has fetched it
(`sh ~/w/.scratch/RELEASE-SNAPSHOT-1202B/status.sh`; if the driver is gone, `sh start.sh` again; it is idempotent),
run from a worktree of this branch:
`python3 -I tools/snapshot/validate.py verdict --state ~/w/.scratch/RELEASE-SNAPSHOT-1202B/st022`.
Look only at cdiff's FAIL or NEW lines (12-02.1's were explained in A-31/A-32).

## Not to redo
Kits, both root builds (step 2 and step 3), staging.
