# DSC-BINNMU: the .dsc builds as a binNMU (Yohane's sbuild --append-to-version=+0yohane1)

Branch `task/dsc-binnmu`, code commit `bbbbdbc70` (handoff commits on top). Role mei:~/w/s1. Scratch: mei
`~/work/DSC-BINNMU/` (p.sh, v.sh, in.sh, user.sh: the root proof), `/mnt/zram/claude/DSC-BINNMU/` (root1/out:
before/after/nmu debs, .changes, logs; root1/c: check logs, lintian; plants-1).

## Change
* `tools/deb/changelog.sh` (new; debian/rules' reader): the snapshot entry is the first entry that is not
  binary-only (deb-changelog(5)), and it must name the commit. binNMU entries are skipped even when their text names
  a commit (stricter than "the first entry that names one": a binNMU message mentioning a commit cannot become the
  source). Refused: a sourceful entry above the snapshot's, a top version that does not extend the snapshot's, a
  suffix outside `+[A-Za-z0-9.+~]+` (a `-` would move the revision). Prints `COMMIT VERSION TIMESTAMP [SUFFIX]`.
* `debian/rules`: serial, revision and the version's date (NIJI_DEB_SOURCE_EPOCH) come from the snapshot entry.
  The suffix goes to build.sh as NIJI_DEB_BINNMU. SOURCE_DATE_EPOCH stays dpkg-buildpackage's (the binNMU entry's
  time; Yohane's point 4). The version check expects `libc6_<V+S>_amd64.deb` and `locales_<V>_all.deb`.
* `tools/deb/build.sh`: validates the suffix. The version's date and the packaged changelog's (version and date)
  are the snapshot's, so a binNMU's data members equal the plain build's except for file times. The .deb name
  takes each package's own Version.
* `tools/deb/manifest.py`: `package_version` gives Architecture: all packages V and all others V+S. In
  `relations`, each `$version` in a relation field becomes its target's version (unknown target: error), and
  Provides takes the package's own version. `check --binnmu S` derives each package's source version, fails a
  missing suffix, and fails debs of more than one source version. `check-system.sh DIR --binnmu S` passes it on
  and checks the versions.
* niji6/niji6-dev: `0.0~snapshot<date>.<n>+<12-hex>+0yohane1`. It sorts above the plain version because a `+`
  sorts after the end of a string (deb-version(5)); the tests prove the order with dpkg.
* control.tsv has no relation on locales or libc-l10n today. The rule is tested with one added in a copy.

## Decisions in force / not redone
* Not sbuild: the root's rustc is rustup's 1.95.0 in /opt/rust, which sbuild's dependency resolution would not
  see. It uses the equivalent binNMU entry (Yohane's header line, `binary-only=yes`) and `dpkg-buildpackage -b`.
* The packaged changelog stays the snapshot's (no changelog.Debian.amd64 file); lintian on the binNMU shows whether
  that matters (see the report).

## Proof (mei, Skylake-SP; one offline trixie buildd root, rustup rustc/cargo 1.95.0, interfaces: lo)
* Job dsc-binnmu-root: source.sh on the base (ac249e689) and on this tree, both as commit bbbbdbc70, serial 2,
  epoch 1796205600. In the root, three dpkg-buildpackage -b runs: before, after, and nmu (after's .dsc with the
  binNMU entry `niji (2.39+niji20261202.2-1+0yohane1) excalibur; urgency=low, binary-only=yes`, dated
  2026-12-03 00:00 UTC). All rc 0.
* Plain: `PLAIN: identical=9 of 9`.
* binNMU: libc6, libc6-dev, libc6-dbg, libc-bin and libc-dev-bin are `2.39+niji20261202.2-1+0yohane1`; niji6 and
  niji6-dev are `0.0~snapshot20261202.2+bbbbdbc70b55+0yohane1`; each sorts above its plain version
  (dpkg --compare-versions gt). locales and libc-l10n are `2.39+niji20261202.2-1`, equal to plain. libc6-dev
  Depends `libc6 (= …+0yohane1), libc-dev-bin (= …+0yohane1)`, Provides `libc-dev (= …+0yohane1)`; niji6-dev
  Depends `niji6 (= …+0yohane1)`; locales Depends `libc-bin (>= 2.39)`.
* check-system.sh --binnmu, manifest.py check coexist --binnmu and check-symbols.sh pass on the binNMU debs. The
  check refuses the plain debs told the suffix, the binNMU debs told none, and a binNMU set whose locales
  carries the suffix ("more than one source version").
* root-system.sh on the binNMU system debs (with their plain-version locales and libc-l10n): rc 0; ldconfig -p
  lists libc.so.6; static and dynamic hello print "hello from niji".
* lintian (host's 2.117) on the debs: 20 E / 74 W in both builds; no tag differs once the suffix is removed.
* Gate dsc-binnmu-gate-2 (direct tier, 767 passed); plants dsc-binnmu-plants 10 of 10 CAUGHT. dsc-binnmu-gate
  (first) was red only on the release-note fragment's missing front matter, fixed in f28a757c4.

## Next step
None if the report's jobs are green. If Yohane wants the binNMU entry shipped (changelog.Debian.amd64.gz), that
needs a manifest row and a decision.
