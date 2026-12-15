---
section: changes
---
- **C++: a C library header included inside a namespace (D-X.289):** a header included inside a C++ namespace no
  longer declares an incomplete structure there that hides the global one (`#include <time.h>` inside a namespace
  after `struct timespec` was defined, as firefox-esr does). C sees the headers unchanged.
