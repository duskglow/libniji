# RELEASE-SNAPSHOT-1201A: blocker snapshot 2026-12-01.1 of be4224934 (MALLOC-SECCOMP-SSHD-4: sshd logins)

## Final (leg 3, RELEASE-SNAPSHOT-1201A-2, branch `task/release-snapshot-1201a-2`): SNAPSHOT-READY, done
* Verdict (08:40Z): `SNAPSHOT-READY be42249344288a38059b1b735bb88c257c5c0259`; 113 pass, 0 fail, 1 not run
  (`source`, by design); differences: 0 new, 48 recorded. report.txt has no FAIL and no NEW line.
* cdiff (mei, Skylake-SP) ended 08:39:32Z rc 0, 8674 s (30.1: 9087 s). The driver then exited by itself.
* Blocker proof re-checked on the staged deb: libc6 deb sha256 94a621ad..., its libc.so.6 e2ba99e4... and
  ld-linux-x86-64.so.2 7b9d3062... equal the ones in kanon `~/logs/release-snapshot-1201a-vm.log` (OVERALL PASS, ssh
  login PASS); SHA256SUMS -c clean in keke `~/release-staging/snapshot-20261201.1/`. Staged: the driver's `stage`
  step (done-pass); nothing more to do.
* Validation wall, first job start to last end: 05:12:42Z to 08:39:32Z = 12410 s (30.1: 10666 s).
* Leg 3 step 0 on the inherited head: clippy rc 0 (only the clippy.toml/Cargo.toml MSRV warning, NIJI-SOURCE-PACKAGE's),
  static rc 0. No code change in leg 3; its commits touch handoff/ only, so leg 2's gate and plants still prove the tree.
* Nothing left. Do not redo: kits, run, allowed.toml A-17..A-20, VM proof, staging.

## State at leg 2's hand-back (history)
* Branch `task/release-snapshot-1201a`. Snapshot head `be42249344288a38059b1b735bb88c257c5c0259`, serial
  **2026-12-01.1**, previous 30.1 (1130A's `~/w/.scratch/RELEASE-SNAPSHOT-1130A/st301`).
* Gated head (tree of everything outside handoff/): `32327f5fb` (A-20). Later commits touch handoff/ only.
* Driver: `validate.py run` started 05:12:37Z on the agent side (setsid, `--wait --interval 60`, every step but
  `source`, flag #9016). It is resumable: if it died, rerun `~/w/.scratch/RELEASE-SNAPSHOT-1201A/start.sh`.
* Still running at hand-back (08:07Z): only mei `snap-20261201-1-cdiff-1` (the critical path; 360 of 438 packages
  started at 08:07Z, about 3 a minute: ends about 08:40Z). keke g14b / g14bstock ended 08:02Z / 08:04Z rc 1, as at
  30.1 (their rules judge the evidence; both pass, no NEW line).
* Agent scratch `~/w/.scratch/RELEASE-SNAPSHOT-1201A/`: `st011/` (state), `status.sh`, `allow1.py` (A-17..A-19),
  `allow2.py` (A-20), `verdict-interim-*.txt`, `plants-1201a.txt`.

## Done
* Kits (leg 1): mismatches 0, lint 0 on all three (keke zen1, keke role, mei skylake-sp).
* Step 3 (leg 1): staged libc.so.6 / ld-linux-x86-64.so.2 sha256 e2ba99e4... / 7b9d3062... differ from the MSS-4 VM
  log's (58fe4ebd... / 44961bb6...), so the VM login proof was repeated on kanon with the staged debs on a COPY of
  yohane.img: job `release-snapshot-1201a-vm` rc 0, control fails ("memory allocation failed [preauth]"), fixed
  `LOGIN-OK`, "Accepted publickey for root". Leg 2 checked the staged libc6 deb on keke
  `~/release-staging/snapshot-20261201.1/` is the proved one (sha256 94a621ad...; SHA256SUMS -c clean).
* Driver `stage` step: done-pass (the staging dir above).
* allowed.toml, one commit each: A-17 y13 loader debug file size; A-18 Zen 1 start-up +82/+83 user instructions,
  faults unchanged; A-19 startup215-zen1 +-1; A-20 Skylake-SP start-up +83 (startup/kstart/rstart-skl; pie0
  156277 -> 156360, pie3 241484 -> 241567, time 167196 -> 167279, res0 234363 -> 234446), faults unchanged;
  startup215-skl did not move.
* Interim verdict (08:05Z): first line `NOT-READY: cdiff`; 112 pass, 0 fail, 2 not run (cdiff; `source`, not
  run by design); differences: 1 new (`NEW cdiff gone-step`, the step still running), 42 recorded. No FAIL line.
* Story jobs on the gated head, keke: `release-snapshot-1201a-gate` (affected: ok; allowed.toml is docs-only, 0
  test targets, static) and `release-snapshot-1201a-plants` (5 CAUGHT of 5; `handoff/RELEASE-SNAPSHOT-1201A-plants.txt`).

## Next step as leg 2 left it (done by leg 3; history)
1. `ssh mei '~/bin/jobwait snap-20261201-1-cdiff-1'`; wait one driver interval (60 s) so it fetches the evidence.
2. `python3 -I tools/snapshot/validate.py verdict --state ~/w/.scratch/RELEASE-SNAPSHOT-1201A/st011`: first line
   `SNAPSHOT-READY be42249...` means the staged debs are the snapshot (already staged, hash checked). A NEW line from
   cdiff/g14b: explain it, add its own allowed.toml entry (pattern of `allow2.py`, serial `^2026-12-01\.1$`), commit,
   sync, re-gate and re-plant, then the verdict again.
3. Stop the driver if it is still alive when every step has ended (it exits by itself when nothing is left).
