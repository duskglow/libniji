# HEADERS-LARGEFILE-SOURCE (libniji#32): _LARGEFILE_SOURCE declares fseeko and ftello in every mode

Branch `task/headers-largefile-source`; code head 388f7fa9b (08fc9595e the change, 388f7fa9b the condition_is_exact test sized from LEVEL_COLS after gate 1 found its 11 hard-coded columns); this note and the report sit on top.

## What was wrong
The cause was the configuration model, not `<stdio.h>`. No probed configuration set `_LARGEFILE_SOURCE` without
XSI >= 500, so headers-gen could not write a condition that tests it: fseeko and ftello came out as
`__NIJI_POSIX >= 200112 || __NIJI_XSI >= 500`.

## Change
- `spec/tools/header_probe.py`: adds the configurations `lfs` (`-std=c17 -D_LARGEFILE_SOURCE`) and `lfs64strict`
  (`-std=c17 -D_LARGEFILE64_SOURCE`), with the same ids and flags as feature_probe.py. Adds `--splice`, which merges
  a `--configs` run into the committed tables: committed rows are kept, and only `-` (empty-unit) rows are new.
  A splice adds configurations, not candidates. The first run without that rule added 350 rows of names the
  committed table never probed (candidate drift). They are not LFS effects, so they were left out.
- `spec/abi/ftm-configs.tsv` and `visibility.tsv`: both configurations probed on the reference (mei) and spliced in.
  One row added (`- _LARGEFILE_SOURCE`).
- `features.h.in`: adds `__NIJI_LFS` (XSI >= 500 or `_LARGEFILE_SOURCE`); `__USE_LARGEFILE` follows it. Adds an
  `lfs` column to `headers/levels.tsv`, `LEVEL_COLS` (cond.rs) and header_check's `COLS`.
- Generated headers (12 files): fseeko and ftello are gated on `POSIX >= 200112 || LFS`, and lockf64 on LFS.
  With `_LARGEFILE64_SOURCE` alone in a strict mode, the reference does not show `off64_t` and the other
  POSIX-mode names, and the generated headers no longer do either.
- Test: `FEATURES lfs <flags>` in `spec/tools/header_checks/features.py` covers libniji#32's matrix plus
  `_LARGEFILE64_SOURCE`: 10 flag sets × 6 names, with the expected cells taken from a black-box probe of the
  reference. It passes with `--reference` and against libniji. Plant `lfs-gate` (the `_LARGEFILE_SOURCE` test
  removed from `__NIJI_LFS`): CAUGHT.

## Not done / open
- aom's actual `aomenc.c` compile line was not run. `pkgsrc_root.sh aom` failed on mei and I had no budget left
  to look into it. The matrix row `-std=c99 -D_LARGEFILE_SOURCE -D_FILE_OFFSET_BITS=64` checks the same two
  declarations aom needs. Yohane's rebuild of aom is the real proof.
- Cost: 2 more configurations in ftm-configs, so the header_check units grow by about 5% (42 configurations
  instead of 40). Not measured.

## Next step
Land once the gate is green. Nothing to redo. Do not re-run a full header_probe to "refresh" visibility.tsv: the
committed table carries hand-recorded rows (PROVENANCE). Use `--configs ... --splice`.
