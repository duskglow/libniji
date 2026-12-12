# STATIC-DATA-BIN-ROOM-5: merged with next; the fork-reset system phase catches a missing reset

**Branch** `task/static-data-bin-room-5` (continues `task/static-data-bin-room-4`; earlier legs:
handoff/STATIC-DATA-BIN-ROOM-4.md). Build role mei:~/w/s4 (Skylake-SP). Scope (coordinator, review #11102): merge
origin/next and fix the surviving plant only; gate, plants and counts on one head.

## Done

* **Merged origin/next** (ruling #11088, merge commit cabbac485). One conflict: `startup-state.list`'s initial-thread
  entries (next renamed the mode byte to `niji_rt::thread::mode::ALONE`; kept next's name). Next moved
  `hot_text_products.rs` to `crates/products/tests/image/`: D-X.235's test path updated (static was red on it), and the
  plants and counts commands now run `cargo test -p niji-products --test image -- --exact hot_text_products::...`.
* **The surviving plant** (`spawn-mark-missing`, #11089). `s18_fork_reset`'s system phase child now installs a SIGINT
  handler and runs `system("kill -INT $PPID; exit 3")`: with the count reset, its `system()` ignores SIGINT while the
  shell runs (POSIX system()), so the handler must not run (exit 79 if it did), and is restored after (77); SIGQUIT is
  left as the child found it (78). The check holds whichever actions the child inherits.
* **Reference probe** (mei, host C library, `spawn_phase` alone, 6 of 6 runs; mei:~/work/STATIC-DATA-BIN-ROOM-5/sp.c):
  the reference delivers that SIGINT to the child's handler (exit 79): it behaves as the planted mutant does. No test
  that passes on the reference can catch this plant. Ruling #11112 (approved): land the POSIX check; the conformance
  harness runs the reference only in dynamic-link mode, so this static test is judged on libniji alone. The full
  program's first child also hangs on the reference on mei (status 114, SIGALRM; outside this phase, not followed).

## Moved to FORK-CHILD-FOLLOWUPS (coordinator scope cut; not on this branch)

* **#11087**: drop the SIGINT/SIGQUIT restore in `spawn::after_fork_child` (the child keeps the dispositions copied at
  the fork); keep the count reset; amend D-18.5; test (a child forked while another thread is in `system()` has
  SIGINT and SIGQUIT ignored). Note: the system phase's comment then needs no change (it holds either).
* **Differences row + compat decision** for the pre-existing difference above: libniji's fork child does not count
  a `system()` call another thread of the parent was in, so the child's own `system()` ignores SIGINT/SIGQUIT while
  waiting (POSIX); the reference's child does not ignore them (#11112).
* **Thread caches (#498)**: no behavioural test is possible without locking in a leak (#11111). Thread mappings are
  plain private mmaps (`thread.rs` `map_thread`: no MADV_DONTFORK/WIPEONFORK), so the parent's cached mappings exist
  intact in the child; without `after_fork_caches` the child would reuse them (`take_mapping` zeroes the TLS and key
  parts). A DEAD entry whose TID word was set at the fork just stays listed (`sweep_locked` skips it), never hangs. The
  reset's only effect: up to CACHE_MAX of copied cached mappings stay mapped and unreachable in the child. Decide
  whether the child keeps the caches (with a fault/size measurement) before any test.
* **Stacks (#498)**, a real break, test plan: parent arms a SIGEV_THREAD timer whose attributes name a caller-supplied
  stack (`pthread_attr_setstack`), its callback blocked on a semaphore across the fork, so `stacks::OCCUPANTS` holds a
  record whose thread never leaves in the child. Child: a timer with the same attributes, one shot, must fire (timed
  wait, `alarm(30)`). Without the reset the child's notification overlaps the stale occupant and stays queued forever.
  Plant: `stacks.rs` `ResetLock::new(crate::fork::USED_STACKS)` -> `ResetLock::new(0)`, msg on a new
  `stacks phase status`. Probe the reference first.

## Do not redo

Putting the fork cluster at the end of the start tier (measured 8/5); raising the bin's page count; the `.bss`-head
placement (#10690); a system-phase check that passes on the reference (impossible, above).

## Jobs (mei, code head 3a47b2d0d; later commits touch handoff/ only)

* `static-data-bin-room-5-gate`: affected --run (direct tier), rc 0.
* `static-data-bin-room-5-plants`: handoff/STATIC-DATA-BIN-ROOM-5-plants.txt, 6 of 6 CAUGHT (spawn-mark-missing on
  `system phase status 79`).
* `static-data-bin-room-5-counts` (mei:~/work/STATIC-DATA-BIN-ROOM-5/counts.sh): fast and release, every lbss/data pad:
  fork 5, forkmt 7, forkmt-parent 4 (the FORK_MT bounds hold); `.data1+.bss` bin 11,768 / 12,288 (headroom 520), the
  same as the leg-4 head. Next's own bin was not measured this run.
* Step 0 on the merged head: clippy clean; static red on D-X.235's moved test path only (fixed in e1eb9dddc,
  "Point D-X.235 at the products test's new path"); precheck GREEN.

## Exact next step

Land. Then FORK-CHILD-FOLLOWUPS from next (the items above).
