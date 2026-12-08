---
order: 3136
---
area: Macros of `<arpa/nameser_compat.h>` (125 names), `SLC_NAMES` and `SLC_NAMELIST` (`<arpa/telnet.h>`), `SSIZE_MAX` (`<dirent.h>`), `DLFO_EH_SEGMENT_TYPE` (`<dlfcn.h>`), `_XOPEN_IOV_MAX` (`<limits.h>`, X/Open 7) used with that header alone (C 7.1.2)
libniji: Each is an integer constant of its type and value when the header is the only one included, as it is where the header that declares its operands is included too.
glibc: The macro is defined, but no use of it compiles with that header alone (black-box form probe, `spec/tools/header_checks/form.py`): it names what another header declares.
decision: D-X.204. No compatibility option: the reference's result is a compile error, so no program can depend on it.
clauses: no clause ID
