---
section: changes
---
- **Freed large blocks kept within a bound (D-3.13):** the large blocks (each in a mapping of its own) a process keeps
  after `free` for reuse now total at most 16 MiB, or 4 MiB per live thread when that is more, and a kept block its
  thread leaves unused for 64 large allocations and frees is unmapped, so a burst of large blocks no longer stays
  resident after it is freed (libniji#42). A loop that allocates and frees one size still reuses its block without a
  system call. The tunable `niji.malloc.keep_large_bytes` sets the 16 MiB (0 keeps none; `ld.so --list-tunables` shows
  it).
