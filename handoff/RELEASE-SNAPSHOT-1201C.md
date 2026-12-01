# RELEASE-SNAPSHOT-1201C: snapshot 2026-12-01.3 of faad8ee91, the first with the source package and root-built .debs

Branch `task/release-snapshot-1201c`. Snapshot head `faad8ee91495c2bb0747802592763f3d06f4cf50` (origin/next at the
start; it differs from 1201.2's 915c1dde6 in handoff/ and allowed.toml only), serial **2026-12-01.3**, previous
1201.2 (`~/w/.scratch/RELEASE-SNAPSHOT-1201B-2/st012`). Role mei:~/w/s1 (Skylake-SP). State dir
`~/w/.scratch/RELEASE-SNAPSHOT-1201C/st013`; scripts there (kit.sh, lint.sh, hosts.toml, start.sh, status.sh, the
kit's debs.sh/debs-in.sh/debs-user.sh/plants.sh as copied, allow.py, commit-allow.sh).

## Decisions in force
* Coordinator #9060 (my challenge): the brief's "byte-identical to debs.sh's" could not hold (debs.sh built on the
  role host: Ubuntu gcc 13.3, rustc 1.99.1). Replaced by: the snapshot ships and validates the .debs built from the
  .dsc in the clean offline trixie root with rustc 1.95.0; the blocking proof is .dsc build == build.sh (both
  flavours) in the same root.
* steps.toml: `source` blocking (own commit), runs before `debs` (debs needs source); relay carries `debs/source/*`;
  debs.sha covers the 9 .debs and the 3 source files (pull checks them, stage stages them).
* Role kit `debs.sh` (kit only, not in the repo): mmdebstrap --mode=unshare buildd trixie from the LAN mirror, rustup
  1.95.0 minimal copied to /opt/rust, `unshare -n`, uid 1000 with no home (proof-a4's recipe); dpkg-buildpackage -b
  and build.sh system/coexist side by side in the root; cmp of each .deb; then the old checks unchanged.
* Role kit `plants.sh`: builds the system-flavour products on the host first when absent (the kit plants package
  `$SNAP_KIT/debs/system-work/src/target/niji`, which the old host debs.sh left behind). Those products are not staged.
* `tools/snapshot/kit/source.sh` prints `SOURCE: RESULT bad=N` (a bare `bad=0` is not a result line, so the blocking
  rule found no value: interim FAIL, fixed, step rerun as attempt 2, same three files).
* allowed.toml A-24 (debs lines), A-25 (source new step), A-26 (y13 loader debug file 558544 -> 555608 bytes: other
  compilers), A-27 (Zen 1 start-up median spread; measured libc.so.6/ld.so byte-identical to 1201.2's).

## Results
* Step 2 comparison (root, 19:05Z): 9 of 9 .debs from the .dsc byte-identical to build.sh's in the same root; staged
  .debs = these. Source files (sha256): `niji_2.39+niji20261201.3-1.dsc` 7d5c28ea7964ba21...,
  `niji_2.39+niji20261201.3.orig.tar.xz` 795ca9a1a84e1cf0..., `niji_2.39+niji20261201.3-1.debian.tar.xz`
  7d6e456bec87daec.... Staged on keke `~/release-staging/snapshot-20261201.3/` (14 files, SHA256SUMS -c: 12 OK);
  libc6 deb 4da14eb1f0d2f83c..., its libc.so.6 9a24fb746ad834fa..., ld.so 13c9382e6a2d4548....
* Verdict: see the report json (`result`) and the hand-back.
* Own jobs (mei) on 6e45fa280: `release-snapshot-1201c-gate-2` rc 0 (8 suites, 747 passed, affected: ok),
  `release-snapshot-1201c-plants-2` rc 0 (3 of 3 CAUGHT). Superseded: `-gate`, `-plants` (91f0521d1, also green).

## Open (not done; optional for later stories)
* Steps that use `products.tgz`/the role tree (start-up counts, gate, cdiff's libniji side if it uses the tree)
  measure the role host's build of the head (pinned rustc 1.99.1, gcc 13.3), not the root-built binaries the .debs
  carry. Making them use the staged .debs' binaries is a separate change.
* `debs-user.sh` could copy the root's system products out, so the plants package the staged products and need no
  host build (plants.sh's fallback, ~16 min).
* heapnode, fp, yhc, drp, drp-ref, g14b, g14bstock and the others with rc != 0 match 1201.2 (rc == prev).

## Not to redo
Kits (mismatches 0, lint 0), the root build and comparison, staging, allowed A-24..A-27.
