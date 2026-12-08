# HEADERS-LSEEK-AND-SYSCALL-NAMES-2: handoff

Branch task/headers-lseek-and-syscall-names-2 (continues task/headers-lseek-and-syscall-names). Role mei:~/w/s3.

## Done
- Merged origin/next; docs/differences-from-glibc.md taken back to next's (empty diff).
- Row moved to docs/differences.d/behaviour/sys-uretprobe-and-sys-mseal-sys-syscall-h.md, order 3105 (between the pidfd
  struct timespec row, 3100, and the _SIGSET_NWORDS row, 3110). Cell text identical to the hand-added row.
- Proof: records-gen on mei renders the row (1 match in target/records-views/docs/differences-from-glibc.md);
  static ok; gate headers-lseek-and-syscall-names-2-gate rc 0 (affected: ok).
- No code changed, so no new plants (the first story's 3 plants stand).

## Next step
None: handed back.
