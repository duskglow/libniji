---
section: changes
---
- **Every alias pair keeps its value whatever the program defined first:** a program that defines one name of an
  alias pair as the other before the header (for example `#define ADJ_OFFSET MOD_OFFSET` before `<sys/timex.h>`, or
  `#define SIGPOLL SIGIO` before `<signal.h>`) finds both names at their value after the header, in every order, as
  with the reference. `<sys/mman.h>` and `<linux/mman.h>` in one unit, in either order, give the same redefinition
  warnings as the reference under `-Wsystem-headers`; a program's own `F_GETLK` keeps `F_SETLK` and `F_SETLKW` out
  of `<fcntl.h>`. `PROT_NONE` is spelled `0x0` and `PT_HP_TLS` `(PT_LOOS + 0x0)`, so the `.ph` files h2ph makes of
  `<sys/mman.h>` and `<elf.h>` define neither, as with the reference's headers.
