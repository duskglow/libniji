# LD-RUNPATH-OWN-DIR: team #148, "version GLIBC_PRIVATE not found (required by libc.so.6)"

Branch `task/ld-runpath-own-dir`. Verdict: COMPLETE. The change is a diagnostic, as ruled on #12544. The owner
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
- `crates/boundary/src/ld/link.rs` asks this only on the `VersionError::Missing` path. The cold function
  `foreign_pinned` prints:
  `<path>: not libniji's C library (it needs version 'GLIBC_PRIVATE' of ld-linux-x86-64.so.2); this loader
  takes its own libraries from <prefix>/<libdir>: to run a loader not installed there, set LD_LIBRARY_PATH to
  the loader's directory`. The exit status stays 1. A start that passes the version check runs no new code.
- Test: `ldso_run_aux_rewrite_and_env` in `crates/ld/tests/ldso_run.rs` covers the decision (pinned
  requirer, unpinned requirer, no soname, a provider that is not the loader) and the exact text.
  Plants: `handoff/LD-RUNPATH-OWN-DIR-plants.txt`, 2 of 2 caught.
- End to end, as a diagnostic run on mei (system-flavour products copied to a scratch directory): the
  `DT_RUNPATH`, `DT_RPATH` and plain shapes print the text above with rc 1, `LD_LIBRARY_PATH` runs, and stock
  runs. No automated test covers this end to end: it needs a prefix-`/` build with a multiarch libdir
  and a host whose libdir holds another libc.

## Not done here

- `dlopen` of a pinned soname that resolves to a foreign libc still gives the plain version error. The
  finding concerns the start only.
- The owner's decision closes the pin-to-own-directory option.

## Next step

None for this story.
