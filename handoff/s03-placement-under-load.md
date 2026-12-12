# S03-PLACEMENT-UNDER-LOAD

Branch `task/s03-placement-under-load` (from next 458f0910e). Head: see `handoff/reports/S03-PLACEMENT-UNDER-LOAD.json`.

## Cause
TRUST-REPORT gate2 (shiki, exports interposed) failed at s03_memory_symbols.rs:1103 inside the probe child:
`map_room: the pinned gap is whole again`, left `Err(ENOMEM)`. Line 85 is only `isolated`'s parent assert.
`map_room` had returned a correct aligned range; afterwards VmSize was above the figure the `RLIMIT_AS` was set
from. strace of the probe child on mei: libtest's main thread does `clone3` (the test thread) and then its own
`mmap(69632, MAP_NORESERVE|MAP_STACK)`, kept until exit. Preempted between the two on a loaded host, that 68 KiB
lands after the test's `vm_size()`, and the final gap mmap is over the limit. The code under test
(`map_aligned_exactly`, `map_room`) leaves nothing mapped (read; plant `blockers-left` caught).

## Fix (systemic)
`search_nomem.rs` already had the same wait (`others_settled`, local). It moved to `niji_boundary::selftest::others_settled`
(test-only feature). `isolated()` in boundary `s03_memory_symbols.rs` calls it in the child before every body. No
assertion loosened, no retry; the wait is a condition (`/proc/self/task/*/syscall` = futex) with a poll-count hang guard.

## Numbers (mei, 4 CPUs pinned, 12 workers + 12 busy loops, NIJI_TEST_MALLOC_PERTURB=165, exports build)
Before: 0/400 (unpinned), 0/240 (pinned), 0/240 (pinned, poison). It did not reproduce locally; the mechanism is shown by
strace, not by a failure rate. After: 0/240 (pinned, poison). Gate failure rate seen: 1 retained (shiki 12-12).

## Open
- INFORMATIONAL: `crates/core/tests/s03_memory_clauses.rs` has its own `isolated` with the same exposure; core cannot
  use `niji_boundary::selftest`. A shared test-support home for core and boundary would be the next step.
- A plant that makes `others_settled` return true at once is not deterministically catchable (a race); not planted.

## Do not redo
The load reproduction (880 runs before, 240 after); the strace (`strace -f -e trace=mmap,munmap,clone3` on the child
run with `NIJI_S03_PROBE=<test>`).
