---
section: changes
---
- **Large blocks handed over at thread exit (D-3.13):** an exiting thread hands its newest freed large blocks (up to
  2 MiB, tunable `niji.malloc.handover_large_bytes`) to the next large allocation of any thread, so programs that start
  and end threads which each use a large buffer no longer map and unmap one per thread. The blocks count in
  `niji.malloc.keep_large_bytes` and go back to the kernel when unused for 64 large allocations and frees, or at
  `malloc_trim`.
