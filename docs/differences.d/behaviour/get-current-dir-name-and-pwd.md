---
order: 1880
---
area: `get_current_dir_name` and `$PWD`
libniji: `$PWD` only when it is absolute, has no `.` or `..` component and names the working directory; otherwise the physical path. In secure-execution mode `$PWD` is ignored.
glibc: Any `$PWD` that names the working directory, including `.` and dotted forms, also in secure-execution mode.
decision: D-13.14 (owner rulings)
clauses: `s13_1_c_2`
