# RELEASE-SNAPSHOT-1203A: snapshot 2026-12-03.1 of 9ee980d0d, the binNMU fix for Yohane's own build

Branch `task/release-snapshot-1203a`. Snapshot head `9ee980d0dcd9c2904d47b7fe78b517c187597859` (origin/next at the
start: DSC-BINNMU merged), serial **2026-12-03.1**, previous 2026-12-02.2 (state
`~/w/.scratch/RELEASE-SNAPSHOT-1202B-CDIFF/st022`, SNAPSHOT-READY with A-33/A-34). Role mei:~/w/s1 (Skylake-SP).
State dir `~/w/.scratch/RELEASE-SNAPSHOT-1203A/st031`; scripts there (kit.sh, lint.sh, hosts.toml, start.sh,
status.sh, notes.py, kit/ = the edited role-kit scripts and their .orig), interim verdicts `verdict-interim-*.txt`.
Kits: mei `~/work/snap-20261203.1-role`, mei `~/work/snap-20261203.1`, keke `~/work/snap-20261203.1`, copied from
the 12-02.2 kits (kit.sh: 1202B's excludes; lint forbids 12bd93dce and 10d81ffb2): mismatches 0, lint 0 on each, and
lint 0 again on the role kit after the change below. Tools copied to `~/work/RELEASE-SNAPSHOT-1203A/tools` (mei, keke).

## Kit change (role kit only; the step-3 proof)
* `debs-user.sh`: a fourth build in the rustup root, beside the plain .dsc build and build.sh's two: the same .dsc
  extracted to /b/nmu/n with the binNMU entry on top, by hand as DSC-BINNMU's proof (not sbuild: /opt/rust's rustc
  is invisible to sbuild's resolver): `niji (2.39+niji20261203.1-1+0yohane1) excalibur; urgency=low,
  binary-only=yes`, dated SNAP_EPOCH + 1 h; `dpkg-buildpackage -us -uc -b -d`; its own parent dir /b/nmu so its
  .debs never mix with the plain ones (locales and libc-l10n keep the plain file name).
* `debs.sh`: NMU block: rc 0 and 9 .debs; each deb's Version against the plain build's (Architecture: all equal,
  others plain + `+0yohane1`, and `dpkg --compare-versions gt`); 7 suffixed and 2 plain; then
  `check-system.sh <nmu>/system --binnmu +0yohane1` and `manifest.py check coexist <nmu>/coexist --binnmu
  +0yohane1`. Any failure sets bad. The nmu debs stay in `debs/nmu/` (the relay copies only debs/system, coexist,
  source; never staged).

## Decisions in force
* The role tree was kept at exactly 9ee980d0d's tree (`.synced` content_tree 3624806c3) until every role-class step
  (smoke, source, debs, gate, plants, heapnode) had ended: the orig tarball and build.sh come from it. Only then was
  it synced to this branch for its own gate.
* Step 5: done, two commits (454fdcfa0 A-33/A-34 standing; 22c53e91a yl-ref's own work dir). The race was on
  `{ram}/yl` (yl.sh's work dir; yl-ref passed no tag), not `{ram}/llsrc` (only read): steps.toml only.
* A-35..A-37 (ids by the brief's "next free A-35"; `ops reserve` has no A series): serial-scoped to 2026-12-03.1.
* Owner #9083: handed back with cdiff pending.

## Results
* Step 2 (`snap-20261203-1-debs-1`, mei, rc 0, 42 min): `ROOT: .dsc build debs=9, build.sh debs=9`,
  `ROOT: identical=9`; check-system, check-symbols, check (coexist) RC 0; DBG 25 of 25. Staged debs.
* Step 3 (same job): `NMU: dpkg-buildpackage rc=0 debs=9`; 7 at `2.39+niji20261203.1-1+0yohane1` /
  `0.0~snapshot20261203.1+9ee980d0dcd9+0yohane1`, locales and libc-l10n `2.39+niji20261203.1-1`;
  `NMU: suffixed=7 plain-version=2`; check-system --binnmu RC 0; manifest.py check coexist --binnmu RC 0.
* Step 4 (same job): rustc-web/cargo-web 1.96.0+dfsg1-1~deb13u1+b1 (`rustc 1.96.0 (ac68faa20 2026-05-25)`);
  mmdebstrap rc 0; dpkg-buildpackage rc 0, 9 debs; `WEB: 9 of 9 rustc-web .debs pass the product check`; layout
  (both flavours) `WINDOW-BIN-BYTES ok: 9 window bins, 4 start-up data bins and the start-up data clusters within their
  budgets`, `windows per mode (release, count/budget): float 1/1 fork 2/2 locale 2/2 localtime 2/2 localtime_mktime
  2/2 mktime 0/0 rebind 0/0 strings 0/0 tool 2/2 true 1/1`; no WINDOW-COUNT REPORT and no BROKEN line.
* Source (sha256): `niji_2.39+niji20261203.1-1.dsc` 36c1e0629ed9376889bda430510f424a3f887c429bc22a6d45c93dc9e397a2df,
  `niji_2.39+niji20261203.1.orig.tar.xz` f4848f2ed8efa3ebc21670899071ef0cbf64baa4bec1a18eefe94d631d9f894d,
  `niji_2.39+niji20261203.1-1.debian.tar.xz` 38b0001bb63cbeb577f6a5332107623d6ba7c7d0063968a710a327a20771d0dc.
* Staged (step stage) on keke `~/release-staging/snapshot-20261203.1/`: 14 files (9 debs, 3 source, MANIFEST,
  SHA256SUMS); `sha256sum -c` 12 OK; libc6 d120e6a5… equals debs.sha.
* Release notes: snapshot-2026-12-02.2's added (89310157c); chisato `~/work/release-notes-pending/` emptied.
* Verdict: see VERDICT below. NEW lines explained and recorded: A-35 (debs: the binNMU checks' STEP/RC lines),
  A-36 (startup215-zen1 +1 instruction median; libc.so.6/ld.so byte-identical to 12-02.2's), A-37 (yl-ref rc 1 -> 0:
  the race fixed). yl-ref's pass rule (rc equal to the previous) lists `FAIL advisory yl-ref: rc=0, wanted == 1
  (previous)` this once: the step now passes; non-blocking, so it does not stop the verdict.

* Verdict at 07:29Z (state st031; `report-final-1.txt` in the scratch): `NOT-READY: cdiff`; `steps: 112 pass, 1 fail,
  1 not run; differences: 1 new, 11 recorded`; lines: the yl-ref advisory above, `NOT-RUN BLOCKING cdiff: no
  evidence`, `NEW cdiff gone-step` (cdiff still running). The done-fail steps whose rc equals 12-02.2's count as pass,
  as before (heapnode 101, hp4, yb9, yb10, gn, g14b, g14bstock, ystage2cmp, fp, dlcd, drp, drp-ref, y14r, yhc, y14).
  g14b/g14bstock (keke) ended rc 1 at 07:25/07:27Z, as at 12-02.2.
* Branch gate (this branch's tools/docs changes): `release-snapshot-1203a-gate-2` on the final head, precheck plus
  the direct tier. Plants: none; no code changed (allowed.toml/steps.toml data, release notes, handoff).
  `release-snapshot-1203a-gate` (rc 0, precheck GREEN, 752 passed) ran on 89310157c, before A-35..A-37: superseded.
* Wall time: admitted 04:44:49Z, driver 04:49:24Z, all steps but cdiff done 07:27:35Z (2h38m; 1202B: kits 19:55Z,
  all but cdiff 22:30Z, 2h35m; 1202B recorded no tool-call count). Tool calls: about 130 of 150.
* Left running: the local driver (it fetches cdiff) and mei `snap-20261203-1-cdiff-1`.

## Exact next step
After `~/bin/jobwait snap-20261203-1-cdiff-1` (mei) ends and the driver has fetched it
(`sh ~/w/.scratch/RELEASE-SNAPSHOT-1203A/status.sh`; driver gone: `sh start.sh` again, idempotent), from a worktree of
this branch: `python3 -I tools/snapshot/validate.py verdict --state ~/w/.scratch/RELEASE-SNAPSHOT-1203A/st031`.
Look only at cdiff's FAIL or NEW lines (A-33/A-34 are standing now).

## Not to redo
Kits, the root builds (steps 2-4), staging, release notes.
