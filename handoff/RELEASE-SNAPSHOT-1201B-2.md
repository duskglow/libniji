# RELEASE-SNAPSHOT-1201B-2: snapshot 2026-12-01.2 of 915c1dde6 (SECCOMP-ACCEPT-NR, COMPAT-OLD-VERSIONS-2-2-5)

Branch `task/release-snapshot-1201b-2` (continues `task/release-snapshot-1201b`, which was blocked by a refused ssh).
Snapshot head `915c1dde69bec0a075e66fe0e4971199e20fde29` (origin/next), serial **2026-12-01.2**, previous 1201.1
(`~/w/.scratch/RELEASE-SNAPSHOT-1201A/st011`). Role mei:~/w/s1 (Skylake-SP), so the role class moved from the Zen 1
host back to mei; 1201.1's role kit was copied keke -> agent -> mei (`~/work/snap-20261201.1-role`, kit.sh excludes).

## State
**SNAPSHOT-READY, done.** Verdict (15:27Z): `SNAPSHOT-READY 915c1dde69bec0a075e66fe0e4971199e20fde29`; 112 pass,
1 fail (advisory yl-ref, explained: A-23), 1 not run (`source`, by design); differences: 0 new, 37 recorded. cdiff
(mei) rc 0, 6957 s. Validation wall, first job start to last end: 13:04:25Z to 15:25:46Z = 8481 s (1201.1: 12410 s).
Staged libc6 deb (keke `~/release-staging/snapshot-20261201.2/`, SHA256SUMS -c clean) is the VM-proved one
(sha256 2df1aae6...). Own jobs on the final tree (mei): gate `release-snapshot-1201b-2-gate` rc 0 (direct tier: 0
suites for this change), `release-snapshot-1201b-2-snapval` rc 0 (xtask snapshot_validate, 1 passed),
`release-snapshot-1201b-2-plants` rc 0 (4 CAUGHT, 0 SURVIVED). Later commits touch handoff/ only.

## Done
* Step 0 on the inherited head: clippy rc 0; static rc 1 (private-paths: a home path in leg 1's report json),
  fixed in e2e0e3934, static rc 0.
* Kits (step 1): keke `snap-20261201.2`, mei `snap-20261201.2` and `snap-20261201.2-role`: mismatches 0, lint 0 on all
  three. Scripts in `~/w/.scratch/RELEASE-SNAPSHOT-1201B-2/` (kit.sh forbids be4224934 and 4695df006; hosts.toml;
  start.sh; status.sh; only.txt unchanged from 1201A).
* Driver started 13:04:21Z (agent side, setsid, `--wait --interval 60`, every step but `source`). Resumable: rerun
  `start.sh` if it died.
* Staged by the driver's `stage` step (done-pass): keke `~/release-staging/snapshot-20261201.2/`, SHA256SUMS -c clean;
  libc6 deb sha256 2df1aae6808f4046..., its libc.so.6 514b314fcb300082..., ld.so 73bbd9436796927f....
* Step 3, versions (staged libc6 deb, readelf --dyn-syms): exp2, expf, exp2f, logf, log2f, powf (libm.so.6) and
  pthread_getattr_np (libc.so.6) each at GLIBC_2.2.5 beside their default versions; the same script on 1201.1's deb
  reports all seven missing (negative control). Script: scratch `versions.sh`.
* Step 3, accept (kanon job `release-snapshot-1201b-2-vm`, rc 0, PROOF PASS; scratch `proof.sh`): a COPY of
  yohane.img (sha256 7b7cf43d...), booted as built (control) and with all 14 libraries of the staged libc6 deb
  written in with debugfs (fixed; installed = deb, mismatches 0; VM libc sha256 = the deb's). The image starts dhcpcd
  at boot (ifupdown). control: `dhcpcd -U eth0` rc 1 ("Connection reset by peer"), kernel `type=1326 ... comm="dhcpcd"
  sig=31 syscall=288` (the control proxy). fixed: `dhcpcd -U eth0` rc 0, `dhcpcd -n eth0` rc 0, 0 type=1326 lines,
  8 dhcpcd processes before and after. ssh login re-check: LOGIN-OK, uid=0(root), "Accepted publickey for root", no
  allocation failure or fatal in the DEBUG3 sshd log.
* Diagnostic boot (kanon job `release-snapshot-1201b-2-diag`, fixed image only): `dhcpcd -U eth0` prints the lease
  (CARRIER, BOUND 10.0.2.15/24, ROUTERADVERT; -4: 277 bytes, -6: 386 bytes), stderr empty, 0 kills. Open
  (INFORMATIONAL, not investigated): in the proof run `dhcpcd -U eth0 > file` left the file empty, and `dhcpcd -U`
  with no interface printed 0 bytes; not compared with the reference.
* allowed.toml, one commit each: A-21 y13 loader debug file 558552 -> 558544 bytes (ld.so changed); A-22 Zen 1
  start-up medians +1..+4 for the reference and libniji alike, every instr_min and fault count unchanged (spread);
  A-23 yl-ref rc 0 -> 1: yl and yl-ref share `$SNAP_RAM/yl` (yu/yl.sh names its dir from a third argument neither
  step passes, and removes it first); this run started yl 5 s after yl-ref, which removed yl-ref's files (its log
  reads yl/last.err). yl (1201.2's debs) bad=0. The expected accept and GLIBC_2.2.5 differences produced no NEW line
  in any step.
* Plants `handoff/RELEASE-SNAPSHOT-1201B-2-plants.txt` (4).

## Open / next step
Nothing left for this story. For later stories (optional, not done here, blocker snapshot):
* steps.toml: give yl-ref (or yl) a third argument so the two use separate `$SNAP_RAM/yl-*` dirs (A-23's cause).
* dhcpcd `-U` output to a regular file was empty in the proof run, and `-U` with no interface printed 0 bytes;
  compare against the reference with a black-box probe before calling it a defect.

## Not to redo
Kits, driver start, staging, versions and VM proofs, allowed.toml A-21..A-23, the yl-ref root cause. kanon scratch
`/var/tmp/claude-rs1201b2` is removed (logs in kanon `~/logs/release-snapshot-1201b-2-{vm,diag}.log`).
