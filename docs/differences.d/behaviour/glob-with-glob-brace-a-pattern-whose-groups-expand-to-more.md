---
order: 2080
---
area: `glob` with `GLOB_BRACE`: a pattern whose groups expand to more than 16384 patterns (2^14), or to more than 64 MiB of patterns in all (e.g. `{a,b}` written 15 times)
libniji: `GLOB_NOSPACE`, before anything is expanded or allocated.
glibc: The expansion is attempted.
decision: D-14.20 (no compat option: restoring glibc's behaviour would mean unbounded expansion)
clauses: `s14_8_c_2_1_brace_bound`
