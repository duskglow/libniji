---
section: changes
---
- **Heap start footprint under transparent huge pages (D-3.36):** on systems that set transparent huge pages to
  `always`, a process no longer starts with a 2 MiB huge page, mostly zeros, in its heap: the heap's slab mappings
  are advised `MADV_NOHUGEPAGE`, which takes about 2 MiB of private memory off every process (libniji#42). Large
  blocks keep the system's huge page policy.
