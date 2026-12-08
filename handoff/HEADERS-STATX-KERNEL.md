# HEADERS-STATX-KERNEL: `struct statx` from <sys/stat.h> follows the kernel headers (xfsprogs)

**State (shift 3, hand-back COMPLETE):** branch task/headers-statx-kernel; code head 74d1176da (later commits: this
note and the report only). Role keke:~/w/n2. Probe scripts/outputs: keke:~/work/HEADERS-STATX-KERNEL/.

## Decisions in force
* `<sys/stat.h>` (under `__USE_GNU`) includes `<linux/stat.h>` when `__has_include` finds it; its own `#ifndef
  _LINUX_STAT_H` definition is the reference's fallback shape (42 scalars, 256 bytes, no STATX_MNT_ID_UNIQUE).
  `<sys/prctl.h>` includes `<linux/prctl.h>` (every config), `<sys/socket.h>` includes `<asm/socket.h>` (under
  `__USE_MISC`), each keeping its own definitions as the fallback. Generator: `@@owns KIND:NAME` (xtask/src/headers.rs).
* Recorded as an extension of D-X.117 in records/decisions/D-X/D-X.117.toml (plan/07-decisions/*.md is train-owned).

## Evidence (done; do not redo)
* Probes vs stock 2.39, C and C++, every ftm config: statx (p2) 0 DIFF with kernel headers 6.8, 6.12 and linux/stat.h
  hidden; prctl/socket (q1) 0 DIFF with 6.8 and 6.12. Hidden linux/prctl.h + asm/socket.h: stock fails to compile,
  libniji compiles (INFORMATIONAL).
* xfsprogs 6.13 io/stat.c: builds against libniji with 6.12 and 6.8 kernel headers; with next's old sys/stat.h it fails
  with 6.12 exactly as Yohane reported.
* Final head 74d1176da on keke: gate headers-statx-kernel-gate rc 0 (752 passed, 0 failed); plants
  headers-statx-kernel-plants2 10/10 CAUGHT; precheck headers-statx-kernel-pre2 no red (rc 3: WAIT on the then-running
  jobs); header_check whole headers-statx-kernel-hc3 0 failed of 28607.
* Superseded: headers-statx-kernel-pre (rc 1 on 58c2a854d: train-owned plan file, fixed by 8f796411f),
  headers-statx-kernel-plants (10/10 CAUGHT on 58c2a854d, rerun on the final head), headers-statx-kernel-hc (0 failed
  of 28607 on 58c2a854d, rerun), headers-statx-kernel-hc2 (rc 128: a git step in my job script, not the check).

## Open questions
None. Next step for a continuation: none (lands through the train).
