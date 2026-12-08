---
order: 3130
---
area: `<sys/vm86.h>` on x86-64 (C 7.1, headers slice 15)
libniji: Includes and compiles in every configuration that is not rejected; it declares no name of its own (the tables list none) and makes the feature-test macros of `<features.h>` visible.
glibc: Including the header fails to compile in every configuration on x86-64.
decision: No compatibility option: the reference's result is a compile error, so no program can depend on it.
clauses: no clause ID
