---
order: 3090
---
area: `La_x86_64_regs`, `La_x86_64_retval` (`<link.h>`) in C++ (headers slice 16)
libniji: Declared in C++ as well as in C, because the C++ declarations of the audit entry points (`la_x86_64_gnu_pltenter`, `la_x86_64_gnu_pltexit`) name them.
glibc: Declared in C only.
decision: No compatibility option: the two typedef names are visible in one more language and change no object, symbol or layout; only a C++ program that declares the same names itself, with another meaning, could notice. D-X.130 (ruling #6472).
clauses: no clause ID
