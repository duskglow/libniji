# RELEASE-SNAPSHOT-1211A: snapshot 2026-12-11.1 of a1f8db999 (h2ph #31, 12-10 start-up and loader gains)

Branch `task/release-snapshot-1211a` (allowed.toml rows A-71..A-74 at 8737042a5; merge of origin/next 1f1fbffc9 per
coordinator ruling on team #67). Snapshot head `a1f8db99918a22a88463f6a7aecaeb42b14ac9c5`, serial **2026-12-11.1**,
previous 2026-12-10.2 (`~/w/.scratch/RELEASE-SNAPSHOT-1210B/st102`). State `~/w/.scratch/RELEASE-SNAPSHOT-1211A/st111`;
scripts in that scratch dir (start.sh, status.sh, waitsteps.sh, aside_step.py, run-probes.sh, startsets.py, h2ph/,
hcfix/). The role STATE.md has every step.

## Done
- Shift 1: kits (mismatches 0, lint 0), loader-proof kit change, release notes 8e637865a + 2bd70769b, smoke and source
  rc 0, h2ph and probe baselines on 12-10.2.
- Shift 2: debs-2 PASS on mei (3246 s; ROOT identical=9, SRC/NMU/REPREPRO ok, rustc-web 9/9); role class back on keke r1;
  h2ph on the new libc6-dev: 0 fail of 2234 .ph, Debian perl check 9/9 (#66); probes p1-p6, ISO-2022-JP/UTF-7, float,
  x87 hyperbolic, Go TLS 8/8 pass; stage done-pass; merge of origin/next (#67).
- Shift 3: every step ended (driver finished 12:32Z). Final verdict (scratch verdict-final1.txt): `NOT-READY: hc`;
  113 pass, 1 fail, 0 not run; 3 NEW (all hc), 93 recorded. cdiff rc 0 (9936 s), no NEW. g14b/g14bstock rc 1 as at
  every snapshot (no NEW). Rows: A-71 y13 loader debug file 603360 -> 624584; A-72 startup215 moved by the kit change
  only (both classes); A-73 Zen 1 and A-74 Skylake-SP start-up gain (same run, 12-10.2 products vs 12-11.1: pie0
  -14.3%, pie3 -19.5%, time -14.6%, res0 -15.6/-15.5%; user faults -4/-5; one system call fewer). Staging: keke
  ~/release-staging/snapshot-20261211.1/SHA256SUMS = role kit debs 12/12. #69: no snap job left on mei (ci_hold restore).
- Branch gate `release-snapshot-1211a-gate` on keke r1 (synced at 8737042a5, tree 79f9d8a0) queued 12:32Z.

## hc (blocking): attempt 2 done, waiting for ruling #70 (iquote)
- #68 ruled YES 12:52Z (COORDINATOR NOTE; repo fix briefed as H2PH-SIZEOF-LIMIT). Overlay at keke
  ~/work/snap-20261211.1/hc-overlay/a1f8db99918a22a88463f6a7aecaeb42b14ac9c5/spec/tools/header_checks/h2ph.py (sha256
  14150f87b2b73875..., diff scratch hcfix/h2ph-sizeof.diff sha256 600eeac7...). hc-2 (12:57Z): h2ph values 26 -> 0, log
  prints `hc: overlay ./spec/tools/header_checks/h2ph.py 14150f87b2b73875`.
- hc-2 still rc 1: 6 coexist FAILs `kernel header via -iquote B gcc|g++ sys/{prctl,rseq,socket}.h: system, expected
  missing` (in attempt 1 too: its log listed only 19 of 32 FAILs). Cause: coexist ships the kernel UAPI headers, so
  case B ('kernel headers only in -iquote') cannot arise there. Fix scratch hcfix/iquote.py (diff iquote-coexist.diff):
  include dir has linux/prctl.h -> case A only + NOTE. keke test (iqtest.py, ~/work/RELEASE-SNAPSHOT-1211A/iq-*.txt):
  head's iquote.py 0/6/0, fixed 0/0/0. Request #70, flag #10975.
- If yes: scp hcfix/iquote.py to the overlay dir's spec/tools/header_checks/; `python3 -I aside_step.py hc
  hc-overlay-iquote` (check it handles attempt 2 -> 3); `sh start.sh`; `waitsteps.sh hc`; verdict -> verdict-final3.txt.
- If no: hand back `BLOCKED: hc (iquote case B on coexist, request #70)`.

## (history) hc before the ruling on #68
hc coexist only: 26 'h2ph values' FAILs (PPPIOC*, BLK*, MTIOC*): sizeof in the kernel's _IOR/_IOW; h2ph gives size 0;
stock trixie's .ph has the same values (h2ph/vals.sh + vals-in.sh on keke). The fix is ready in scratch hcfix/h2ph.py
(diff hcfix/h2ph-sizeof.diff, based on the snapshot head's file; NOTE spacing and line widths fixed in shift 3).
- If yes: copy it to keke ~/work/snap-20261211.1/hc-overlay/a1f8db99918a22a88463f6a7aecaeb42b14ac9c5/spec/tools/
  header_checks/h2ph.py; `python3 -I aside_step.py hc hc-overlay-sizeof`; `sh start.sh` (the driver is not running);
  wait (waitsteps.sh hc); verdict again. hc does not use keke r1 (it unpacks the kit's tree.tgz), so the branch gate is
  not affected. Any new hc NEW line (e.g. the NOTE count) -> A-75 row.
- If no: hand back `BLOCKED: hc (h2ph values check false positive: sizeof in kernel ioctl macros, request #68)`.

## Exact next step
1. `ops team read --open` for #68; act as above. 2. Gate result: `ssh keke 'tail -5 ~/logs/release-snapshot-1211a-gate.log'`.
3. precheck --jobs release-snapshot-1211a-gate --head <final head>, report json (draft: scratch report-draft.json), hand-back.
