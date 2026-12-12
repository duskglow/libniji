# DLOPEN-NAMETOOLONG: dlopen of a too-long name reports the truer error

Branch task/dlopen-nametoolong, head ba304c89c (+ this handoff commit). Role mei:~/w/s1 (synced at
ba304c89c). Jobs this run: mei gate-3/plants-3 (killed, superseded), gate-4 (red: check 14),
gate-5 (red: check 15), plants-5 (outcome not read), t15 (single test, shows check 15's text).

## Probe (tools/probe/dl/nametoolong/run.sh SCRATCH target/niji; 18 rows, glibc vs niji's ld.so)
The reference gives "<name>: cannot open shared object file: File name too long" (errno stays 0) for:
a path with a component past NAME_MAX (rows 1, 5), a path of PATH_MAX bytes or more (2, 15), a bare
name past NAME_MAX through LD_LIBRARY_PATH or the default search (7, 8, 9). Not-found text stays for:
controls (3, 10, 14 = 4095 bytes), a missing directory before the long component (4), a search
candidate past PATH_MAX built from a long LD_LIBRARY_PATH dir (11, 12), a search mixing a too-long and
a missing candidate, either order (16, 17). The matrix has NOT been rerun on any head with the fix.

## Done (do not redo)
- `find` (crates/boundary/src/ld/dlopen.rs): too long when every candidate the kernel saw was refused
  ENAMETOOLONG (`Found::TooLong` from `candidate`), or (ba304c89c) when a path given whole, with no
  `$`, is PATH_MAX bytes or more (PathBuf refuses it before any open; rows 2, 15). Text
  `niji_ld::dlopen::NAME_TOO_LONG`. Gate-5 shows check 14 now passes.
- Test checks 13-16 in `s27_1_c_1_dlopen_loads_and_refuses_with_texts`; the program's run path
  is now `{dir}:{dir}/a*303` so check 16 is the mixed search (b2d617398).
- D-27.119 written (plan/07-decisions/s26-29.md, reserved via ops). 5 plants in
  handoff/DLOPEN-NAMETOOLONG-plants.txt (check 13 x3, 16, 14).

## Open: check 15 red (the next leg's work)
Check 15 (bare `%0300d.so`, 303 bytes, through the search) gets "No such file or directory": some
candidate failed with an error other than ENAMETOOLONG, so `other` was set. Suspects, in order: a
default or hwcaps directory that does not exist on mei (open of `/missing/<long>` is ENOENT at the
missing component, before the long one), or a candidate `candidate` refuses after opening.
Find which (e.g. strace -f -e openat on the test program, or the probe's row 8 on mei, which has the
same default search but LD_LIBRARY_PATH=$N). Then decide from the probe: rows 7/8/9 say the
reference reports too long for a bare name past NAME_MAX whatever the dirs; the simplest rule that
fits every row may be "a bare name longer than NAME_MAX is too long" (no candidate can open it)
plus the existing all-candidates rule for long directories (rows 16, 17). Check that against rows
4, 11, 12, 16, 17 before adopting it, and update D-27.119 and the plants.

## Still open (not changed here)
- RTLD_NOLOAD: the reference sets a text for every NOLOAD open failure (rows 6, 13, 18); libniji
  sets none. Needs its own story and a ruling (in the report).
- `ld.so PROGRAM` (image.rs `open_program`) keeps its own texts; not probed.

## Next step
Diagnose check 15 (above), fix, push, sync, run gate and plants (labels -6), rerun the 18-row probe
on that head (expect all rows equal except 6, 13, 18), then precheck and `ops handback-check`.
