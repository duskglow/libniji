# FORKMT-PROBE-PARKED: the forkmt probes fork only after their park thread has parked

Branch task/forkmt-probe-parked (base origin/next bc0da3e34). Test-only: crates/core/tests/oracle/page_faults.c.
Role keke:~/w/n4 (Zen 1).

## Change

* `park` takes a `struct park_arg` in main's frame and stores `parked = 1` as its last memory write before a raw
  `syscall` read (inline asm: no call between the store and the system call, so no stack write the measured fork
  could catch). Main waits for the flag before the first fork.
* The wait is an inline iteration budget (2^28 acquire loads), not a blocking wait. The brief's example (a byte on a
  second pipe, main blocking until it arrives) would hang `tools/hottext/regen.sh`'s traces of `forkmt` and
  `forkmt-parent`: trace_gdb.py runs with `scheduler-locking on`, so a thread the program creates never runs there
  (its header: "A traced path that waits for another thread to run cannot end under this"). Under the tracer the
  budget runs out and the traced function list is unchanged (no call added; the park thread is not traced either way).
* The flag lives on main's stack (a page main has already written), not in `.bss`, so the probe adds no data object
  to the layout or the fork child's pages.

## Bounds

hot_text_bounds.tsv unchanged: the fix removes the late-start faults only; parked, the counts stay 4 (parent) and 7
(child). The gate's data-phase test and the loaded repeat check this.

## Proof

* `handoff/FORKMT-PROBE-PARKED-loaded.sh [runs] [loops]`: links the data-pad probes as
  init_data_clusters_hold_at_every_text_phase does (its dirs kept by an edit of the test in a RAM copy of the tree), then
  runs `page_faults relay forkmt-parent` and `forkmt` N times per pad, idle and with L busy loops in the job's cgroup.
  It fails with LOADED-MISMATCH on any count other than the exact bound. It does what next-keeper's dist83.sh does,
  with the check built in.
* Plant `no-park-wait` (handoff/FORKMT-PROBE-PARKED-plants.txt): budget 0, so the wait is gone; it must be caught by
  the loaded forkmt-parent row. The plants baseline (unmutated) is the loaded run on the final code.

## Results (keke, Zen 1, traced fast build)

* forkmt-probe-parked-loaded-2 (role tree) and the plants-3 baseline: every data pad (0x800, 0x1000, 0x2000, 0x3000),
  200 runs, idle and with 8 busy loops: forkmt-parent 200/200 read 4, forkmt 200/200 read 7.
* Plant no-park-wait CAUGHT (plants-3): forkmt-parent read 4 in only 136-151 of 200 runs per pad under load (the rest 6,
  a few 5 or 7), and 199/200 idle at two pads.
* The traced products build ran regen.sh's forkmt traces with the new wait and ended (so in 242 s): no hang.
* The loaded script first edited hot_text_products.rs in place (restored on exit); precheck rejected every job that
  ran it or overlapped it. It now edits a RAM copy of the tree (target/ linked); the reruns carry -3 / -2 labels.
* An ungrouped build (plants default without `layout:traced`) reads the child as 9: the bounds hold only traced.

## Not redone

The cause (next-keeper #90, perf page-faults per thread): every minflt-6 run was one whose park thread first faulted
after the first fork began.

## Next step

None: all jobs ended green on the final head (gate-2, plants-3, loaded-2; precheck exit 0). Review and land.
