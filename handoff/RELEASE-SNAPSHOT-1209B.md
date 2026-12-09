# RELEASE-SNAPSHOT-1209B: snapshot 2026-12-09.1 of 419a9314d (new float parser) - IN PROGRESS (shift 1 ended ~10:35Z)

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

## Exact next steps
1. Wait for cdiff (skylake-sp class, mei; started ~08:18Z; 12-08.2 took 9597 s): `sh status.sh` in scratch, or
   `sh waitsteps.sh cdiff` in the background. Driver alive.
2. Verdict: `python3 -I tools/snapshot/validate.py verdict --state $S/st091 --prev ~/w/.scratch/RELEASE-SNAPSHOT-1209A/st082`
   in the worktree. A cdiff NEW line: check KNOWLEDGE (getcwd conftest A-28/29/31/32; rerun count line A-44).
3. Stage now or after (brief allows staging when only cdiff is pending): on keke like 1209A
   (`~/release-staging/snapshot-20261209.1/`, head's tools/deb/stage-release.sh, the .dsc, orig, debian tarballs, 9 debs,
   SHA256SUMS; then `sha256sum -c`). The files are in mei role kit `debs/` (copy to keke first, check hashes).
4. Branch proof: allowed.toml rows reach xtask/tests/snapshot_validate.rs -> run the direct-tier gate and plants on mei
   `~/w/s4` after syncing the branch (role steps have all ended; cdiff runs from the skylake-sp kit, not s4). Labels must
   start with `release-snapshot-1209b-`. Then precheck on the final head, report json, handback-check.
5. Hand-back: wall time (start 07:02Z) and calls vs 1209A-2 (1208A: 3h08m to all-but-cdiff, ~140 calls; this run:
   ~3h15m to all-but-cdiff, shift 1 ~100 calls).
