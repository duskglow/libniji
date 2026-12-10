---
section: changes
---
- **The heap gives emptied memory back to the kernel on its own:** each heap shard keeps at most 4 emptied slabs
  (1 MiB) resident; past that, the pages of the oldest one are returned as soon as another slab empties, so a
  long-running program's resident size falls after a peak without a `malloc_trim` call. The count is the tunable
  `niji.malloc.keep_empty_slabs` (0 to 256; docs/tunables.md, D-3.33).
