# RELEASE-SNAPSHOT-1203B: snapshot 2026-12-03.2 of c17149fb3, the Source-field fix for Yohane's binNMU publish

Branch `task/release-snapshot-1203b`. Snapshot head `c17149fb3d0d7038df8955fa1c47b684f84bfa38` (origin/next at the
start: DSC-SOURCE-VERSION merged), serial **2026-12-03.2**, previous 2026-12-03.1 (state
`~/w/.scratch/RELEASE-SNAPSHOT-1203A/st031`, SNAPSHOT-READY). Role mei:~/w/s1 (Skylake-SP).
State dir `~/w/.scratch/RELEASE-SNAPSHOT-1203B/st032`; scripts there (kit.sh, lint.sh, hosts.toml, start.sh,
status.sh, waitlabel.sh: 1203A's with the paths, serial, head, previous and lint's forbidden heads changed), kit/ (the
edited role-kit debs.sh and its .orig), debs-summary.txt (steps 2-4), interim verdicts `verdict-interim-*.txt`.
Kits: mei `~/work/snap-20261203.2-role`, mei `~/work/snap-20261203.2`, keke `~/work/snap-20261203.2`, copied from
the 12-03.1 kits (1203A's excludes; lint forbids 9ee980d0d and 12bd93dce): mismatches 0, lint 0 on each, and lint 0
again on the role kit after the change below. Tools copied to `~/work/RELEASE-SNAPSHOT-1203B/tools` (mei, keke).

## Kit change (role kit only; the step-3 additions)
* `debs.sh`, after the binNMU checks: `SRC:` one line per deb of the plain and the binNMU build with `dpkg-deb -f
  Source Version`; Source must be `niji` exactly when Version is the .dsc's version, else `niji (<.dsc version>)`;
  then `REPREPRO:` each build's .changes into its own throwaway repository in {ram} (unsigned, no root;
  DSC-SOURCE-VERSION's recipe): rc and the Packages' Package | Source | Version. Any mismatch or rc != 0 sets bad.
  No new `step` lines, so the debs step's compared lines did not change.

## Decisions in force
* The role tree stayed at c17149fb3's tree (`.synced` 5bf322aa6) until every role-class step (smoke, source, debs,
  gate, plants, heapnode) had ended; only then was it synced to this branch for its own gate.
* A-38 by the brief's "next free A-id after A-37" (`ops reserve` has no A series): serial-scoped to 2026-12-03.2.
* Owner #9083: handed back with cdiff pending.

## Results
* Step 2 (`snap-20261203-2-debs-1`, mei, rc 0, 43 min): rustc 1.95.0, interfaces lo; `ROOT: .dsc build debs=9,
  build.sh debs=9`, `ROOT: identical=9`; check-system, check-symbols, check (coexist) RC 0; DBG 25 of 25;
  `DEBS bad=0`. These are the staged debs.
* Step 3 (same job): `NMU: dpkg-buildpackage rc=0 debs=9`, `NMU: suffixed=7 plain-version=2`; check-system
  --binnmu and manifest.py check coexist --binnmu RC 0. Source version 2.39+niji20261203.2-1. Plain: libc-bin,
  libc-dev-bin, libc-l10n, libc6-dbg, libc6-dev, libc6, locales `Source: niji` / 2.39+niji20261203.2-1; niji6,
  niji6-dev `Source: niji (2.39+niji20261203.2-1)` / 0.0~snapshot20261203.2+c17149fb3d0d. binNMU: the five system
  amd64 debs `Source: niji (2.39+niji20261203.2-1)` / 2.39+niji20261203.2-1+0yohane1; niji6, niji6-dev the same
  Source / 0.0~snapshot20261203.2+c17149fb3d0d+0yohane1; locales, libc-l10n `Source: niji` / 2.39+niji20261203.2-1.
  18 of 18 `SRC: ok`. reprepro: plain .changes into `unstable` rc=0 (9 entries), binNMU .changes into `excalibur`
  rc=0 (9 entries); the Packages files show the Source lines above.
