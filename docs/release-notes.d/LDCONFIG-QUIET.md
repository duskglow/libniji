---
section: changes
---
- **A plain `ldconfig` run is quiet:** without `-v`, `ldconfig` no longer prints its scan diagnostics: a configured
  directory that does not exist or cannot be listed (`Can't stat ...`, `Can't open directory ...`), a directory
  reached more than once (``Path `...' given more than once``, which on a merged-`/usr` system included `/usr/lib`
  after `/lib`), and the dynamic linker found in a scanned directory. `-v` prints them as before, as stock does, so
  `libc-bin`'s postinst no longer shows them on an upgrade. A configuration file that exists but cannot be read
  is now reported, with or without `-v` (`Warning: ignoring configuration file that cannot be opened: ...`), as
  stock does; it was skipped silently before. The cache written is unchanged.
