# RELEASE-SNAPSHOT-1211A: snapshot 2026-12-11.1 of a1f8db999 (h2ph #31, 12-10 start-up and loader gains) - IN PROGRESS

Branch `task/release-snapshot-1211a` (head after shift 2: see git log; merge of origin/next 1f1fbffc9 per coordinator
ruling on team #67). Snapshot head `a1f8db99918a22a88463f6a7aecaeb42b14ac9c5` (unchanged), serial **2026-12-11.1**,
previous 2026-12-10.2 (`~/w/.scratch/RELEASE-SNAPSHOT-1210B/st102`). State `~/w/.scratch/RELEASE-SNAPSHOT-1211A/st111`;
scripts in that scratch dir (start.sh, status.sh, waitsteps.sh, aside_step.py, run-probes.sh, h2ph/, hcfix/). The role
STATE.md has every step.

## Done (shift 1, 05:05-07:55Z)
Kits (mismatches 0, lint 0), loader-proof kit change, release notes 8e637865a + 2bd70769b, smoke rc 0, source rc 0,
h2ph and probe baselines on 12-10.2, debs moved to mei (coordinator notes on #63).

## Done (shift 2, 07:54-11:35Z)
- debs-2 PASS on mei (3246 s). Queued mei gate-1/plants-1/heapnode-1 ended before they started, set aside; role class
  back on keke r1 (hosts.toml = keke version; mei version hosts-mei-role.toml); mei role kit debs/ copied to keke's.
  gate-2/plants-2/heapnode-2 queued on keke. #65. mei ci_hold is 0 until this lands (coordinator 08:27Z): post when no
  snap-20261211-1-* job is left on mei.
- h2ph on the new libc6-dev (sha256 b47ca67b..): ALL 0 fail of 2234 .ph (12-10.2: 4), DEB 9/9 PASS incl sys/socket.ph.
  libniji#31 verified (#66). Summary: scratch probe-results/h2ph-new-summary.txt.
- Probes on the new system debs (keke role kit debs/system; same bytes as staged, check SHA256SUMS): probes/iconv/
  float/hyper byte-identical to 12-10.2 except the debs line; cmp.py 9/9 ok (static libc = libniji); float dyn+static ==
  trixie; hyper: 7 lines differ from stock (tanhl 0.5L 2 ulp, six 1 ulp), truth.py: libniji |err| <= 0.42 ulp on all,
  stock up to 1.58 (flag #9718 pattern); errno/special equal. Go TLS 8/8 rc 0 (Go re-extracted with gotls/getgo.sh).
- stage done-pass. Merge of origin/next (ruling #67), pushed; `git merge-tree origin/next HEAD` clean.
- Verdict mid-run (scratch verdict-mid1.txt): 107 pass, 1 fail (hc, BLOCKING), 6 not run; 99 NEW, 0 recorded.
  11 other rc-1 steps are rc 1 at 12-10.2 too (hp4 yb9 yb10 gn ystage2cmp fp dlcd drp drp-ref yhc y14).

## hc (blocking) - waiting for ruling #68
hc coexist only: 26 'h2ph values' FAILs (PPPIOC*, BLK*, MTIOC*): sizeof in the kernel's _IOR/_IOW; h2ph gives size 0.
Stock trixie's .ph has the same values (black-box: h2ph/vals.sh + vals-in.sh on keke; vstock.log, vnew.log). Check fix
in scratch hcfix/h2ph.py (diff hcfix/h2ph-sizeof.diff; fix the missing space after the NOTE's colon first): tested on
keke hc include.m trees: coexist 26 -> 0, system 0. Request #68: overlay + rerun hc, plus a repo fix story.
- If yes: put the fixed file at keke ~/work/snap-20261211.1/hc-overlay/a1f8db99918a22a88463f6a7aecaeb42b14ac9c5/spec/
  tools/header_checks/h2ph.py; stop the driver (pgrep -f "validate.py run --state .../st111", kill PID); `python3 -I
  aside_step.py hc hc-overlay-sizeof`; start.sh. hc's log then prints `hc: overlay ...` lines: new NEW lines? check.
- If no: hand back BLOCKED: hc (h2ph values check false positive), with the evidence above.

## NEW lines to record (A-71 is next free; next has A-67..A-70 now, the branch has them after the merge)
- y13 loader debug file 603360 -> 624584 bytes (ld.so changed: pattern A-17/21/40/68).
- Start-up rows, both CPU classes (startup, startup215, kstart, rstart): rows gain `libpath_len N interp_len N` fields
  (the loader-proof kit change) and libniji moves. Same run, same kit: p234 (12-10.2 products) vs p235 (12-11.1):
  Zen 1 pie0 133979 -> 114837 instr (-14.3%), faults 48 -> 44; pie3 217718 -> 175209, 63 -> 59; time 143778 ->
  122789, 52 -> 48; rstart res0 206063 -> 173966, 53 -> 48; syscalls -1 each (30 -> 29, 42 -> 41). Skylake-SP pie0
  134183 -> 115038, pie3 217960 -> 175449, time 143954 -> 122961 (51 -> 47); kstart syscalls 31/61/31 -> 30/60/30.
  p234 moved vs 12-10.2's own run by -351/-461/-352 (kit: execcount.c from the head + --loader), glibc rows -19 or -20
  on every row (kit). startup215 p<n> about -376. Write one row per class per step group like A-67/A-69 (text regex with
  the old and new values), plus the kit-change explanation. Use these numbers for the gains text too.
- Still to come: install, cdiff, addstock, hdrdiff, g14b, g14bstock, pkgdiff (were running at 11:15Z).

## Exact next steps
1. `sh ~/w/.scratch/RELEASE-SNAPSHOT-1211A/status.sh`; `ops team read --open` for the answer to #68; act as above.
2. Wait for the driver (waitsteps.sh with the remaining steps; 2 h limit per waiter). Final verdict to verdict-final1.txt.
3. allowed.toml rows A-71+ (one commit each, serial '^2026-12-11\.1$'), re-run verdict until SNAPSHOT-READY.
4. Staging check: keke ~/release-staging/snapshot-20261211.1/SHA256SUMS vs keke role kit debs (12 names; tilde -> '.').
5. Branch gate on keke r1 (sync the branch head), precheck, report json, hand-back in the brief's format. Post on #65
   when no snap job is left on mei (ci_hold restore).
