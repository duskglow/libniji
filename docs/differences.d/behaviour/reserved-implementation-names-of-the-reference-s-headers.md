---
order: 3070
---
area: Reserved implementation names of the reference's headers (`_STRUCT_TIMESPEC` in `<sys/stat.h>`, `<sys/time.h>`, `<sys/uio.h>`, `<sys/xattr.h>` and others; `_SIGSET_NWORDS`; the typedefs `__off_t`, `__ino64_t`, `__pid_t` in the strict-mode configurations of `<sys/uio.h>`, `<sys/xattr.h>`, `<sys/sendfile.h>`, `<sys/wait.h>`, `<wait.h>`; slice 7; ruling #6443)
libniji: Not defined: libniji's headers define a reserved typedef name only where a declaration they make needs it, and define no macro whose only use is to guard the reference's own header layout. No compatibility option: these are identifiers reserved to the implementation (C 7.1.3), so no conforming program may use them, and a program written against the reference's headers that names one gets an undeclared-identifier error naming the identifier.
glibc: Defined by the reference's headers in every configuration of the headers that include its type layer.
decision: D-X.118 (extends D-X.113)
clauses: no clause ID (C 7.1.3)
