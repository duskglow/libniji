---
section: changes
---
- **Heap start-up metadata packing (D-3.19):** the allocator's generation-0 segment and cache registries share
  page 0 of the first cache chunk with the initial thread's cache, saving one 4 KiB page fault and 4 KiB of
  resident memory on every process's first small allocation without changing the `malloc` or `free` fast paths.
