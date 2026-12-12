# WRITERS-VERITY-4 (TF-7, the CI red of WRITERS-VERITY-3): handoff

Branch task/writers-verity-4 (on task/writers-verity-3). Head: see the report (handoff/reports/WRITERS-VERITY-4.json).

## The red, explained by measurement
- CI log (train 6adbedc8c, 4911-test pass): `init_dynamic_startup_fault_count_does_not_depend_on_the_file_system` read ext runs
  [53, 53, 52, 53, 53] and tmpfs [53 x5]. The steady count is 53 on both; the test takes the minimum, so one low ext run failed it.
- Eviction probe on the build host (job writers-verity-4-evict-probe3): with ld.so and libc.so.6 dropped from the page cache
  (`sync`, `dd iflag=nocache count=0`), the probe takes 127 minor + 10 major faults on ext4 against 129 + 0 cached; on tmpfs
  nothing is dropped. The test's probe, dropped: 52 minor + 7 major (unrelayed), 53 + 3 (relayed, this head); cached 53 + 0.
- So a run under memory pressure (CI: 20.7 GB written) that reads a page back from storage can count a minor fault fewer. Not
  caused by the ldconfig change: the test stages only ld.so and libc.so.6 and reads no ld.so.cache (LD_LIBRARY_PATH). Minor +
  major is not invariant either, so summing is no fix.

## Fix (the shared measure, not the one test)
- `page_faults.c`: the counted modes are unchanged (the build traces them; their code is a layout key: changing them broke
  STARTUP-TEXT-WINDOWS and WINDOW-BIN-BYTES). Only `relay`, which every faults_env run goes through and the build does not
  trace, prints `majflt <m>` (the relayed run's major faults, from wait4) after the mode's `minflt <n>`.
- `faults_env`: counts only runs with no major fault (`layout_count`), up to 20 runs after the warm-up to get 5; fails, naming
  the runs, if none qualifies. No bound changed. `cargo xtask so` on this head: all 14 layout contracts hold.
- Tests: `harness_fault_line_reads_both_counts_and_nothing_else`, `harness_runs_that_read_from_storage_do_not_count`,
  `init_probe_reports_the_major_faults_of_objects_read_from_storage` (runs `page_faults relay true`; skips on tmpfs with the
  reason). Plants: handoff/WRITERS-VERITY-4-plants.txt (3).

## Not done / open
- heap_meta_products' probes (heap_meta_faults.c, heap_first_faults.c) report minor faults only. They are upper bounds on
  static programs, so a run read from storage can only lower their count (hide a regression), never fail them. LOCAL: they
  parse their own line; a follow-up can run them through the relay and `fault_line`/`layout_count`.
- Earlier legs' open items stand (see handoff/WRITERS-VERITY-3.md).
- Precheck health note (not this branch's code): tier_fns_untagged crates/rt/src/heap.rs::Heap::alloc_small_failed.

## Next
Nothing for this story beyond the jobs named in the report; land after the gate and plants are green.
