---
section: changes
---
- **One notion of single-threaded for the library's locks:** the library decides whether a lock can be skipped
  from its own private thread mode only, never from `__libc_single_threaded`, which stays exported and correct for
  programs (a program writing it no longer changes any lock). After `clone` with `CLONE_VM` the stream,
  thread-list, directory and `fork` locks are taken while the two tasks run.
