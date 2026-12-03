---
section: changes
---
- **The Debian source package builds as a binNMU:** a rebuild that puts a binary-only entry on top of
  `debian/changelog` (for example `sbuild --append-to-version=+0yohane1`) now builds. `debian/rules` takes the
  commit and version from the snapshot's entry below it. Every Architecture: amd64 package (libc6, libc6-dev,
  libc6-dbg, libc-bin, libc-dev-bin, niji6, niji6-dev) gets the suffixed version, and so do the `(= ...)`
  relations among them. locales and libc-l10n (Architecture: all) keep the source version, and so does any
  relation on them. A plain build of the same `.dsc` gives the same packages as before.
