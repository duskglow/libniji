# LOADER-CACHE-SONAME (TF-4) handoff

Branch task/loader-cache-soname-2 (continues task/loader-cache-soname), merged with origin/next (D-X.284 landed).
Role mei:~/w/s3; job labels start `loader-cache-soname-2-`.

## State
- Guard: `niji_ld::search::Via`, `soname_binds`, `library_refused` (crates/trust), image.rs `Bind` (its `refuses_mode` and
  `binds` are the one judge for the start, `--list` and `dlopen` sites), dlopen.rs `candidate`, trusted.rs `report_binding`.
- Review CR-LOADER-CACHE-SONAME-R1 fixed: (1) dlopen runs the writable and soname guards before the already-loaded
  (dev, ino) match, using the loaded node's own soname; (2) pinned names are tried at own_lib tagged `Via::Default`
  (Listed is now only program/environment-named paths and trusted preload dirs); (3) tests prove skip-and-continue with a right
  object in a default directory (bind over /usr/lib).
- Ruling #12688: the secure refusal IS tested end to end. `contain::USER_IDS` (`--map-auto`) maps subordinate gids, so a copy of
  the program with `chgrp 1; chmod 2755` runs in secure mode inside a user+mount namespace that can bind-mount
  (cache, /usr/lib). Covered: default dir, pinned libm.so.6, cache entry, `--list`, `dlopen`; each against a plain run and a
  non-writable library. No test-only hook. Needs newuidmap and /etc/subgid (skips with a note otherwise).
- #12689: the harness set LD_DEBUG for glibc's own tools (their warning); it is now set for the program alone.
- #12690 (decided, in D-X.253): a skipped entry falls to the default directories, not to the cache's next same-key entry.
- Plants: handoff/LOADER-CACHE-SONAME-2-plants.txt, 9 CAUGHT (plants-1 run on mei).

## Not done / open
- Start-up counts vs next (#12691): see the report's informational for what was measured.
- Notes from the review not done: `library_refused`'s `searched` parameter is always true; `Found::Unmapped` counts as no soname.

## Next step
Land after the gate; nothing else owed on this branch.
