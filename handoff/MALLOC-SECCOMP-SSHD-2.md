# MALLOC-SECCOMP-SSHD-2: an allocator's plain calls only, after start-up

Branch `task/malloc-seccomp-sshd-2` (on `task/malloc-seccomp-sshd`, from `next` at 4695df006). Report:
`handoff/reports/MALLOC-SECCOMP-SSHD-2.json`. The first leg's note, `handoff/MALLOC-SECCOMP-SSHD.md`, holds the
refused call, the VM harness and the image notes.

## What this leg did (coordinator ruling #8968)

- `mbind` is gone: D-3.28 supersedes D-3.10 (shards stay; first touch places pages). `raw::mbind_preferred` removed;
  `Pages` still passes the node (ignored by `KernelPages`).
- `RLIMIT_AS` and the allowed node count are read in the start code (`heap::read_at_start`, both `runtime` starts),
  kept in `heap::AS_LIMIT` / `heap::NODES` (startup-state.list entries replace the first leg's `PLAIN`). libniji's
  `setrlimit`/`setrlimit64`/`prlimit`/`prlimit64` (s24_system `set_limit`) update `AS_LIMIT` when the process sets its
  own `RLIMIT_AS`. A process the start code did not start (0 = unread) asks the kernel as before.
- `PLAIN` is gone; `raw::map_plain` is a stateless cold retry without the optional flags, used by the heap (thin
  cold wrapper `heap::map_plain`), thread stacks (`MAP_NORESERVE|MAP_STACK` dropped) and the nscache private table.
  It lives in raw.rs, not heap.rs: thread/nscache code is linked into libm, and the products build refuses a libm
  with a section named for the heap ("libm.a contains the allocator", first gate of this leg).
- D-3.27 (unlanded, this chain's) corrected to the final design; amends D-3.20 ("nothing asked at startup").
- Differences row: `pthread_create` under a flag-mask filter succeeds; the reference's fails (probe: oracle
  `sshd-threads`, exit 17, strace shows its refused `MAP_STACK` mapping). No compat option (reason in the row).
- Tests: oracle `heap_address_space.c` modes `sshd-first` (filter before the first allocation) and `sshd-threads`;
  the Rust test runs both, the node-change run for `sshd` and `sshd-first`, and the reference side of the listed
  difference. `s03_memory_symbols::kernel_pages_align_and_leave_placement_to_first_touch` replaces the mbind test.

## Measurements (keke, two nodes, EPYC 7551; `~/work/MALLOC-SECCOMP-SSHD-2/measure.sh`, numa_place.c)

See the report json (`impact`) and the hand-back for before/after numbers.

## Open (in the hand-back)

- `pthread_create`'s first call still asks `prlimit64(RLIMIT_STACK)` (default stack size) and `uname` (D-22.9
  `MADV_NOHUGEPAGE` decision): a filter that allows `clone` but kills those kills the process. The reference reads
  `RLIMIT_STACK` at start-up (strace probe). Ruling asked.
- `node_hint` falls back to the `getcpu` system call without a vDSO (multi-node only).
- VM proof not re-run on this leg's head (the first leg's ran on its head).

## Not to redo

- Plants: `handoff/MALLOC-SECCOMP-SSHD-2/plants.txt` (supersedes the first leg's files; their PLAIN plants no
  longer apply).
