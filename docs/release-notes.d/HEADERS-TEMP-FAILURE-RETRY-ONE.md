---
section: changes
---
- **`<signal.h>` and `<unistd.h>` define `TEMP_FAILURE_RETRY` identically (D-X.198):** a unit that includes both
  under `_GNU_SOURCE` (or in C++) no longer gets a "TEMP_FAILURE_RETRY redefined" diagnostic when the headers are
  not system headers (`-I` builds, `-Wsystem-headers`), in either order; `<signal.h>`, like `<unistd.h>`, now
  replaces a program's own earlier definition of the macro.
