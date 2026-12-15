---
section: changes
---
- **Dynamic program start:** one page fault fewer per start: the dynamic loader's start-up state now shares
  the pages it already writes. The C library's relocations also write one read-only-after-relocation page
  fewer, so each process keeps one private page less.
