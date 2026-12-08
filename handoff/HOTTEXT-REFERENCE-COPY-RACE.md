# HOTTEXT-REFERENCE-COPY-RACE

Branch `task/hottext-reference-copy-race` (base next 651153969). Role shiki:~/w/sh2.

## What changed

`crates/core/tests/hot_text_products.rs` only. Every program the file links into `target/test-oracles`
(the reference probes `page_faults_reference`/`_dyn`, the products' probes `page_faults_niji*`, and
`page_faults_relay_exec`) now goes to a name of its own, `<name>.<pid>.<n>` (`private_oracle`), held by a
guard (`PrivateOracle`) that removes the file on drop, even when a test panics. Before, the reference probe was
linked to a `.part` and renamed over a shared name. `stage()`'s `cp` refuses a source replaced during the
copy (canary train 1122). The niji probes were written to shared names with `cc -o`, so two runs of one test
could copy or exec a half-written file. Each call already linked its own program, so this adds no link.
The programs and the staging (`call_dir`, fixed-length path) are unchanged, so the fault counts are too.

Harness test `harness_private_oracles_are_never_shared_and_go_when_dropped`; plants in
`handoff/HOTTEXT-REFERENCE-COPY-RACE-plants.txt` (2/2 CAUGHT).

## Other *_products tests

Checked: the other tests' `cp` staging (`helpers/exec_stage.rs` callers: aio_engine copies its own test
binary, ld reloc copies the loader and the corpus it built in a private dir) never copies a name another
test replaces. The `support/oracle.rs` builds rename into shared names, but their users exec those programs
rather than `cp` them, and exec of a renamed-over name is safe. No change there.

## Decisions in force

- Private per-call build, not a cached build under a lock: no shared name means nothing can be replaced under
  a reader, at the same link count as before. A cached build still has to replace the file whenever
  `page_faults.c` changes.

## Stress (job hottext-reference-copy-race-stress, shiki, RAM trees)

11 tests that link into target/test-oracles, 4 parallel loops x 100, nextest and the test binary
(cargo test), next vs branch. next: nextest 186/400 runs failed, cargo test 138/400 (ETXTBSY, ENOEXEC and
`cp` failures on the shared names; panics at the stage/relay/run checks). Branch: 0/400 and 0/400. One serial
run of each: every fault count (min of 5) identical, next vs branch.

## Next step

None: land it.
