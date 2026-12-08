# RELEASE-SNAPSHOT-1201C-CDIFF: the two NEW cdiff rows of snapshot 2026-12-01.3

Branch `task/release-snapshot-1201c-cdiff`; the change is commit 8d37ca4f3 (tools/snapshot/allowed.toml A-28, A-29);
this note and the report sit on top of it.

## Result

The two rows (`libunistring ac:.:gl_cv_func_getcwd_path_max` no, `h:config.h:HAVE_MINIMALLY_WORKING_GETCWD` UNDEF,
libniji-vs-both) were one conftest killed by its own alarm in the 1201.3 run, not a getcwd change in the root-built
libc. Verdict on 1201.3's state with A-28/A-29 (run on a copy of `RELEASE-SNAPSHOT-1201C/st013` in this story's
scratch, so the 1201C run's files are untouched):

    SNAPSHOT-READY faad8ee91495c2bb0747802592763f3d06f4cf50
    steps: 114 pass, 0 fail, 0 not run; differences: 0 new, 57 recorded

Before the change, the same command with next's allowed.toml: `NOT-READY: cdiff`, exactly the two NEW lines.
The staged files on keke (`~/release-staging/snapshot-20261201.3/`) were not touched.

## Evidence

1. 1201.3 cdiff run dir on mei (`/mnt/zram/claude/snap-20261201.3/cdiff-1`), libunistring config.log, result lines
   only: the long-file-name check's conftest exited `$? = 142` (SIGALRM) on the niji side; stockA and s239 ran it to
   `$? = 0`. Across all 438 packages × 4 sides, that is the only `$? = 142`.
2. Same run, same 1201.3 libc: the same check answers `yes [$? = 0]` on the niji side of 12 other packages (bison,
   coreutils, cpio, cvs, findutils, gettext, inetutils, m4, man-db, sharutils, tar, wget).
3. keke job `rs1201c-cdiff-rep1` (rc 0): the cdiff tool unchanged, libunistring alone, 4 runs per build in parallel,
   same host and the same in-chroot directory. niji: `yes [$? = 0]` 4/4 with the staged 1201.3 debs (sha256 equal
   to cdiff's inputs), 4/4 with 1201.2's. Stock A/B: 16/16 yes.
4. keke job `rs1201c-cdiff-deepcwd` (rc 0): my own getcwd probe (`~/work/RELEASE-SNAPSHOT-1201C-CDIFF/deepcwd.c`)
   on trees of 4091, 4293, 8333, 16514, 33078 and 66004 bytes. Buffer 256 KiB: exact path. Buffer PATH_MAX: NULL with
   ERANGE once past 4096. `NULL, 0`: exact path. The same for stock 2.39, 1201.3 and 1201.2, 3/3 repeats each,
   every call under 8 ms CPU.

## Decisions in force

- A-28: row-added, serial `2026-12-01.3` only. A-29: the same two keys as row-removed with no serial, because the next
  snapshot compares with 1201.3's kept rows and a removed libniji-vs-both row means libniji agrees with both
  references again. A real getcwd regression would still show as row-added at any other serial, and in the 12
  other packages that run the same check.

## Open / not to redo

- Why the conftest hit its alarm once is not known beyond "under the snapshot's load on the Skylake-SP host". Its
  run time relative to the alarm was not measured (I did not read the test text). Not needed for the verdict.
- Do not rerun the getcwd repeats. Step: release the staged 2026-12-01.3 with the READY verdict above.
