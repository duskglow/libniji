# HEADERS-LARGEFILE-SOURCE (libniji#32): _LARGEFILE_SOURCE declares fseeko and ftello in every mode

Branch `task/headers-largefile-source-2` (stacks on `task/headers-largefile-source`). Leg 1 code: 08fc9595e,
388f7fa9b. Leg 2 (review CR-HEADERS-LARGEFILE-SOURCE-R1, both blocking items): 716a45fb3, plus a595639e3 and
9c4daddbc (the plants list). This note and the report sit on top.

## What was wrong
The cause was the configuration model, not `<stdio.h>`. No probed configuration set `_LARGEFILE_SOURCE` without
XSI >= 500, so headers-gen could not write a condition that tests it.

## Leg 1 (in force)
- `header_probe.py`: configurations `lfs` (`-std=c17 -D_LARGEFILE_SOURCE`) and `lfs64strict` (`-std=c17
  -D_LARGEFILE64_SOURCE`), and `--splice` (merges a `--configs` run into the committed tables).
- Both configurations were probed on the reference and spliced into `ftm-configs.tsv`/`visibility.tsv`.
- `features.h.in` `__NIJI_LFS`, plus an `lfs` column in `headers/levels.tsv`, LEVEL_COLS and header_check COLS.
- Generated headers: fseeko/ftello under `POSIX >= 200112 || LFS`. lockf64 is under `POSIX >= 1 && LFS64`
  (fcntl.h, sys/file.h, sys/pidfd.h, unistd.h).
- `FEATURES lfs` matrix test (features.py) and plant `lfs-gate`.

## Leg 2 (this run)
- Splice: a cell the run did not probe is carried forward, never read as "not visible". A committed configuration
  keeps its committed cell. A new configuration takes its base configuration's cell (same flags without -D).
  It fails if there is no base. A header that failed to include shows none of its names. The run lists the
  carried rows that no candidate names. A new include-error row is added. `write_tables` was split out.
- QCMD is now a candidate (`header_probe.d/stage2-gaps-n.py`). `--names QCMD --configs <all 42> --splice` on the
  reference measured it `!time64only` everywhere, its pre-leg-1 row. No other row changed: the include-error rows of
  all 246 headers were re-probed and came out the same, and 0 rows are "not a candidate". The generated
  `sys/quota.h` is back to `#if 1` (`headers-gen --check` ok). The provenance fragment says so.
- Tests (xtask/src/visibility.rs): `probe_splice_carries_unprobed_cells` (the splice rules above) and
  `every_visibility_row_is_a_probe_candidate`, so no row can be hand-kept again without a failure.
- Direct compile on shiki: QCMD is defined on both sides under -std=c17, -std=c17 -D_LARGEFILE_SOURCE,
  -std=c17 -D_LARGEFILE64_SOURCE, -std=c99 -D_LARGEFILE_SOURCE -D_FILE_OFFSET_BITS=64 and -std=gnu17.
- Jobs: gate `headers-largefile-source-2-gate` green (950 tests), plants `headers-largefile-source-2-plants-3`.

## Open (review notes, not blocking; out of this leg's scope by the coordinator's note)
- unistd.h pread and signal.h: under gnu17 + `_LARGEFILE_SOURCE` + `_FILE_OFFSET_BITS=64`, pread now binds to
  `pread`, not `pread64` (no nested FOB64 test). Same behaviour on x86-64, but a different symbol from the
  reference's. Worth a follow-up.
- Variant conditions carry terms their outer guard makes unreachable (fcntl.h posix_fadvise, readdir_r).
- header_check COLS repeats LEVEL_COLS and the levels.tsv header.
- features.py `_lfs` runs 60 separate compiles.
- aom's real aomenc.c compile line was not run. Yohane's rebuild is the proof.

## Next step
Land once the plants are green. Do not re-run a full header_probe to "refresh" visibility.tsv. To add
configurations, use `--configs ... --splice` and read its `splice:` lines on stderr.
