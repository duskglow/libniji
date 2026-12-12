# WRITERS-VERITY-4 (TF-7, the CI red of WRITERS-VERITY-3): handoff

Branch task/writers-verity-4 (on task/writers-verity-3). WIP: the cause is measured; the fix below breaks the products' layout contracts (see Next).

## The red, explained by measurement
- CI log (train 6adbedc8c, 4911-test pass): `init_dynamic_startup_fault_count_does_not_depend_on_the_file_system` read ext runs
  [53, 53, 52, 53, 53] and tmpfs [53 x5]. The steady count is 53 on both; the test takes the minimum, so one low ext run failed it.
- Eviction probe on the build host (same products, sha256 printed in job writers-verity-4-evict-probe3): with ld.so and libc.so.6
  dropped from the page cache (`sync`, `dd iflag=nocache count=0`), the probe takes 127 minor + 10 major faults on ext4 against
  129 + 0 cached; on tmpfs nothing is dropped (129 + 0 either way). The new test reproduces the CI number exactly: dropped,
  52 minor + 7 major; cached, 53 + 0.
- So a run under memory pressure (CI: 20.7 GB written) that reads a page back from storage counts one minor fault fewer. Not caused
  by the ldconfig change: the test stages only ld.so and libc.so.6 and reads no ld.so.cache (LD_LIBRARY_PATH). Minor + major is not
  invariant either (139 vs 145 in the probe), so summing is no fix.

## Fix (the shared measure, not the one test)
- `page_faults.c`: every mode's line is `minflt <n> majflt <m>` (major faults of the measured processes). No mode makes a getrusage
  call it did not make before (the build's trace of these modes decides the products' layout; "fork" passes only its children's).
- `faults_env`: counts only runs with no major fault (`layout_count`), up to 20 runs after the warm-up to get 5; fails, naming the
  runs, if none qualifies. This covers every start-up fault bound measured through it (a run read from storage could also hide a
  regression there). No bound changed.
- Tests: `harness_fault_line_reads_both_counts_and_nothing_else`, `harness_runs_that_read_from_storage_do_not_count`,
  `init_probe_reports_the_major_faults_of_objects_read_from_storage` (skips on tmpfs with the reason). Plants: handoff/WRITERS-VERITY-4-plants.txt.

## Not done / open
- heap_meta_products' probes (heap_meta_faults.c, heap_first_faults.c) still report minor faults only. They are upper bounds on
  static programs, so a run read from storage can only lower their count (hide a regression), never fail them. LOCAL: they parse their own
  line; a follow-up can move them onto `fault_line`/`layout_count`.
- Earlier legs' open items stand (see handoff/WRITERS-VERITY-3.md).

## Next (exact)
1. `cargo xtask so` with this head fails two layout contracts (plants job writers-verity-4-plants, baseline so.log):
   STARTUP-TEXT-WINDOWS and WINDOW-BIN-BYTES ("data bin .rodata (read-only): 1 start-up objects at 0x603004-0x603005 and no
   budget in data-bins-fast: start-up data newly lies in this section"). The build traces page_faults.c's modes, so the probe
   is a layout key: changing the traced modes' code moved start-up data of the static probe.
2. Make the probe change layout-neutral: revert the traced modes to their exact old code (`fprintf(stderr, "minflt %ld\n", ...)`,
   no report()/majflt()), and print the major faults ONLY from the `relay` mode (the one faults_env runs; check it is not a traced
   mode in tools/hottext/regen.sh): after its wait4, `fprintf(stderr, "majflt %ld\n", ru.ru_majflt)` (the counted child's).
   Then fault_line parses `minflt <n>\nmajflt <m>` (two lines; update its test), and
   init_probe_reports_the_major_faults_of_objects_read_from_storage runs `page_faults relay true` instead of `true`.
3. `cargo xtask so` green on the role (layout contracts), then the 4 tests (quick list in this note), gate, plants (the plants file
   patterns: probe-major-zero must target the relay's new fprintf).
4. Gate red at 5459713d1 was only the stubs wording (`no spec clause` must be lower case), fixed in the WIP commit.
