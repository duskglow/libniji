# RELEASE-SNAPSHOT-1209B: snapshot 2026-12-09.1 of 419a9314d (new float parser) - SNAPSHOT-READY (shift 2, 10:59Z)

## Shift 2 (10:21Z on): DONE
- cdiff rc 0 (skylake-sp class, wall 8283 s; 12-08.2 9597 s): `RESULT rerun=1 rerun-kept=25 rerun-dropped=0` (same as
  12-08.2), TOTAL packages=437 probes=183016 noisy=0 differing=0. Driver exited, all steps ended.
- Final verdict (scratch verdict-3.txt, st091/report.txt): `SNAPSHOT-READY 419a9314d1c695d71824ed831fa1a6f293658df4`;
  113 pass, 1 fail (`FAIL advisory y14r: rc=0, wanted == 1 (previous)`: the healthy value, A-55), 0 not run,
  0 new, 57 recorded. No A-59 needed (A-59 still free: highest on origin/next A-52, other snapshot branches <= A-52).
- Staging: the driver's own `stage` step already staged keke `~/release-staging/snapshot-20261209.1/` at 08:54Z
  (12 files + MANIFEST + SHA256SUMS, head 419a9314d). Checked, not redone: its SHA256SUMS = the mei role kit debs-2
  bytes (12/12 identical), `sha256sum -c` 12/12 OK.
- Branch gate `release-snapshot-1209b-gate` (mei ~/w/s4, synced to acd65e1f1, clippy + static + affected --run).
  No plants: the branch is data only (allowed.toml rows, release notes, handoff), as 1208A.
- Wall: start 07:02Z -> READY 10:59Z (3h57m; shift 1 measured ~3h15m to all-but-cdiff; cdiff alone 2h18m);
  calls ~100 (shift 1) + ~45 (shift 2). 1208A: 3h08m to all-but-cdiff, ~140 calls; 1209A(-2) ran over four legs with
  two rulings and recorded no comparable figure.

# Shift 1 record

Branch `task/release-snapshot-1209b`. Snapshot head `419a9314d1c695d71824ed831fa1a6f293658df4` (origin/next at start;
commit date 12-09 06:12Z -> serial **2026-12-09.1**; no 20261209.1 version or tag existed). Prev
`~/w/.scratch/RELEASE-SNAPSHOT-1209A/st082`. State `~/w/.scratch/RELEASE-SNAPSHOT-1209B/st091`. Scratch scripts there:
kit.sh lint.sh fixkit.sh hosts.toml start.sh status.sh waitsteps.sh aside.py allow.py insert_notes.py probes/ float/.
Next free A-id **A-59**.

## Decisions in force
- Coordinator note 07:21Z (LIBM-LD-HEADS-ON-CORES landed 07:15Z): validate.py was already running (started 07:05Z),
  so the head stays 419a9314d; libm goes in the next snapshot. Say so in the report.
- Build role mei `~/w/s4` (synced at admission to 419a9314d; reprepro, rustc 1.95.0 present). Role steps all ended.
- Kits (mismatches 0, lint 0; forbids cd0fe2543, eb631ebb9): mei `~/work/snap-20261209.1-role`, mei
  `~/work/snap-20261209.1`, keke `~/work/snap-20261209.1`. cs-overlay NOT copied: the check-system fix landed with
  1209A-2 and the head's files are byte-identical to the overlay's; role kit debs.sh/plants.txt back to
  `tools/deb/check-system.sh` (fixkit.sh). zen1 hc.sh keeps the #9454 `rm -rf` line (form.py not fixed on next).
- Label collision: 1209A's discarded run used serial 12-09.1, so labels snap-20261209-1-{smoke,source,debs}-1 existed on
  mei; smoke-1 "ended" with the old job's result. aside.py set the three stamps' inputs to
  `attempt1-label-taken-by-1209A-discarded-run` (smoke evidence in scratch smoke-attempt1/); they ran as attempt 2.
- Release notes cce9aa8d8: 12-08.2 notes inserted; 8 covered fragments dropped; 6 newer kept; pending dir emptied.

## Results so far
- debs-2 PASS: ROOT identical=9 (.dsc build vs build.sh, clean offline trixie root); SRC 18 of 18 ok; REPREPRO dsc ->
  unstable rc 0 and nmu -> excalibur rc 0, 9 entries each; WEB 9 of 9; check PASS (nmu system, system, coexist). Lines:
  scratch handback-debs.txt; rustc-web proof: scratch handback-web.txt. Source sha256: .dsc
  afdcc2da64db74aa1a0f18d3d7a11e78c81784cfe6cac80b6d6f0f4c601f9e3d, orig
  815f27f309c17012a75bf931b5d2877f278505642754f50c60f1fa5fb3d85d64, debian
  e653a626a49963161d3ec928b314bb5a6f83d9427d1cd284154d9f043f37504c.
- Probes on debs-2 system debs (scratch probes-new.txt, iconv-new.txt, float-new.txt): p1-p6 compile rc 0 and run rc 0
  dyn + static, output = stock; iconv ISO-2022-JP (59 bytes) and UTF-7 (48 bytes): round trip yes, bytes equal stock,
  each decodes the other's, both listed. Float smoke (strtod/strtof/strtold/sscanf %lf on 7 inputs, %a): 28 of 28
  lines = stock trixie libc6 2.41-12+deb13u5 (binary .deb from the LAN mirror, sha256 b59b0625..., its own loader),
  dyn and static; baseline on 12-08.2 debs also 28/28 (smoke, not discriminating).
- Interim verdict (10:30Z, verdict-2.txt): `NOT-READY: cdiff`; 112 pass, 1 fail (advisory y14r rc=0 wanted 1: the
  healthy value, A-55), 1 not run (cdiff), 1 new (cdiff gone-step = not ended), 51 recorded. A-53..A-58 committed
  (debs overlay out, y13 debug size, y14r zdump fix, start-up zen1/skl -312 instr -2 faults, kstart-zen1 glibc spread).


## Exact next step
- Nothing for this story after the hand-back. The coordinator publishes tag snapshot-2026-12-09.1 from the keke
  staging dir and tells Yohane. LIBM-LD-HEADS-ON-CORES (landed 07:15Z) and everything after 419a9314d go in the next
  snapshot; that run takes A-59 on and uses st091 as --prev.