* Step 4 (same job): rustc-web 1.96.0 (`rustc 1.96.0 (ac68faa20 2026-05-25)`); mmdebstrap rc 0; dpkg-buildpackage
  rc 0, 9 debs; `WEB: 9 of 9 rustc-web .debs pass the product check`; layout (both flavours) `WINDOW-BIN-BYTES ok: 9
  window bins, 4 start-up data bins and the start-up data clusters within their budgets`, `windows per mode
  (release, count/budget): float 1/1 fork 2/2 locale 2/2 localtime 2/2 localtime_mktime 2/2 mktime 0/0 rebind 0/0
  strings 0/0 tool 2/2 true 1/1`; no WINDOW-COUNT REPORT and no BROKEN line.
* Source (sha256): `niji_2.39+niji20261203.2-1.dsc` d8a492c92c9280d90bb9162493aff71a087c1fc54aaf2903e042063b03f01a4b,
  `niji_2.39+niji20261203.2.orig.tar.xz` 89bfd20a7ef0e64c80dc772013c8aaee1d3bc87340cab699426d1cbb57d1d97e,
  `niji_2.39+niji20261203.2-1.debian.tar.xz` 4e39ec05ac84c636b77f16d004f54fbb06e3e59f9ae754c49e3eaa9ed8c48285.
* Staged (step stage) on keke `~/release-staging/snapshot-20261203.2/`: 14 files (9 debs, 3 source, MANIFEST,
  SHA256SUMS); `sha256sum -c` 12 OK; the 12 hashes equal the role kit's debs.sha (step 2's debs and source); libc6
  159a35e4…
* Release notes: snapshot-2026-12-03.1's added (81f3b6ca2); `~/work/release-notes-pending/` emptied.
* NEW lines explained and recorded: A-38 (startup215-zen1 `time` median 763256 -> 763255, min unchanged;
  products-so.sha equal to 12-03.1's). No step showed a Source-line difference against 12-03.1 (no step compares
  control text). The yl-ref advisory of 12-03.1 is gone.
* Verdict at 16:05Z (state st032; `report-final-1.txt` in the scratch): `NOT-READY: cdiff`; `steps: 113 pass, 0 fail,
  1 not run; differences: 1 new, 2 recorded`; lines: `NOT-RUN BLOCKING cdiff: no evidence`, `NEW cdiff gone-step`
  (cdiff still running), `recorded A-38 x2`. The done-fail steps whose rc equals 12-03.1's count as pass, as before
  (heapnode 101, hp4, yb9, yb10, gn, g14b, g14bstock, ystage2cmp, fp, dlcd, drp, drp-ref, y14r, yhc, y14). g14b and
  g14bstock (keke) ended rc 1 at 16:01Z and 16:03Z, as at 12-03.1.
* Branch gate: `release-snapshot-1203b-gate` (mei, rc 0) on 5685bea9c: precheck GREEN (35 checks), direct tier 9
  suites, 752 passed, 0 failed. Plants: none; no code changed (allowed.toml data, release notes, handoff).
* Wall time: admitted 13:17:41Z, driver 13:20:16Z, all steps but cdiff done 16:03:24Z (2h43m; 1203A: 2h38m).
  Tool calls: about 85 of 150 (1203A: about 130).
* Left running: the local driver (it fetches cdiff) and mei `snap-20261203-2-cdiff-1`.
* Noted, not chased (optional): check-system.sh prints `readelf: Error: Unable to find program interpreter name` on
  stderr (repeated in the debs log, plain and binNMU checks); the checks pass.

## Exact next step
After `~/bin/jobwait snap-20261203-2-cdiff-1` (mei) ends and the driver has fetched it
(`sh ~/w/.scratch/RELEASE-SNAPSHOT-1203B/status.sh`; driver gone: `sh start.sh` again, idempotent), from a worktree of
this branch: `python3 -I tools/snapshot/validate.py verdict --state ~/w/.scratch/RELEASE-SNAPSHOT-1203B/st032`.
Look only at cdiff's FAIL or NEW lines (A-33/A-34 are standing).

## Not to redo
Kits, the root builds (steps 2-4), staging, release notes.
