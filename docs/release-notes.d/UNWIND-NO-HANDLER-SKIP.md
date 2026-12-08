---
section: changes
---
- **Faster thread exit in plain C programs:** a `pthread_exit` or an acted-on cancellation in a dynamic program
  with no unwinder loaded no longer walks the thread's stack when no loaded object has a function with unwind work
  (D-22.36): 31,278 to 5,171 user instructions per thread life at depth 0, 52,555 to 5,227 at depth 10 (glibc
  9,542 and 22,169). The answer is kept until a `dlopen` or `dlclose`; a library with unwind work loaded later
  turns the walk back on.
- **Recorded difference:** a thread that exits or is cancelled inside a `glob` call-out (`errfunc`, the
  `GLOB_ALTDIRFUNC` functions) ends the process (unchanged; now listed in the differences from glibc).
