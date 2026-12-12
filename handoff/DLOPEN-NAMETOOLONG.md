# DLOPEN-NAMETOOLONG: dlopen of a too-long name reports the truer error

Branch task/dlopen-nametoolong, change commit 23280630b (+ this handoff commit). Role mei:~/w/s1.
Jobs (PENDING at hand-back): mei `dlopen-nametoolong-gate-2` (clippy + `affected --run`),
`dlopen-nametoolong-plants-2` (handoff/DLOPEN-NAMETOOLONG-plants.txt, 3 plants). Re-attach:
`ssh mei '~/bin/jobwait dlopen-nametoolong-gate-2 dlopen-nametoolong-plants-2'`; logs `~/logs/<label>.log`.

## Probe (tools/probe/dl/nametoolong/run.sh SCRATCH target/niji; 18 rows, glibc vs niji's ld.so)
The reference gives "<name>: cannot open shared object file: File name too long" (errno stays 0) for:
a path with a component past NAME_MAX (rows 1, 5), a path of PATH_MAX bytes or more (2, 15), a bare
name past NAME_MAX through LD_LIBRARY_PATH or the default search (7, 8, 9). The not-found text stays
for: controls (3, 10, 14 = 4095 bytes), a missing directory before the long component (4), a
search candidate past PATH_MAX built from a long LD_LIBRARY_PATH dir (11, 12), and a search that
mixes a too-long candidate with a missing one, either order (16, 17). Before: libniji gave the
not-found text in all rows.

## Decision in force (local, D-row not yet written; the rule follows the probe)
The cause is "too long" only when the kernel refused EVERY candidate the search tried with
ENAMETOOLONG (`find` in crates/boundary/src/ld/dlopen.rs; `candidate` returns `Found::TooLong`
as a pass-over signal). Text: `niji_ld::dlopen::NAME_TOO_LONG`, beside FILE_MISSING. Candidates
the loader cannot build (PathBuf past PATH_MAX) stay skipped as before (rows 11, 12 match).

## Open (not changed here; the brief's bar: no other row changes)
- RTLD_NOLOAD: the reference sets a text for every NOLOAD open failure (rows 6, 13 too long;
  row 18 a plain missing path); libniji sets none for any NOLOAD miss. Pre-existing gap: the
  existing test says a NOLOAD miss clears a pending text. Needs its own story and a ruling.
- Rows 16/17 (mixed search) have no test or plant in the gate: the test program has no
  LD_LIBRARY_PATH with a too-long directory. Before landing, check the 18-row matrix against
  this head (`tools/probe/dl/nametoolong/run.sh`); this run did not.
- `ld.so PROGRAM` (image.rs `open_program`) maps open errors to text with its own literals;
  not in scope, not probed.

## Next step
Wait for both jobs; fix any red; rerun the probe matrix on this head (expect all rows except 6, 13,
18 equal); add the D-27 decision row; run `cargo xtask precheck --jobs <labels> --head <sha>`.
