---
order: 3140
---
area: `struct _IO_FILE` after `<mntent.h>` (C 7.1, headers slice 15)
libniji: The structure is complete, because the `FILE` typedef is emitted with the structure it names; `sizeof(FILE)` is valid after including `<mntent.h>` alone.
glibc: The structure is not visible by name after `<mntent.h>` alone.
decision: No compatibility option: the header text is chosen at compile time, the layout of `FILE` is identical, and only a program that declares its own `struct _IO_FILE` after including the header could notice.
clauses: no clause ID
