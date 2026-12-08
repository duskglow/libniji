---
section: changes
---
- **Less address space for a program in a UTF-8 locale and under `ulimit -v`:** the first `setlocale` with a
  non-"C" `LC_CTYPE` no longer sets up the dynamic loader's `dlopen` state (528 KiB of address space) to find the
  compatibility ctype objects; `find` over 3 files in `C.UTF-8` maps 76 KiB more than in `C` (was 592), in
  `en_US.UTF-8` 3068 KiB more (was 3584). A heap segment whose next growth step is partly taken now grows by the slabs
  that fit instead of ending early: `find` over 200000 files needs 768 KiB less `ulimit -v` at some layouts.
