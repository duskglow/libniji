---
section: changes
---
- **A Debian source package:** `tools/deb/source.sh` writes `niji_<version>.dsc`, its orig tarball and its debian
  tarball for a commit, and the same commit always gives the same files. Running `dpkg-buildpackage` on the
  unpacked source builds the nine packages (libc6, libc-bin, libc-dev-bin, libc6-dev, libc6-dbg, locales,
  libc-l10n, niji6, niji6-dev) offline, through the same `tools/deb/build.sh` the snapshots use. Building needs
  Rust 1.95.0 or newer: the workspace now declares `rust-version = "1.95.0"`, the oldest release that builds the
  tree (Rust 1.85 cannot build it), and `cargo xtask precheck` builds the tree with that release. The gate tests
  with 1.99.1, the release pinned in `rust-toolchain.toml`.
