# FAULT-COUNT-NOISE-3: one major-fault rule for the fault probes (design merge with next)

Branch task/fault-count-noise-3 (FAULT-COUNT-NOISE-2's head 0d3a3c2f7 + merge of origin/next). Role mei:~/w/s3.
Head: see handoff/reports/FAULT-COUNT-NOISE-3.json. Earlier records: handoff/FAULT-COUNT-NOISE.md (cause, train
1283), handoff/FAULT-COUNT-NOISE-2.md (fault_count::series, pinning).

## Done (review CR-FAULT-COUNT-NOISE-2-R2 blocking item; coordinator ruling at the cap)

* Step 0: clippy and static green on the inherited head 0d3a3c2f7 (mei).
* Merged origin/next (WRITERS-VERITY-4's own rule). `fault_count::series` is the one path: the relay's `majflt`
  line, `fault_line`, `layout_count`, `RUN_ATTEMPTS`, `FaultRun` and the tests
  `harness_runs_that_read_from_storage_do_not_count`, `harness_fault_line_reads_both_counts_and_nothing_else`,
  `init_probe_reports_the_major_faults_of_objects_read_from_storage` are gone. Their assertions, all now in
  `harness_fault_counts_pin_what_the_warm_up_mapped_and_drop_a_major_fault`:
  | removed assertion | where it is now |
  |---|---|
  | a major-fault run is not the count however low (52 with a major among 53s) | scripted series: warm-up 50, (52, major 1), 53 x RUNS gives exactly the 53s |
  | the warm-up is not counted (50 then 53s) | same scripted series (50 is returned as the warm-up only) |
  | lowest clean run is the count | faults_env takes the min of the series' clean runs (unchanged code) |
  | no clean run: failure (None) | scripted: RUNS + 1 drops fail the series; RUNS drops then RUNS clean pass |
  | both counts read; missing major, -1, wrong order, one line, empty refused | parse: `faults 52 major 3` read as (52, 3); `faults 53`, `faults 53 major`, `major 0 faults 53`, -1 in either field, `minflt 53`, empty refused |
  | ld.so and libc.so.6 evicted: the probe reports a major fault | a dynamic products probe with its program, ld.so and libc.so.6 evicted (DONTNEED after sync) reports major > 0 (run directly, not relayed: the relay would read them back first); skipped where DONTNEED drops nothing (tmpfs) |
* One rule (ruling #11877, coordinator): drop a run only for a major fault, print each drop (NOTE), fail when RUNS
  extra runs leave fewer than RUNS clean ones. The inherited code failed one drop early (at RUNS drops); fixed.
* Review notes fixed: the pin lookup matches device and inode (maps `dev` parsed; a same-inode file of another file
  system is refused, tested); `Pinned::files` lists a file only after a range of it is locked; the reference series
  evicts only its build-tree program (host files are shared by other gates); `measure.py` leaves a -1 (failed or
  major-fault) run out of the count; `resident` for the pages left after eviction; comment wrap and story id; the
  start-up plant record (handoff/FAULT-COUNT-NOISE-2-startup-plant.txt) is evidence only, no plant line.
* Plants: handoff/FAULT-COUNT-NOISE-3-plants.txt, 11: FAULT-COUNT-NOISE-2's 8 re-run on the merged head (the review
  asked for plants on the merged head), plus 3 for this change (drop cap, device match, major count read).

## Results

All on mei, role s3, head 75b2d04c1 (later commits touch handoff/ only).
* Gate `fault-count-noise-3-gate`: affected ok, rc 0. The over-bound ratio WARNs (startup-only static 358 of 345,
  first localtime_r 1162 of 1125) are reported rows, not enforced on this host; the first is STARTUP-FAULT-ROWS-EXACT.
  The gate log keeps no output of passing tests, so it shows no drop count either way.
* Plants `fault-count-noise-3-plants`: 11 of 11 CAUGHT (handoff/FAULT-COUNT-NOISE-3-plants.txt).
* Load check `fault-count-noise-3-load` (~/work/FAULT-COUNT-NOISE-3/load.sh): 40 runs of
  `init_dynamic_startup_only_program_stays_within_its_page_fault_bound` in a 1 GiB cgroup with a 600 MB page-cache
  streamer (peak 778M, reclaimed under the limit): 40 of 40 green, 400 counted runs, 0 dropped, 0 pin NOTEs.
  libniji 200 of 200 runs at 52. The host reference 197 at 49 and 3 at 50 (no
  major fault, so not a page-cache effect; the minimum hides it, 40 of 40 series read 49).

## Open / not here

* Over-bound static start-up ratio and an exact start-up row: STARTUP-FAULT-ROWS-EXACT.
* heap_meta BOUND/FIRST_BOUND tightening: HEAP-META-BOUNDS-EXACT.
* Old handoff scripts that parse `minflt`/`majflt` lines (WRITERS-VERITY-4's plants file, LAYOUT-TOOL-BOUND-SHARED
  pf.py, FORKMT-PROBE-PARKED-loaded.sh) read nothing now: records, do not rerun them.

## Next step

Land after the gate and plants named in the report are green.
