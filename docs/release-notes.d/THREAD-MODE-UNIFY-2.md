---
section: changes
---
- **A fork child never waits for a library lock a vanished thread held:** in a `fork` or `_Fork` child of a
  threaded process, the library's process-wide locks (directory streams' free lists, the thread list, the locale,
  environment, user-database and other internal locks) are free, so `opendir`, `closedir`, `setlocale` and the like
  no longer hang there when another thread held the lock at the fork. A `DIR` another thread was reading at the
  fork is refused in the child. A static check keeps every new process-wide lock in the child's reset.
