# RELEASE-SNAPSHOT-1201A: blocker snapshot 2026-12-01.1 of be4224934 (MALLOC-SECCOMP-SSHD-4: sshd logins)

## State (leg 1 ends with REFRESH; the driver keeps running)
* Branch `task/release-snapshot-1201a`; this note's commit is the head. Snapshot head
  `be42249344288a38059b1b735bb88c257c5c0259`, serial **2026-12-01.1**, previous 30.1 (1130A's
  `~/w/.scratch/RELEASE-SNAPSHOT-1130A/st301`).
* Driver: `validate.py run` started 05:12:37Z on the agent side, setsid, `--wait --interval 60`, every step but
  `source` (`--only`, list in scratch `only.txt`; flag #9016: NIJI-SOURCE-PACKAGE's non-blocking step, its kit
  script is in no 30.1 kit, the .dsc work starts with the next snapshot). It is resumable: if it died, rerun
  `start.sh` (it starts only what is not done).
* Agent scratch `~/w/.scratch/RELEASE-SNAPSHOT-1201A/`: `st011/` (state), `hosts.toml`, `start.sh`, `status.sh`
  (no sleep argument: wait with `jobwait` on the hosts), `run-1.log`, `kit.sh`, `allow1.py` (how A-17..A-19 were
  committed), `proof.sh` (step 3).
* Kits (mismatches 0, lint 0 on all three): keke `~/work/snap-20261201.1/` (zen1), keke
  `~/work/snap-20261201.1-role/` (role: this story's role keke `~/w/n1`; 30.1's role kit was copied from mei to
  keke `~/work/snap-20261130.1-role/` with kit's excludes), mei `~/work/snap-20261201.1/` (skylake-sp).
  kit.sh copies `gn/` whole and then removes `gn/libgo.sh` and `gn/units.sh` (gn.sh writes both each run): a nested
  `--exclude` counts as an inventory mismatch (inventory() matches top-level names only).

## Done
* Role steps on the Zen 1 role: smoke 1170 s (30.1 on Skylake-SP: 483), debs 2390 s (919), gate 317 s, plants
  pass, heapnode rc 101 (as at 30.1, the known test). The Zen 1 role makes the run end later (flag #9017).
* Step 3: staged libc6 deb `libc6_2.39+niji20261201.1-1_amd64.deb` sha256 94a621ad...: libc.so.6 e2ba99e4...,
  ld-linux-x86-64.so.2 7b9d3062... differ from kanon `malloc-seccomp-sshd-4-vm.log` (58fe4ebd..., 44961bb6...;
  Debian-layout `cargo xtask so` of c6cbcf503; only tests and xtask changed since). So the VM proof was repeated:
  kanon job `release-snapshot-1201a-vm` rc 0 (log `~/logs/release-snapshot-1201a-vm.log`): a copy of yohane.img
  (sha256 22d910be...), MSS-4's proof.sh in our own dir. control: "Connection closed", sshd "assemble_algorithms:
  macs: memory allocation failed [preauth]"; fixed (installed hashes e2ba99e4.../7b9d3062... checked):
  `LOGIN-OK`, `uid=0(root)`, "Accepted publickey for root", clean disconnect; PROOF PASS. Dir removed.
* Interim verdict at 06:58Z (57 steps ended): every difference but `gone-step` (steps still running) recorded:
  A-17 y13 loader debug file 557984 -> 558552 bytes; A-18 start-up user instructions +82/+83 on Zen 1, faults
  unchanged (startup/kstart/rstart-zen1); A-19 startup215-zen1 +-1 (fixed 21.5 products, reference moved too).
  Each entry pins its values and serial 2026-12-01.1.

## Exact next step (leg 2)
DEADLINE: the refresh keeps the run's wall-time deadline (2026-12-01T09:08:32Z); cdiff ends about 08:50Z. While
waiting, do 2 and 3 for every step already ended (interim verdicts are safe: they only rewrite st011's verdict.json
and report.txt). If cdiff (or another step) is still running at about 08:20Z: push, and hand back `PENDING JOBS:`
naming `mei:snap-20261201-1-cdiff-1` (and any other running step) plus the gate/plants of the final head, with
the interim verdict's lines; staging then waits for the coordinator (flag #9017 names the cause).
1. `sh ~/w/.scratch/RELEASE-SNAPSHOT-1201A/status.sh` (driver alive? counts). Wait with `ssh mei '~/bin/jobwait
   snap-20261201-1-cdiff-1'` (critical path; started ~06:19Z, 30.1 took 9087 s) and the skylake-sp start-up steps.
2. `python3 -I tools/snapshot/validate.py verdict --state <scratch>/st011`; read report.txt's FAIL and NEW lines.
   Expected still NEW: the skylake-sp start-up counts (startup-skl, kstart-skl, rstart-skl: about +82 user
   instructions, faults unchanged; startup215-skl +-1) and possibly start-up syscall lines (+2: prlimit64,
   get_mempolicy). Each explained one: its own allowed.toml commit (pinned values, serial `^2026-12-01\.1$`).
3. Sync the role (no role step runs any more), precheck, direct gate (`cargo xtask affected --run`), plants per
   docs/plants.md for allowed.toml (test_validate.py) on the final head; then stage when the first line is
   `SNAPSHOT-READY` (check the staged libc6 deb's sha256 is 94a621ad... as proved in step 3).
4. Report first line `COMPLETE: snapshot-ready at be42249344288a38059b1b735bb88c257c5c0259` or `BLOCKED: ...`;
   verdict first line, FAIL/NEW lines, step 3 (above), wall and calls vs 1130A (16:07Z -> 19:14Z, 3 h 07 m; wall
   10666 s first job to last end; 1130A's call count is not in the ops log).
