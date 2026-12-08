# DSC-SOURCE-VERSION: Source carries the source version when a deb's version differs

Branch `task/dsc-source-version`, code commit `6e6459f71` (plants results and this note on top). Role mei:~/w/s1.
Scratch: mei `~/work/DSC-SOURCE-VERSION/` (p.sh: the root build, DSC-BINNMU's recipe; v.sh: the checks; in.sh,
user.sh copied from DSC-BINNMU unchanged), `/mnt/zram/claude/DSC-SOURCE-VERSION/root1/` (out: before/after/nmu
debs and .changes; c: check logs, doctored sets, the three reprepro repos), `plants-1/`.

## Change (Debian Policy 5.6.1)
* `manifest.py control` takes `--source-version SV` (default: the flavour's version; required for coexist, which
  dies without it) and writes `Source: niji (SV)` exactly when the package's own version differs from SV
  (`source_field`). Result: niji6/niji6-dev always; in a binNMU every Architecture: amd64 package; locales and
  libc-l10n never; the plain system amd64 packages never.
* `build.sh`: a tree build derives SV with `version.sh system` from the same inputs (what source.sh names the
  .dsc; debian/rules already checks libc6's version equals the changelog's, so no debian/rules change).
  `--products` takes `--source-version` (required for coexist).
* `manifest.py check`: a coexist deb's Source must be `niji (<abi>+niji<date>.<n>-<rev>)` with the date and
  serial of its own 0.0~snapshot version (any revision); the expected control text then comes from control(), so
  a wrong Source fails either way. The one-source-version key includes the coexist source version.
* `check-system.sh`: expects `niji (<v>)` exactly when a deb's Version is not the source version `<v>`.
* Tests (deb_manifest.rs, extended, no new file): the binNMU control test asserts Source for every system package
  (binNMU and plain); the coexist test now uses a serial version with `--source-version`, reads Source/Version of
  plain and binNMU niji6, and repacks niji6 with `Source: niji` and with another snapshot's source version: both
  refused.

## Proof (mei, Skylake-SP; offline trixie buildd root, rustup rustc 1.95.0, interfaces: lo)
* Job dsc-source-version-root: source.sh on the base (bf020e3aa) and on this tree, both as commit 6e6459f71,
  serial 1, epoch 1796205600; dpkg-buildpackage -b before, after, and nmu (binary-only entry
  `+0yohane1 excalibur`, as DSC-BINNMU). All rc 0.
* Job dsc-source-version-proof (v.sh), PROOF bad=0:
  - Plain: identical=7 of 9; niji6, niji6-dev differ only in control line 2 (`Source: niji` ->
    `Source: niji (2.39+niji20261202.1-1)`); data.tar.xz byte-identical; members the same.
  - binNMU: the seven amd64 debs `Source: niji (2.39+niji20261202.1-1)`; locales, libc-l10n `Source: niji`,
    version 2.39+niji20261202.1-1.
  - check-system.sh (plain; --binnmu) and manifest.py check coexist (plain; --binnmu) pass. Doctored libc6
    (binNMU with `Source: niji`; plain with `Source: niji (2.39+...)`) refused by check-system.sh and by
    manifest.py check system.
  - reprepro 5.x (host), unsigned .changes, one throwaway repo per build: before rc=255 with Yohane's message
    (niji6 "lists source version '0.0~snapshot...', but .changes says it is '2.39+niji20261202.1-1'"): the plain
    build was refused too, not just the binNMU. after rc=0; nmu rc=0 (Packages show the Source lines above).
    dpkg-scanpackages agrees.
  - root-system.sh on the binNMU system debs: pass=31 fail=0 (install, ldconfig -p, static and ld.so hello).
* Gate dsc-source-version-gate (direct tier, 762 passed, 0 skipped) on 6e6459f71; plants dsc-source-version-plants
  5 of 5 CAUGHT (handoff/DSC-SOURCE-VERSION-plants.txt).

## Not redone / open
* sbuild not used (same reason as DSC-BINNMU: rustup's rustc in /opt/rust).
* check-system.sh prints `readelf: Error: Unable to find program interpreter name` on stderr in both builds
  (pre-existing; the check passes). Not chased.

## Next step
None if the jobs are green: the snapshot story rebuilds and Yohane retries the reprepro include.
