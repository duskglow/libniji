---
section: changes
---
- **`malloc` at start-up (D-3.35):** while a process has one thread, the first small blocks (up to 1 KiB) of
  different sizes share one 8 KiB area instead of a page per size, so a short program's start touches fewer heap
  pages. Once the area is full or a thread exists, each size takes its own pages as before; `free`, `realloc` and
  `malloc_usable_size` check blocks in the area as strictly as any other.
