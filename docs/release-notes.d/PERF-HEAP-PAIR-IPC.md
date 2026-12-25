---
section: changes
---
- **Allocator fast paths (`malloc`, `free`, `calloc`, `realloc`):** remove per-allocation slab-hint writes and
  unchanged hint/group-mask stores on `free`, compute slab offsets independently of the hint load, pack the free
  lookup table to 16 bytes per class, and add frameless fast paths for `calloc` and `realloc(NULL, n)`.
