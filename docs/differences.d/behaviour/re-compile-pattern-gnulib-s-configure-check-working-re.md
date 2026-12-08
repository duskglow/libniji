---
order: 1820
---
area: `re_compile_pattern` (gnulib's configure check "working re_compile_pattern")
libniji: The check passes: coreutils and findutils use libniji's regex.
glibc: The check fails, and gnulib links its own regex (coreutils 9.12: `lib/libcoreutils_a-regex.o`). LG-0e did not isolate which case fails; the regex differences already known are the D-14.4 rows above.
decision: D-14.4; recorded by LG-0e (`validation/results/lg0e/`)
clauses: `s14_9_c_2`
