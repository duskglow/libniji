---
section: changes
---
- **Fewer mappings per program start (D-X.288):** `libc.so.6` and the dynamic loader are laid out with no unmapped
  page between their segments, so a dynamically linked program starts with up to two memory mappings fewer, and the
  count no longer depends on the size of the library's code.
