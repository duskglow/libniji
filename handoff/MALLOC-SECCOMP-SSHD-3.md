# MALLOC-SECCOMP-SSHD-3: the allocator's sandbox fix, jobs read and ruling #8983 applied

Branch `task/malloc-seccomp-sshd-3` (on `task/malloc-seccomp-sshd-2`, which is on `task/malloc-seccomp-sshd`; from
`next` at 4695df006). Report: `handoff/reports/MALLOC-SECCOMP-SSHD-3.json`. The code is unchanged from
MALLOC-SECCOMP-SSHD-2's head c95486987; its note, `handoff/MALLOC-SECCOMP-SSHD-2.md`, holds the design, the
measurements and the plants; `handoff/MALLOC-SECCOMP-SSHD.md` holds the refused call and the VM harness.

## What this leg did

- Step 0: clippy and `cargo xtask static` on the inherited head (mei, s1): both clean.
- Ruling #8983, premise checked: with `mbind` gone, the allowed-node answer still has a consumer.
  `Heap::decide_topology` (crates/rt/src/heap.rs) sets `numa` from `Pages::allowed_nodes() > 1`, and
  `Heap::shard_of` then picks the shard by the thread's node (`Pages::shard`, the rseq `node_id`), so each node's
  threads take slabs from their own shard and first touch keeps those pages on that node (D-3.28). With one node
  (or no answer) shard 0 is used and the node is never read. So this is the ruling's second case: the three
  DYN-START-RING bounds stay raised by exactly 1 (empty 24, three 51, clock 24; ff3cf17af, reason D-3.27). The
  static empty program's cost stays as measured: +2 start-up calls (prlimit64, get_mempolicy), user instructions
  2613 -> 2798 (+185), faults 8 -> 8. A program whose first slow path runs made both calls before (moved, not
  added).
- Ruling #8984: `pthread_create`'s first-call `prlimit64(RLIMIT_STACK)` and `uname` are not in this story (left
  for the owner's "restricted environments" line; sshd's pre-authentication child creates no threads).
- Waited for the last leg's jobs on keke (role r2, the same code): gate3, plants4, and startup (started under that
  exact label by `~/work/MALLOC-SECCOMP-SSHD-2/chain.sh` after gate3).

## Job results

- keke `malloc-seccomp-sshd-2-gate3` (direct gate, the code of c95486987): rc 0 (conformance 60 passed, 0 skipped
  lines). FULL is the train's (startup-state.list is a product linker input).
- keke `malloc-seccomp-sshd-2-startup` (section 9: `cargo xtask test`, then the full-profile `so` and
  `hot_text_products`): rc 0; 7574 + 4865 tests passed, full-profile hot_text_products 37 passed (DYN-START-RING
  at 24/51/24).
- keke `malloc-seccomp-sshd-2-plants4`: 5 CAUGHT, no-start-nodes WARN-NO-MSG. Cause: that mutant stored
  `crate::process::secure()` into NODES, so the start code read `process::SECURE`, data outside the declared
  start-up set; the products build's start-up data check (STARTUP-DATA-DECLARED) refused it and the test never ran
  (plants2 failed the same way). Fixed in the plants file: the mutant stores `core::hint::black_box(0)`.
- mei `malloc-seccomp-sshd-3-plants` (the fixed plant alone): CAUGHT (killed by SIGSYS).
- mei `malloc-seccomp-sshd-3-plants2` (the whole fixed `handoff/MALLOC-SECCOMP-SSHD-2/plants.txt`): 6 of 6 CAUGHT;
  results in `handoff/MALLOC-SECCOMP-SSHD-3-plants.txt`.

## Open

- `node_hint` falls back to the `getcpu` system call without a vDSO (multi-node only), as in the last leg.
- The VM proof (Aqours' image, sshd-auth login) ran on the first leg's head, not on this code; the oracle
  `heap_address_space.c` modes `sshd`, `sshd-first` and `sshd-threads` cover the filter in the gate.

## Not to redo

- The premise check for #8983 (above); the plants (mei `malloc-seccomp-sshd-3-plants2` ran the whole fixed file,
  6 CAUGHT; the -2 leg's plants2, plants3 and plants4 are superseded).

## Exact next step

None for this story: every job above is green. Land the chain (MALLOC-SECCOMP-SSHD, -2, -3) together.
