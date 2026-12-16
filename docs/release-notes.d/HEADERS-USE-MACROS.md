---
section: changes
---
- **A program's own `__USE_*` definitions are honoured (D-X.1003, libniji#40):** a program that defines one of the
  `__USE_*` feature names itself after its first libc header, such as ipmitool's `#define __USE_XOPEN` before
  `<time.h>` to get `strptime`, now gets the declarations that name gates in the headers it includes next. A name also brings what the lower levels of its family gate (`__USE_XOPEN2K` brings the POSIX 1993 and 1995 declarations), as the levels nest. Programs
  that do not define these names see exactly the same declarations as before.
