---
section: changes
---
- **Freed small blocks serve nearby smaller sizes:** when a size class has no free block left and would map a new
  slab, `malloc` first reuses a freed block of one of the two size classes above it, so a program that frees blocks
  of one size and allocates a slightly smaller one keeps less address space (`malloc_usable_size` reports the
  block's larger size; D-3.34).
