# LD-RUNPATH-OWN-DIR: team #148, "version GLIBC_PRIVATE not found (required by libc.so.6)"

Branch `task/ld-runpath-own-dir`, evidence only (no code change). Verdict: DO NOT LAND, RULING NEEDED.

## What was found (mei, stock trixie host)

The brief's premise (a second copy of an object found by path through `DT_RUNPATH`, versions checked
against the wrong instance) is not the cause.

- **Reproduced exactly** with the system-flavour loader the snapshot ships (`NIJI_PREFIX=/`,
  `NIJI_LIBDIR=lib/x86_64-linux-gnu`). Its products are copied to a directory X that is not their install
  directory, and the program's `PT_INTERP` is `X/ld-linux-x86-64.so.2`. Results:
  `DT_RUNPATH=X`, `DT_RPATH=X` and **no search list at all** all fail with
  `ld.so: ld-linux-x86-64.so.2: version 'GLIBC_PRIVATE' not found (required by libc.so.6)`, rc 1.
  `LD_LIBRARY_PATH=X` runs. The stock loader and libc copied to Y the same way run in all four shapes.
- `X/ld-linux-x86-64.so.2 --list` prints `libc.so.6 => /lib/x86_64-linux-gnu/libc.so.6`: the
  **reference's** C library. The pinned sonames resolve to the compile-time `<prefix>/<libdir>` before any
  search (D-27.16, D-X.95, ruling #7280; difference row "libc.so.6, libm.so.6, the placeholder libraries ...",
  COMPAT-37). On a host whose `/lib/x86_64-linux-gnu` holds the reference's libc, that pin loads a second C
  library: the reference's libc next to libniji's loader. That libc's version requirement on the loader
  (`GLIBC_PRIVATE`) is the error. libniji's own `libc.so.6` has no `DT_NEEDED` or version requirement on the
  loader.
- **The coexist flavour is not affected.** I laid out the niji6 package (prefix `/usr/lib/niji`, libdir
  `usr/lib/x86_64-linux-gnu`, `PT_INTERP` through the `usr/lib64` link) with an overlay on `/usr/lib` inside
  `unshare -r -m`. `DT_RUNPATH`, `DT_RPATH` and `LD_LIBRARY_PATH` naming either loader directory all run
  (6 of 6), and so does the plain program.
- Neither is the system install affected: there the pin is libniji's own libc.

So the failure needs a libniji loader running from outside its build's install directory on a host whose
`<prefix>/<libdir>` holds another C library. `DT_RUNPATH` plays no part.

## Ruling needed (trust boundary: rule 9 and ruling #7280)

To make the program run as on stock, the pinned sonames must resolve somewhere other than the
compile-time path. Options:

1. (recommended) Pin to the **running loader's own directory** when the loader was started from a path
   other than its build's install path. Check the program's `PT_INTERP` string (or the command path)
   against the build's known interpreter path(s) with a byte compare. Installed starts then make no
   extra system call and pay no start-up cost. Only a loader run from elsewhere pays to resolve its own
   directory. Secure processes keep `<prefix>/<libdir>`, so rule 9 is unchanged. The gain of the pin,
   "one C library per process, the one installed with the loader", holds better than today. Needs
   changes to D-27.16, to the difference row's text and to the COMPAT-37 wording.
2. Keep the pin and replace the misleading version error with a clear diagnostic when the pinned file is
   not libniji's C library (for example, it has no `NIJI_PRIVATE` version definition). The program still
   fails, unlike stock.
3. No change. Extend the difference row: the start also fails when `<prefix>/<libdir>` holds another C
   library.

## Do not redo

- The coexist reproduction (overlay in `unshare -r -m`) and the system-shape reproduction: the scripts are
  described above. Rebuild them from this note, not from scratch thinking.
- The identity match (`ids`, `FileId`, the interpreter by `DT_SONAME`) in
  `crates/boundary/src/ld/link.rs` works. Nothing here loads the same file twice.

## Next step

Wait for the ruling on #12544. If option 1 is chosen: add an "own directory" resolution to `search::own_lib`'s caller
for the start (`crates/boundary/src/ld/link.rs`) and to `dlopen`, keeping the secure-mode path. Tests: the
system-shape reproduction (prefix `/` products copied to a scratch directory, with `DT_RUNPATH`, `DT_RPATH`,
`LD_LIBRARY_PATH` and none), plus a plant that drops the own-directory resolution.
