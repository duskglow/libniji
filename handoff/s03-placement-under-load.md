# S03-PLACEMENT-UNDER-LOAD (legs 1 and 2)

Branch `task/s03-placement-under-load-2` (leg 1: `task/s03-placement-under-load`, from next 458f0910e). Head: see
`handoff/reports/S03-PLACEMENT-UNDER-LOAD-2.json`.

## Cause
TRUST-REPORT gate2 (shiki, exports interposed) failed at s03_memory_symbols.rs:1103 inside the probe child:
`map_room: the pinned gap is whole again`, left `Err(ENOMEM)`. Line 85 is only `isolated`'s parent assert.
`map_room` had returned a correct aligned range; afterwards VmSize was above the figure the `RLIMIT_AS` was set
from. strace of the probe child: libtest's main thread does `clone3` (the test thread) and then a
`mmap(69632, MAP_NORESERVE|MAP_STACK)`, kept until exit: libniji's descriptor and key area for a thread it did not
create (`adopt_into`, D-22.10). Preempted between the two on a loaded host, that 68 KiB lands after the test's
`vm_size()`, and the final gap mmap is over the limit. The code under test leaves nothing mapped (plant
`blockers-left` caught).

## Fix (systemic)
`niji_boundary::selftest::others_settled` (test-only feature): waits until every other thread sleeps in `futex`,
with a poll-count hang guard. Both `isolated()` helpers call it in the child before every body:
boundary `s03_memory_symbols.rs` (leg 1) and core `s03_memory_clauses.rs` (leg 2; core's tests already depend on
niji-boundary with `selftest`, so no shared test-support home is needed). No assertion loosened, no retry added.

## Numbers
Leg 1 (mei, 4 CPUs pinned, 12 workers + 12 busy loops): before 0/880, after 0/240; the mechanism is shown by
strace, not by a failure rate. Leg 2 (keke, job `s03-placement-under-load-2-repro`, script in
`~/work/S03-PLACEMENT-UNDER-LOAD-2/repro.sh`): `cargo xtask affected --run --only
niji::s03_memory_clauses,niji-boundary::s03_memory_symbols --with-exports --repeat 200` with 12 busy loops in the
job's 4-core slot, host load 20-58: 200/200 runs passed, each running every isolated body of both targets in the
native and the exports-interposed pass. No before rate on keke (leg 1 never reproduced it either).
Core's isolated() now also prints the child's stderr: without it a failing body (the hang guard included) was
reported without its reason (plant `core-settle-never` first gave WARN-NO-MSG).

## Open
- Note, out of scope: core's `s3_2_c_2` (reruns its sequence up to 100 times) and `s3_2_c_3` (brackets
  `mallinfo` with up to 1000 tries) were written around harness threads allocating mid-body. With the settle wait
  that cause is gone in the probe child; simplifying them is a separate, optional change with its own load check.
- Removing the `others_settled` call is not deterministically catchable (a race); the `settle-never` plants
  show each helper is wired to it.

## Do not redo
The load reproductions and the strace (`strace -f -e trace=mmap,munmap,clone3` on the child run with
`NIJI_S03_PROBE=<test>`).
