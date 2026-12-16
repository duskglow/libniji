---
section: changes
---
- **Heap memory of exited threads (D-3.33, D-3.13):** when a thread exits, its heap cache hands its empty slabs
  back (past the 4 kept emptied slabs their pages are returned to the system) and drops its kept large blocks, so a
  process whose thread pools come and go no longer holds memory for threads that are gone (libniji#42). Blocks an
  exited thread allocated stay valid and can be freed by any thread; `malloc_trim(0)` returns the slabs such frees
  empty and reports 1.
