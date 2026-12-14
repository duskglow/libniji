# LD-RUNPATH-OWN-DIR: team #148, "version GLIBC_PRIVATE not found (required by libc.so.6)"

Branch `task/ld-runpath-own-dir-2` (LD-RUNPATH-OWN-DIR-2; it carries `task/ld-runpath-own-dir` and the fix for
review CR-LD-RUNPATH-OWN-DIR-R1). Verdict: COMPLETE. The change is a diagnostic, as ruled on #12544. The owner
confirmed on 12-14 that the pinning rule stays ("LD_LIBRARY_PATH should be sufficient").

## Cause (mei, stock trixie host)

The brief's premise was a second copy of an object, found by path through `DT_RUNPATH`. That is not the
cause, and the identity match in `crates/boundary/src/ld/link.rs` works.

- A system-flavour loader (`NIJI_PREFIX=/`, `NIJI_LIBDIR=lib/x86_64-linux-gnu`, as the snapshot ships it)
  started from a directory X that is not its install directory pins `libc.so.6` to
  `/lib/x86_64-linux-gnu/libc.so.6` (D-27.16, D-X.95, ruling #7280, COMPAT-37). On a stock host that file is
  the reference's C library. That library needs `GLIBC_PRIVATE` of the loader, and libniji's loader does
  not define it.
- The failure has nothing to do with `DT_RUNPATH`: `DT_RUNPATH=X`, `DT_RPATH=X` and a program with neither
  all fail the same way. `LD_LIBRARY_PATH=X` runs. Stock runs in all four shapes.
- The coexist niji6 layout is not affected. I checked it with an overlay on `/usr/lib` inside `unshare -r -m`:
  every shape ran, 7 of 7. A system install is not affected either.

## Change

- `niji_ld::start::foreign_pinned` decides when a missing version is this case: a version of the loader,
  required by a pinned soname. libniji's own libraries need no version of the loader.
  `start::foreign_pinned_report` builds the text.
- `crates/boundary/src/ld/link.rs`: the `VersionError::Missing` arm of `finish` calls the cold, diverging
  `fail_missing_version`, which asks the predicate and prints either the plain version error or:
  ``ld.so: <path>: not libniji's C library (it needs version `GLIBC_PRIVATE' of ld-linux-x86-64.so.2); this
  loader takes its own libraries from <prefix>/<libdir>: to run a loader not installed there, set
  LD_LIBRARY_PATH to the loader's directory``. The exit status stays 1. `finish` is back to its size on next
  (code health D-X.233); a start that passes the version check runs no new code.
- Tests (`crates/ld/tests/ldso_run.rs`): `ldso_run_aux_rewrite_and_env` covers the decision (pinned
  requirer, unpinned requirer, no soname, a provider that is not the loader) and the exact text.
  `ldso_run_foreign_pinned_libc_named` covers the start path end to end with the ordinary dev build: a
  program run under `target/niji`'s loader with `LD_LIBRARY_PATH` naming a scratch directory that holds a
  copy of the host's `libc.so.6` (`LD_LIBRARY_PATH` overrides the pin outside secure mode) gets status 1 and
  the text, not the plain version error. It skips with the reason when the host's `libc.so.6` needs no
  version of the loader (readelf -V). The earlier claim that no automated end-to-end test was possible was
  wrong.
  Plants: `handoff/LD-RUNPATH-OWN-DIR-plants.txt` (predicate, 2 of 2 caught) and
  `handoff/LD-RUNPATH-OWN-DIR-2-plants.txt` (the call in link.rs disabled, caught by the end-to-end test).
- End to end, as a diagnostic run on mei (system-flavour products copied to a scratch directory): the
  `DT_RUNPATH`, `DT_RPATH` and plain shapes print the text above with rc 1, `LD_LIBRARY_PATH` runs, and stock
  runs.

## Review notes left open (CR-LD-RUNPATH-OWN-DIR-R1, not blocking; the coordinator scoped the leg to the blocker)

- The predicate relies on libniji's pinned libraries needing no version of the loader; nothing enforces it
  (a product check reading their verneed would).
- The advice to set `LD_LIBRARY_PATH` is ignored in secure mode, and in the test's shape `LD_LIBRARY_PATH`
  itself chose the foreign file.
- The predicate's asserts still sit in `ldso_run_aux_rewrite_and_env`. Note 1 (two functions named
  `foreign_pinned`) is resolved: the reporter is now `fail_missing_version`.

## Not done here

- `dlopen` of a pinned soname that resolves to a foreign libc still gives the plain version error. The
  finding concerns the start only.
- The owner's decision closes the pin-to-own-directory option.

## Next step

None for this story.
