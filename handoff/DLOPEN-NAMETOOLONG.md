# DLOPEN-NAMETOOLONG: dlopen of a too-long name reports the truer error

Branch task/dlopen-nametoolong, fix head 81dd13ff1 (+ this handoff commit). Role mei:~/w/s1 (synced at
81dd13ff1). Jobs on the fix head: mei dlopen-nametoolong-gate-6, dlopen-nametoolong-plants-6.
Superseded: gate-3/plants-3 (killed), gate-4 (red: check 14), gate-5 (red: check 15), plants-5 (older
head), t15 (diagnosis).

## Rule in force (D-27.119, `niji_ld::dlopen::miss_too_long`)
A miss is reported "<name>: cannot open shared object file: File name too long" when:
- a bare name is past NAME_MAX (every candidate ends in it; a candidate failing other than
  ENAMETOOLONG is in a missing directory, e.g. absent glibc-hwcaps subdirectories): rows 7-9;
- a path given whole (no `$`) is PATH_MAX bytes or more (PathBuf refuses it before any open): rows 2, 15;
- otherwise every open the kernel saw failed ENAMETOOLONG: rows 1, 5; a search that also met a
  missing candidate keeps not-found (16, 17); unbuildable search candidates skipped (11, 12).
Candidates are still opened for a long bare name (a file system may allow longer components).

## Diagnosis of check 15 (done)
strace on mei: niji's default search tries `<dir>/glibc-hwcaps/x86-64-v{4,3,2}/<name>`; those
directories do not exist, so ENOENT set `other` and the all-candidates rule said not-found.
The test's run path is now `{dir}:{dir}/nodir:{dir}/a*303`, so check 15 meets a missing directory
on every host (not only where hwcaps directories are absent).

## Plants (handoff/DLOPEN-NAMETOOLONG-plants.txt, 6)
generic text restored (13), too-long not kept (13), path cause dropped (13), whole path (14),
bare-name rule dropped (15), mixed search too long (16).

## Still open (not changed here)
- RTLD_NOLOAD: the reference sets a text for every NOLOAD open failure (rows 6, 13, 18); libniji
  sets none. Needs its own story and a ruling.
- `ld.so PROGRAM` (image.rs `open_program`) keeps its own texts; not probed.

## Next step
Done: gate-6 rc 0 (covers niji-ld::dlopen), plants-6 6/6 CAUGHT, 18-row probe on mei at 81dd13ff1:
all rows equal the reference except 6, 13, 18 (RTLD_NOLOAD, above). Remaining: none for this story
beyond precheck and `ops handback-check` on the final head.
