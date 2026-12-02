# RELEASE-SNAPSHOT-1202A-CDIFF: the two NEW cdiff rows of published snapshot 2026-12-02.1

Branch `task/release-snapshot-1202a-cdiff`. The change is commit bad3d513a (tools/snapshot/allowed.toml A-31, A-32);
this note and the report sit on top of it.

## Result

The two rows (`inetutils ac:.:gl_cv_func_getcwd_path_max` no, `h:config.h:HAVE_MINIMALLY_WORKING_GETCWD` UNDEF,
libniji-vs-both) come from the same cause as A-28 (libunistring, 2026-12-01.3): one conftest was killed by its own
alarm. The root-built libc did not change. Verdict on a copy of `RELEASE-SNAPSHOT-1202A/st021`, made in this story's
scratch so the 1202A run's files are untouched:

    SNAPSHOT-READY 10d81ffb254194c9520149fad32d24553a0120f4
    steps: 114 pass, 0 fail, 0 not run; differences: 0 new, 26 recorded

Before the change (the coordinator's run at 07:37Z): `NOT-READY: cdiff`, 2 new, 24 recorded.

## Evidence

1. The 1202.1 cdiff run dir on mei (`/mnt/zram/claude/snap-20261202.1/cdiff-1/pkgs/inetutils/out/*.tar`), each side's
   config.log, the "getcwd handles long file names" check:
   niji `$? = 0` (compile), `$? = 142` (run), result no. stockA, stockB and s239: `$? = 0`, `$? = 0`, result yes.
2. Every config.log in the run (438 packages × 4 sides, script `~/work/RELEASE-SNAPSHOT-1202A-CDIFF/count142.sh`):
   exactly one `$? = 142`, the one above.
3. The same run with the same libc: 12 other packages (bison, coreutils, cpio, cvs, findutils, gettext, libunistring, m4,
   man-db, sharutils, tar, wget) answer yes to the same check on the niji side.
4. mei job `rs1202a-cdiff-rep1` (rc 0, script `cdrep.sh`): the run's cdiff tool unchanged, inetutils alone, 6 runs in
   parallel on the same Skylake-SP host, with the staged 1202.1 system debs (sha256-checked against debs.sha, which
   are cdiff's inputs). niji `yes [$? = 0]` 6/6, stockA and stockB `yes [$? = 0]` 12/12, and no `$? = 142` in any
   of the 18 config.logs.

## Optional item (report only)

- How long that conftest takes is not in the logs: config.log has no timestamps, and only whole configure times are
  logged. inetutils' configure in the snapshot run took 752 s (stockA, which includes setup), 831 s (stockB),
  953 s (niji) and 807 s (s239). Repeated with no other load, each side took 124–139 s (niji 133–136 s). So
  the snapshot ran at 6–7× the unloaded time, and that load is the likely cause of the missed alarm.
- No systematic niji-side slowdown: over the 407 packages that configured on all four sides, the niji-side time
  is 31223 s, against 29512 s (stockB) and 31285 s (s239), a niji/s239 ratio of 0.998.
- A structural fix that would end this class of row: when a side's config.log shows a conftest that ended by a
  signal (`$? = 128+n`, for example 142) and the probe it decides differs from the other sides, cdiff reruns that
  package (or that side) once before comparing. If the rerun agrees, it drops the row and logs a "retried" note. If
  the rerun still differs, it keeps the row. The cost is one package reconfigure per such event (rare: one per run
  in the last two runs). A second option is to run cdiff with fewer parallel packages (`-j`), which costs wall time
  on every run. I recommend the rerun. Not implemented here.

## Decisions in force

- A-31: row-added, serial `^2026-12-02\.1$` only. A-32: the same two inetutils keys as row-removed with no serial,
  because the next snapshot compares against 1202.1's kept rows. A real getcwd regression would still show as
  row-added at any other serial, and in the 12 other packages that run the check.

## Open / not to redo

- Do not rerun the repeats. The next step is the coordinator's: record 2026-12-02.1 as READY using the verdict
  above. The published debs were not touched and nothing was restaged.
- Scratch: `/home/claude/w/.scratch/RELEASE-SNAPSHOT-1202A-CDIFF/` (state copy st021, verdict-after.txt, secs.txt),
  mei `/mnt/zram/claude/RELEASE-SNAPSHOT-1202A-CDIFF/rep-1`.
