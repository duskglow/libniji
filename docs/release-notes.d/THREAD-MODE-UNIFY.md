---
section: changes
---
- **One notion of single-threaded for the library's locks:** the library decides whether a lock can be skipped
  from its own private thread mode only, never from `__libc_single_threaded`, which stays exported and correct for
  programs (a program writing it no longer changes any lock). The child of a fork in a threaded process, and a
  process after `clone` with `CLONE_VM`, take the stream, thread-list, directory and `fork` locks: a `_Fork` child
  whose stream lock was held by another parent thread waits for it instead of writing the stream.
