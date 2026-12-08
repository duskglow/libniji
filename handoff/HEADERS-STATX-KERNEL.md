# HEADERS-STATX-KERNEL: `struct statx` from <sys/stat.h> follows the kernel headers (xfsprogs)

**State (shift 2 end):** branch task/headers-statx-kernel; the fix is implemented and committed (commit "Take struct
statx, PR_* and SO_* from the kernel's UAPI headers when installed" + "Move the D-X.117 extension to its record").
Role keke:~/w/n2. Probe scripts/outputs: keke:~/work/HEADERS-STATX-KERNEL/ (copies in `.scratch/HEADERS-STATX-KERNEL/`).
Claim #3 on the team channel (still open: close it with a `note` at hand-back).

## Done (do not redo)
* Premise confirmed (shift 1). Probes after the change on the synced tree (labels -p2, -q1, rc 0):
  statx probe (probe.py, 18300 units/mode): k68 0 DIFF, k612 0 DIFF, hidden 0 DIFF (C and C++ configs).
  prctl/socket probe (probe2.py, 21996 units/mode): k68 0 DIFF, k612 0 DIFF; hidden2 (linux/prctl.h + asm/socket.h
  hidden): 16025 rows stock=no niji=yes (stock does not compile without them; libniji did and does) = INFORMATIONAL.
* Stock pinned: sys/prctl.h includes linux/prctl.h in every config; sys/socket.h includes asm/socket.h exactly under
  __USE_MISC (20 configs); sys/stat.h includes linux/stat.h under __USE_GNU. Same in libniji now, via __has_include.
* xfsprogs 6.13 io/stat.c (xfs.sh; deps liburcu-dev/uuid-dev fetched by fetch2.sh, label -fetch2): libniji rc 0 with
  6.12 and 6.8 kernel headers (configure's OVERRIDE_SYSTEM_STATX mirrored: on with 6.8 only); with next's old
  sys/stat.h it fails with 6.12 ("no member named stx_atomic_write_unit_min") = Yohane's report, both ways proven.
* header_check whole on the change: 0 failed of 28607 (label headers-statx-kernel-hc, on the first commit's tree;
  the record move since changes no header).
* Test: spec/tools/header_checks/s07.d/40-kernel-uapi.py (units: kernel taken; problems: hidden fallback shape, stub
  newer-kernel headers both orders, 43-scalar negative). P8 cells: s07 sys/stat.h linux/stat.h, s12 sys/socket.h
  asm/socket.h. Plants file handoff/HEADERS-STATX-KERNEL-plants.txt (10 plants). Release note added.
* Decision: D-X.117 extended in records/decisions/D-X/D-X.117.toml (plan/07-decisions/*.md is train-owned: team #5).

## Jobs started on keke (check them; they ran on the FIRST commit 58c2a854d)
* headers-statx-kernel-pre (cargo xtask precheck) and headers-statx-kernel-plants (dir
  /dev/shm/claude/HEADERS-STATX-KERNEL/plants-1). The record move came after: rerun precheck on the final head;
  the plants stay valid only if no plant's file changed (true: the move touched only the records/plan files), but
  name them honestly (a plants run on an older head goes on SUPERSEDED unless rerun on the final head).

## Next steps (exact)
1. `~/bin/jobwait headers-statx-kernel-pre headers-statx-kernel-plants`; read the logs' tails. Fix any red
   (a plant whose msg does not match: adjust the msg regex to the FAIL line it really prints, rerun plants).
2. Sync the final head, start the gate: label headers-statx-kernel-gate, `cargo xtask affected --run` (developer
   flow step 4); rerun plants on the final head (headers-statx-kernel-plants2, dir plants-2) if anything changed.
3. Report json handoff/reports/HEADERS-STATX-KERNEL.json; `ops handback-check`; `team read --open`; post a note
   closing claim #3; hand back COMPLETE with JOBS: keke:headers-statx-kernel-gate, keke:headers-statx-kernel-plants
   (+ -hc, -p2, -q1 as probe evidence). INFORMATIONAL: hidden2 (stock needs linux/prctl.h and asm/socket.h, libniji
   does not); libniji alone pulls linux/sched/types.h (pthread.h, sched.h, spawn.h, thread_db.h) from the shift-1
   sweep; other kernel headers stock pulls directly (sweep s0) carry no names that differ between 6.8 and 6.12.
