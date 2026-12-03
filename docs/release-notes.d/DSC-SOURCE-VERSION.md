---
section: changes
---
- **Each package's `Source` field gives the source version when the package's own version differs:** following
  Debian Policy 5.6.1, a package whose Version is not the source package's now says
  `Source: niji (<source version>)`, so an archive tool (reprepro, dak) can match it to its `.dsc`. This covers
  niji6 and niji6-dev in every build, and in a binNMU every Architecture: amd64 package (libc6, libc6-dev,
  libc6-dbg, libc-bin, libc-dev-bin, niji6, niji6-dev). Packages whose version equals the source version keep
  `Source: niji`: in a plain build that is libc6, libc6-dev, libc6-dbg, libc-bin and libc-dev-bin, and in
  every build locales and libc-l10n.
