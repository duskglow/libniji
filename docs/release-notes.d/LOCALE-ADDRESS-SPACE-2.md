---
section: changes
---
- **Less address space under `ulimit -v` for a growing heap:** a heap segment whose next growth step is partly taken
  by another mapping (the locale archive, another segment's head) now grows by the slabs that fit instead of ending
  early; `find` over 200000 files in `en_US.UTF-8` needs 768 KiB less `ulimit -v` at some layouts.
