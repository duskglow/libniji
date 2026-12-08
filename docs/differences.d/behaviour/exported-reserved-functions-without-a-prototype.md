---
order: 3270
---
area: Exported functions with reserved names and no prototype (`__isnan`, `__isinf`, `__finite`, `__fpclassify`, `__signbit`, `__issignaling`, `__iseqsig` and their `f`, `l`, `f128` forms, `__clog10`, `__clog10f`, `__clog10l` in `<math.h>`, `<tgmath.h>`, `<complex.h>`; `__mempcpy`, `__stpcpy`, `__stpncpy`, `__strtok_r`, `__memcmpeq` in `<string.h>` and the headers that include it; `__asprintf`, `__dcgettext`, `__dgettext`, `__argz_count`, `__argz_next`, `__argz_stringify`, `__getpgid`, `__sysv_signal`, `__getpagesize`, `__monstartup`; headers/export-decls-accept.tsv; ruling #9341)
libniji: Exported at their versions, so a program built against the reference links and runs unchanged, but not declared by libniji's headers: they are identifiers reserved to the implementation (C 7.1.3), and a reserved name is declared only when a package needs it (R-H3). Each has a public counterpart that libniji's headers declare (`isnan`, `mempcpy`, `stpcpy`, `strtok_r`, `asprintf`, `dcgettext`, `getpgid`, `getpagesize`, ...). No compatibility option: the difference is in the headers only, and a program that names one gets an undeclared-identifier error naming it. A name leaves this row when a package needs it and gets its own decision; spec/tools/header_checks/exports.py fails on any other exported function a reference header declares and libniji's does not.
glibc: Declared by the headers listed, under `-std=gnu17 -D_GNU_SOURCE` (black-box compile probe of the 2.39 reference).
decision: D-X.205
clauses: no clause ID (C 7.1.3)
